//! Production [`PairingBluez`]: `org.bluez` on the pinned [`SYSTEM_BUS_ADDRESS`].
//!
//! - The client owns a current-thread Tokio runtime; each step opens its own connection, runs
//!   under [`tokio::time::timeout`] and drops the connection at the end. Ordinary calls are
//!   bounded by [`CALL_TIMEOUT_MS`] (and the zbus `method_timeout`); `Pair` by the caller's bond
//!   timeout (clamped to [`MAX_BOND_TIMEOUT_MS`], `CancelPairing` on expiry); `Connect`, the
//!   service resolution, the scan and the RSSI sampling by the caller's step timeout (clamped to
//!   [`MAX_STEP_TIMEOUT_MS`]).
//! - The bond registers a one-shot `org.bluez.Agent1` (capability `DisplayYesNo`) at
//!   [`AGENT_PATH`] and serves it by hand on its own connection: no object server, no
//!   well-known name, no signal match. A call to the agent whose sender is not the current owner
//!   of `org.bluez`, or that names another device, is rejected; every method but
//!   `RequestConfirmation`, `Release` and `Cancel` is rejected (no passkey entry, no PIN, no
//!   Just Works authorization). The agent is unregistered when the bond ends.
//! - No address, path, code, key or RSSI value leaves through an error; nothing is logged.

use std::collections::HashMap;
use std::future::Future;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::time::Duration;

use futures_core::Stream;
use zbus::message::Type as MessageType;
use zbus::{ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use crate::{
    is_identity_match, AddressKind, BondMethod, ConfirmationCode, DeviceAddress, DeviceHandle,
    PairingBluez, PairingError, ADAPTER_PATH, CALL_TIMEOUT_MS, MAX_BOND_TIMEOUT_MS, MAX_CANDIDATES,
    MAX_CHARACTERISTIC_LEN, MAX_STEP_TIMEOUT_MS, SYSTEM_BUS_ADDRESS,
};

/// Object path of the one-shot pairing agent on the client's own connection.
pub const AGENT_PATH: &str = "/org/soos/proximity/pairing_agent";
/// Agent capability: the PC shows the code and asks yes or no (numeric comparison).
const AGENT_CAPABILITY: &str = "DisplayYesNo";
/// BlueZ bus name (owned by root only).
const BLUEZ: &str = "org.bluez";
const ADAPTER_IFACE: &str = "org.bluez.Adapter1";
const DEVICE_IFACE: &str = "org.bluez.Device1";
const AGENT_MANAGER_IFACE: &str = "org.bluez.AgentManager1";
const AGENT_IFACE: &str = "org.bluez.Agent1";
const GATT_SERVICE_IFACE: &str = "org.bluez.GattService1";
const GATT_CHARACTERISTIC_IFACE: &str = "org.bluez.GattCharacteristic1";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
const OBJECT_MANAGER_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
const REJECTED: &str = "org.bluez.Error.Rejected";
/// Errors meaning "no adapter, or no BlueZ".
const MISSING_ERRORS: [&str; 2] = [
    "org.freedesktop.DBus.Error.UnknownObject",
    "org.freedesktop.DBus.Error.ServiceUnknown",
];
/// Errors of `Pair` meaning "the code was refused or pairing was cancelled".
const REJECTED_ERRORS: [&str; 3] = [
    "org.bluez.Error.AuthenticationRejected",
    "org.bluez.Error.AuthenticationCanceled",
    "org.bluez.Error.Canceled",
];
/// Errors of a removal or a property read meaning "no such device or property".
const ABSENT_ERRORS: [&str; 3] = [
    "org.bluez.Error.DoesNotExist",
    "org.freedesktop.DBus.Error.UnknownObject",
    "org.freedesktop.DBus.Error.InvalidArgs",
];
/// Interval of the scan, service-resolution and RSSI polls.
const POLL_INTERVAL_MS: u64 = 250;
/// A scan that found a candidate still runs this long, so a second phone is noticed.
const MIN_SCAN_MS: u64 = 5_000;
/// Most RSSI samples kept by one sampling, whatever the caller asks.
const MAX_RSSI_SAMPLES: usize = 256;
/// Bound of the queue of unsolicited messages held by a connection.
const MAX_QUEUED_MESSAGES: NonZeroUsize = match NonZeroUsize::new(16) {
    Some(n) => n,
    None => NonZeroUsize::MIN,
};

type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

/// One call failure, before mapping.
enum Failure {
    /// BlueZ (or the bus) answered with this error name.
    Method(String),
    /// Transport failure or deadline.
    Transport(PairingError),
}

/// BlueZ pairing over the pinned system bus; see the module documentation.
#[derive(Debug)]
pub struct ZbusPairingBluez {
    runtime: tokio::runtime::Runtime,
}

impl ZbusPairingBluez {
    /// Creates the client and its current-thread runtime; opens no connection.
    ///
    /// # Errors
    /// `BusUnavailable` when the runtime cannot be created.
    pub fn new() -> Result<Self, PairingError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| PairingError::BusUnavailable)?;
        Ok(Self { runtime })
    }

    /// The pinned system bus address.
    #[must_use]
    pub const fn address(&self) -> &'static str {
        SYSTEM_BUS_ADDRESS
    }

    /// Runs one step under `limit` on the client's runtime.
    fn run<T>(
        &self,
        limit: Duration,
        step: impl Future<Output = Result<T, PairingError>>,
    ) -> Result<T, PairingError> {
        self.runtime.block_on(async {
            tokio::time::timeout(limit, step)
                .await
                .unwrap_or(Err(PairingError::Timeout))
        })
    }
}

fn step_limit(requested: Duration) -> Duration {
    requested.min(Duration::from_millis(MAX_STEP_TIMEOUT_MS))
}

fn call_limit() -> Duration {
    Duration::from_millis(CALL_TIMEOUT_MS)
}

/// A new connection to the pinned system bus with `method_timeout`.
async fn open(method_timeout: Duration) -> Result<zbus::Connection, PairingError> {
    let builder = zbus::connection::Builder::address(SYSTEM_BUS_ADDRESS)
        .method_timeout(method_timeout)
        .max_queued(MAX_QUEUED_MESSAGES);
    match tokio::time::timeout(call_limit(), builder.build()).await {
        Ok(Ok(connection)) => Ok(connection),
        Ok(Err(_)) => Err(PairingError::BusUnavailable),
        Err(_) => Err(PairingError::Timeout),
    }
}

/// The D-Bus error name of a failed call when the peer answered with an error reply.
fn method_error_name(error: &zbus::Error) -> Option<String> {
    match error {
        zbus::Error::MethodError(name, _, _) => Some(name.as_str().to_string()),
        zbus::Error::FDO(fdo) if !matches!(**fdo, zbus::fdo::Error::ZBus(_)) => {
            Some(zbus::DBusError::name(&**fdo).as_str().to_string())
        }
        _ => None,
    }
}

/// One BlueZ method call bounded by `limit`.
async fn call<B>(
    connection: &zbus::Connection,
    path: &str,
    interface: &str,
    method: &'static str,
    body: &B,
    limit: Duration,
) -> Result<zbus::Message, Failure>
where
    B: serde::Serialize + zbus::DynamicType + Sync,
{
    match tokio::time::timeout(
        limit,
        connection.call_method(Some(BLUEZ), path, Some(interface), method, body),
    )
    .await
    {
        Ok(Ok(message)) => Ok(message),
        Ok(Err(error)) => Err(method_error_name(&error).map_or(
            Failure::Transport(PairingError::BusUnavailable),
            Failure::Method,
        )),
        Err(_) => Err(Failure::Transport(PairingError::Timeout)),
    }
}

/// Maps an adapter-level failure.
fn adapter_failure(failure: Failure) -> PairingError {
    match failure {
        Failure::Method(name) if MISSING_ERRORS.contains(&name.as_str()) => {
            PairingError::AdapterMissing
        }
        Failure::Method(name) if name == "org.bluez.Error.NotReady" => PairingError::AdapterOff,
        Failure::Method(_) => PairingError::Call,
        Failure::Transport(error) => error,
    }
}

/// Maps a device-level failure.
fn device_failure(failure: Failure) -> PairingError {
    match failure {
        Failure::Method(_) => PairingError::Call,
        Failure::Transport(error) => error,
    }
}

/// `Properties.Get(interface, name)` bounded by [`CALL_TIMEOUT_MS`].
async fn get_property(
    connection: &zbus::Connection,
    path: &str,
    interface: &str,
    name: &str,
) -> Result<OwnedVariant, Failure> {
    let reply = call(
        connection,
        path,
        PROPERTIES_IFACE,
        "Get",
        &(interface, name),
        call_limit(),
    )
    .await?;
    reply
        .body()
        .deserialize::<OwnedVariant>()
        .map_err(|_| Failure::Transport(PairingError::Malformed))
}

/// Every BlueZ object with its interfaces and properties.
async fn managed_objects(connection: &zbus::Connection) -> Result<Objects, PairingError> {
    let reply = call(
        connection,
        "/",
        OBJECT_MANAGER_IFACE,
        "GetManagedObjects",
        &(),
        call_limit(),
    )
    .await
    .map_err(adapter_failure)?;
    reply
        .body()
        .deserialize::<Objects>()
        .map_err(|_| PairingError::Malformed)
}

fn string_of(value: &OwnedVariant) -> Option<String> {
    String::try_from(&**value).ok()
}

fn bool_of(value: &OwnedVariant) -> Option<bool> {
    match &**value {
        Variant::Bool(flag) => Some(*flag),
        _ => None,
    }
}

fn strings_of(value: &OwnedVariant) -> Vec<String> {
    match &**value {
        Variant::Array(array) => array
            .inner()
            .iter()
            .filter_map(|item| String::try_from(item).ok())
            .collect(),
        _ => Vec::new(),
    }
}

/// `SetDiscoveryFilter` then `StartDiscovery` (an `InProgress` discovery is fine).
async fn start_discovery(
    connection: &zbus::Connection,
    filter: HashMap<&str, Variant<'_>>,
) -> Result<(), PairingError> {
    call(
        connection,
        ADAPTER_PATH,
        ADAPTER_IFACE,
        "SetDiscoveryFilter",
        &(filter,),
        call_limit(),
    )
    .await
    .map_err(adapter_failure)?;
    match call(
        connection,
        ADAPTER_PATH,
        ADAPTER_IFACE,
        "StartDiscovery",
        &(),
        call_limit(),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(Failure::Method(name)) if name == "org.bluez.Error.InProgress" => Ok(()),
        Err(failure) => Err(adapter_failure(failure)),
    }
}

/// Best-effort `StopDiscovery` (BlueZ also stops it when the connection closes).
async fn stop_discovery(connection: &zbus::Connection) {
    let _ = call(
        connection,
        ADAPTER_PATH,
        ADAPTER_IFACE,
        "StopDiscovery",
        &(),
        call_limit(),
    )
    .await;
}

async fn sleep_poll() {
    tokio::time::sleep(Duration::from_millis(POLL_INTERVAL_MS)).await;
}

/// The devices of the first adapter advertising `service_uuid` now (an `RSSI` is present), with
/// their `Paired` flag; at most [`MAX_CANDIDATES`] + 1.
fn candidates(objects: &Objects, service_uuid: &str) -> Vec<(String, bool)> {
    let prefix = format!("{ADAPTER_PATH}/dev_");
    let mut out = Vec::new();
    for (path, interfaces) in objects {
        if out.len() > MAX_CANDIDATES {
            break;
        }
        let Some(device) = interfaces.get(DEVICE_IFACE) else {
            continue;
        };
        if !path.as_str().starts_with(&prefix) || !device.contains_key("RSSI") {
            continue;
        }
        let advertises = device.get("UUIDs").is_some_and(|uuids| {
            strings_of(uuids)
                .iter()
                .any(|u| u.eq_ignore_ascii_case(service_uuid))
        });
        if advertises {
            let paired = device.get("Paired").and_then(bool_of).unwrap_or(false);
            out.push((path.as_str().to_string(), paired));
        }
    }
    out
}

async fn find_phone_async(
    service_uuid: &str,
    scan_for: Duration,
) -> Result<DeviceHandle, PairingError> {
    let connection = open(call_limit()).await?;
    let mut filter: HashMap<&str, Variant<'_>> = HashMap::new();
    filter.insert("Transport", Variant::from("le"));
    filter.insert("UUIDs", Variant::from(vec![service_uuid.to_string()]));
    start_discovery(&connection, filter).await?;
    let start = tokio::time::Instant::now();
    let min_scan = Duration::from_millis(MIN_SCAN_MS).min(scan_for);
    let mut found = Vec::new();
    while start.elapsed() < scan_for {
        sleep_poll().await;
        found = candidates(&managed_objects(&connection).await?, service_uuid);
        if found.len() > 1 || (found.len() == 1 && start.elapsed() >= min_scan) {
            break;
        }
    }
    stop_discovery(&connection).await;
    match found.as_slice() {
        [] => Err(PairingError::NoPhoneFound),
        [(_, true)] => Err(PairingError::AlreadyBonded),
        [(path, false)] => DeviceHandle::from_object_path(path).ok_or(PairingError::Malformed),
        _ => Err(PairingError::SeveralPhones),
    }
}

/// The next message of the agent connection's stream.
async fn next_message(
    stream: &mut Pin<Box<zbus::MessageStream>>,
) -> Option<zbus::Result<zbus::Message>> {
    std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await
}

/// What the agent saw during one bond.
#[derive(Default)]
struct AgentState {
    confirmed: bool,
    refused: bool,
}

/// Answers one message addressed to the agent (anything else on the connection is ignored).
async fn serve_agent(
    connection: &zbus::Connection,
    message: &zbus::Message,
    bluez_owner: &str,
    device_path: &str,
    confirm: &mut dyn FnMut(ConfirmationCode) -> bool,
    state: &mut AgentState,
) {
    let header = message.header();
    if header.message_type() != MessageType::MethodCall
        || header.path().map(ObjectPath::as_str) != Some(AGENT_PATH)
    {
        return;
    }
    let reply = async |accept: bool| {
        let sent = if accept {
            tokio::time::timeout(call_limit(), connection.reply(&header, &())).await
        } else {
            tokio::time::timeout(call_limit(), connection.reply_error(&header, REJECTED, &())).await
        };
        drop(sent);
    };
    let from_bluez = header.sender().map(|s| s.as_str()) == Some(bluez_owner);
    let interface_ok = header.interface().map(|i| i.as_str()) == Some(AGENT_IFACE);
    if !from_bluez || !interface_ok {
        reply(false).await;
        return;
    }
    match header.member().map(|m| m.as_str()) {
        Some("RequestConfirmation") => {
            let accepted = match message.body().deserialize::<(OwnedObjectPath, u32)>() {
                Ok((device, passkey)) if device.as_str() == device_path => {
                    confirm(ConfirmationCode::new(passkey))
                }
                _ => false,
            };
            if accepted {
                state.confirmed = true;
            } else {
                state.refused = true;
            }
            reply(accepted).await;
        }
        Some("Cancel") => {
            state.refused = true;
            reply(true).await;
        }
        Some("Release") => reply(true).await,
        _ => reply(false).await,
    }
}

async fn bond_async(
    device: &DeviceHandle,
    confirm: &mut dyn FnMut(ConfirmationCode) -> bool,
    timeout: Duration,
) -> Result<BondMethod, PairingError> {
    let connection = open(timeout).await?;
    let mut stream = Box::pin(zbus::MessageStream::from(&connection));
    let agent = ObjectPath::try_from(AGENT_PATH).map_err(|_| PairingError::Agent)?;
    let owner_reply = tokio::time::timeout(
        call_limit(),
        connection.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(BLUEZ,),
        ),
    )
    .await;
    let bluez_owner: String = match owner_reply {
        Ok(Ok(message)) => message
            .body()
            .deserialize()
            .map_err(|_| PairingError::Malformed)?,
        Ok(Err(_)) => return Err(PairingError::AdapterMissing),
        Err(_) => return Err(PairingError::Timeout),
    };
    call(
        &connection,
        "/org/bluez",
        AGENT_MANAGER_IFACE,
        "RegisterAgent",
        &(&agent, AGENT_CAPABILITY),
        call_limit(),
    )
    .await
    .map_err(|failure| match failure {
        Failure::Transport(error) => error,
        Failure::Method(_) => PairingError::Agent,
    })?;
    let device_path = device.object_path();
    let mut state = AgentState::default();
    let pair = connection.call_method(Some(BLUEZ), device_path, Some(DEVICE_IFACE), "Pair", &());
    let mut pair = std::pin::pin!(pair);
    let deadline = tokio::time::sleep(timeout);
    let mut deadline = std::pin::pin!(deadline);
    let outcome = loop {
        tokio::select! {
            biased;
            reply = &mut pair => break Some(reply.map_err(Some)),
            () = &mut deadline => break None,
            message = next_message(&mut stream) => match message {
                Some(Ok(message)) => {
                    serve_agent(&connection, &message, &bluez_owner, device_path, confirm, &mut state)
                        .await;
                }
                Some(Err(_)) => {}
                None => break Some(Err(None)),
            },
        }
    };
    // The error name of a failed `Pair`; `None` for a transport failure or a closed stream.
    let outcome = outcome.map(|reply| {
        reply.map_err(|error: Option<zbus::Error>| error.and_then(|e| method_error_name(&e)))
    });
    let result = match outcome {
        None => {
            let _ = call(
                &connection,
                device_path,
                DEVICE_IFACE,
                "CancelPairing",
                &(),
                call_limit(),
            )
            .await;
            Err(PairingError::Timeout)
        }
        Some(Ok(_)) if state.confirmed && !state.refused => Ok(BondMethod::NumericComparison),
        Some(Ok(_)) if state.refused => Err(PairingError::Rejected),
        Some(Ok(_)) => Ok(BondMethod::WithoutConfirmation),
        Some(Err(name)) => Err(match name {
            _ if state.refused => PairingError::Rejected,
            Some(name) if REJECTED_ERRORS.contains(&name.as_str()) => PairingError::Rejected,
            Some(name) if name == "org.bluez.Error.AlreadyExists" => PairingError::AlreadyBonded,
            Some(name) if name == "org.bluez.Error.AuthenticationTimeout" => PairingError::Timeout,
            Some(_) => PairingError::BondFailed,
            None => PairingError::BusUnavailable,
        }),
    };
    let _ = call(
        &connection,
        "/org/bluez",
        AGENT_MANAGER_IFACE,
        "UnregisterAgent",
        &(&agent,),
        call_limit(),
    )
    .await;
    result
}

async fn identity_address_async(device: &DeviceHandle) -> Result<DeviceAddress, PairingError> {
    let connection = open(call_limit()).await?;
    let path = device.object_path();
    let text = get_property(&connection, path, DEVICE_IFACE, "Address")
        .await
        .map_err(device_failure)?;
    let kind = get_property(&connection, path, DEVICE_IFACE, "AddressType")
        .await
        .map_err(device_failure)?;
    let text = string_of(&text).ok_or(PairingError::Malformed)?;
    let kind = match string_of(&kind).as_deref() {
        Some("public") => AddressKind::Public,
        Some("random") => AddressKind::Random,
        _ => return Err(PairingError::Malformed),
    };
    Ok(DeviceAddress { text, kind })
}

async fn read_characteristic_async(
    device: &DeviceHandle,
    service_uuid: &str,
    characteristic_uuid: &str,
    limit: Duration,
) -> Result<Vec<u8>, PairingError> {
    let connection = open(limit).await?;
    let path = device.object_path();
    call(&connection, path, DEVICE_IFACE, "Connect", &(), limit)
        .await
        .map_err(device_failure)?;
    loop {
        let resolved = get_property(&connection, path, DEVICE_IFACE, "ServicesResolved")
            .await
            .map_err(device_failure)?;
        if bool_of(&resolved) == Some(true) {
            break;
        }
        sleep_poll().await;
    }
    let objects = managed_objects(&connection).await?;
    let device_prefix = format!("{path}/");
    let uuid_of = |props: &HashMap<String, OwnedVariant>| props.get("UUID").and_then(string_of);
    let service = objects
        .iter()
        .filter(|(p, _)| p.as_str().starts_with(&device_prefix))
        .find(|(_, ifaces)| {
            ifaces
                .get(GATT_SERVICE_IFACE)
                .and_then(uuid_of)
                .is_some_and(|u| u.eq_ignore_ascii_case(service_uuid))
        })
        .map(|(p, _)| format!("{}/", p.as_str()))
        .ok_or(PairingError::ServiceMissing)?;
    let characteristic = objects
        .iter()
        .filter(|(p, _)| p.as_str().starts_with(&service))
        .find(|(_, ifaces)| {
            ifaces
                .get(GATT_CHARACTERISTIC_IFACE)
                .and_then(uuid_of)
                .is_some_and(|u| u.eq_ignore_ascii_case(characteristic_uuid))
        })
        .map(|(p, _)| p.as_str().to_string())
        .ok_or(PairingError::CharacteristicMissing)?;
    let options: HashMap<&str, Variant<'_>> = HashMap::new();
    let reply = call(
        &connection,
        &characteristic,
        GATT_CHARACTERISTIC_IFACE,
        "ReadValue",
        &(options,),
        limit,
    )
    .await
    .map_err(device_failure)?;
    let value: Vec<u8> = reply
        .body()
        .deserialize()
        .map_err(|_| PairingError::Malformed)?;
    let _ = call(
        &connection,
        path,
        DEVICE_IFACE,
        "Disconnect",
        &(),
        call_limit(),
    )
    .await;
    if value.len() > MAX_CHARACTERISTIC_LEN {
        return Err(PairingError::Malformed);
    }
    Ok(value)
}

async fn sample_rssi_async(
    device: &DeviceHandle,
    duration: Duration,
    max_samples: usize,
) -> Result<Vec<i16>, PairingError> {
    let connection = open(call_limit()).await?;
    let path = device.object_path();
    let _ = call(
        &connection,
        path,
        DEVICE_IFACE,
        "Disconnect",
        &(),
        call_limit(),
    )
    .await;
    let address = get_property(&connection, path, DEVICE_IFACE, "Address")
        .await
        .map_err(device_failure)?;
    let address = string_of(&address).ok_or(PairingError::Malformed)?;
    let mut filter: HashMap<&str, Variant<'_>> = HashMap::new();
    filter.insert("Transport", Variant::from("le"));
    filter.insert("DuplicateData", Variant::from(true));
    filter.insert("Pattern", Variant::from(address.as_str()));
    start_discovery(&connection, filter).await?;
    let max = max_samples.min(MAX_RSSI_SAMPLES);
    let mut samples = Vec::with_capacity(max);
    let start = tokio::time::Instant::now();
    while start.elapsed() < duration && samples.len() < max {
        sleep_poll().await;
        match get_property(&connection, path, DEVICE_IFACE, "RSSI").await {
            Ok(value) => {
                if let Variant::I16(rssi) = &*value {
                    samples.push(*rssi);
                }
            }
            Err(Failure::Method(name)) if ABSENT_ERRORS.contains(&name.as_str()) => {}
            Err(failure) => {
                stop_discovery(&connection).await;
                return Err(device_failure(failure));
            }
        }
    }
    stop_discovery(&connection).await;
    Ok(samples)
}

/// The device objects of the first adapter whose `Address` / `AddressType` is the identity
/// address `identity`, with their `Paired` flag; at most [`MAX_CANDIDATES`] + 1.
fn devices_with_address(objects: &Objects, identity: &str) -> Vec<(String, bool)> {
    let prefix = format!("{ADAPTER_PATH}/dev_");
    let mut found = Vec::new();
    for (path, interfaces) in objects {
        if found.len() > MAX_CANDIDATES {
            break;
        }
        let Some(device) = interfaces.get(DEVICE_IFACE) else {
            continue;
        };
        if !path.as_str().starts_with(&prefix) {
            continue;
        }
        let text = device.get("Address").and_then(string_of);
        let kind = match device.get("AddressType").and_then(string_of).as_deref() {
            Some("public") => Some(AddressKind::Public),
            Some("random") => Some(AddressKind::Random),
            _ => None,
        };
        let (Some(text), Some(kind)) = (text, kind) else {
            continue;
        };
        if is_identity_match(&text, kind, identity) {
            let paired = device.get("Paired").and_then(bool_of) == Some(true);
            found.push((path.as_str().to_string(), paired));
        }
    }
    found
}

/// Picks the one device of [`devices_with_address`]: a lone match, or the single bonded one
/// among several; anything else is ambiguous (`Malformed`).
fn pick_device(objects: &Objects, identity: &str) -> Result<Option<DeviceHandle>, PairingError> {
    let found = devices_with_address(objects, identity);
    let bonded: Vec<&String> = found
        .iter()
        .filter(|(_, paired)| *paired)
        .map(|(p, _)| p)
        .collect();
    let chosen: &str = match (found.as_slice(), bonded.as_slice()) {
        ([], _) => return Ok(None),
        ([(path, _)], _) => path,
        (_, [path]) => path,
        _ => return Err(PairingError::Malformed),
    };
    DeviceHandle::from_object_path(chosen)
        .map(Some)
        .ok_or(PairingError::Malformed)
}

async fn device_for_address_async(identity: &str) -> Result<Option<DeviceHandle>, PairingError> {
    let connection = open(call_limit()).await?;
    pick_device(&managed_objects(&connection).await?, identity)
}

async fn remove_bond_async(device: &DeviceHandle) -> Result<(), PairingError> {
    let connection = open(call_limit()).await?;
    let target = ObjectPath::try_from(device.object_path()).map_err(|_| PairingError::Malformed)?;
    match call(
        &connection,
        ADAPTER_PATH,
        ADAPTER_IFACE,
        "RemoveDevice",
        &(&target,),
        call_limit(),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(Failure::Method(name)) if ABSENT_ERRORS.contains(&name.as_str()) => Ok(()),
        Err(failure) => Err(adapter_failure(failure)),
    }
}

impl PairingBluez for ZbusPairingBluez {
    fn ensure_adapter(&self) -> Result<(), PairingError> {
        self.run(call_limit().saturating_mul(2), async {
            let connection = open(call_limit()).await?;
            let powered = get_property(&connection, ADAPTER_PATH, ADAPTER_IFACE, "Powered")
                .await
                .map_err(adapter_failure)?;
            match bool_of(&powered) {
                Some(true) => Ok(()),
                Some(false) => Err(PairingError::AdapterOff),
                None => Err(PairingError::Malformed),
            }
        })
    }

    fn find_phone(
        &self,
        service_uuid: &str,
        scan_for: Duration,
    ) -> Result<DeviceHandle, PairingError> {
        let scan_for = step_limit(scan_for);
        self.run(
            scan_for.saturating_add(call_limit().saturating_mul(4)),
            find_phone_async(service_uuid, scan_for),
        )
    }

    fn bond(
        &self,
        device: &DeviceHandle,
        confirm: &mut dyn FnMut(ConfirmationCode) -> bool,
        timeout: Duration,
    ) -> Result<BondMethod, PairingError> {
        let timeout = timeout.min(Duration::from_millis(MAX_BOND_TIMEOUT_MS));
        // The confirmer bounds its own wait; the outer bound adds the agent set-up and teardown.
        self.run(
            timeout.saturating_add(call_limit().saturating_mul(4)),
            bond_async(device, confirm, timeout),
        )
    }

    fn identity_address(&self, device: &DeviceHandle) -> Result<DeviceAddress, PairingError> {
        self.run(
            call_limit().saturating_mul(3),
            identity_address_async(device),
        )
    }

    fn read_characteristic(
        &self,
        device: &DeviceHandle,
        service_uuid: &str,
        characteristic_uuid: &str,
        timeout: Duration,
    ) -> Result<Vec<u8>, PairingError> {
        let limit = step_limit(timeout);
        self.run(
            limit,
            read_characteristic_async(device, service_uuid, characteristic_uuid, limit),
        )
    }

    fn sample_rssi(
        &self,
        device: &DeviceHandle,
        duration: Duration,
        max_samples: usize,
    ) -> Result<Vec<i16>, PairingError> {
        let duration = step_limit(duration);
        self.run(
            duration.saturating_add(call_limit().saturating_mul(4)),
            sample_rssi_async(device, duration, max_samples),
        )
    }

    fn device_for_address(&self, address: &str) -> Result<Option<DeviceHandle>, PairingError> {
        self.run(
            call_limit().saturating_mul(2),
            device_for_address_async(address),
        )
    }

    fn remove_bond(&self, device: &DeviceHandle) -> Result<(), PairingError> {
        self.run(call_limit().saturating_mul(2), remove_bond_async(device))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "unit test")]
mod tests {
    use super::*;

    #[test]
    fn client_targets_the_pinned_system_bus() {
        assert_eq!(
            ZbusPairingBluez::new().unwrap().address(),
            SYSTEM_BUS_ADDRESS
        );
    }

    fn device(
        address: &str,
        kind: &str,
        paired: bool,
    ) -> HashMap<String, HashMap<String, OwnedVariant>> {
        let mut props = HashMap::new();
        props.insert(
            "Address".to_string(),
            OwnedVariant::try_from(Variant::from(address)).unwrap(),
        );
        props.insert(
            "AddressType".to_string(),
            OwnedVariant::try_from(Variant::from(kind)).unwrap(),
        );
        props.insert(
            "Paired".to_string(),
            OwnedVariant::try_from(Variant::from(paired)).unwrap(),
        );
        let mut ifaces = HashMap::new();
        ifaces.insert(DEVICE_IFACE.to_string(), props);
        ifaces
    }

    fn path(p: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(p).unwrap()
    }

    /// Review MAJOR of #682: after bonding, BlueZ keeps the object `dev_<RPA>` while `Address`
    /// becomes the identity address; the lookup goes by the properties, never by the path.
    #[test]
    fn lookup_finds_the_bonded_object_whose_path_names_the_private_address() {
        let mut objects: Objects = HashMap::new();
        objects.insert(
            path("/org/bluez/hci0/dev_5A_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", true),
        );
        objects.insert(
            path("/org/bluez/hci0/dev_00_1A_7D_DA_71_13"),
            device("00:1A:7D:DA:71:13", "public", false),
        );
        let handle = pick_device(&objects, "C4:11:22:33:44:55").unwrap().unwrap();
        assert_eq!(
            handle.object_path(),
            "/org/bluez/hci0/dev_5A_11_22_33_44_55"
        );
        assert!(pick_device(&objects, "C4:11:22:33:44:66")
            .unwrap()
            .is_none());
        // A private address with the same text never matches.
        let mut private: Objects = HashMap::new();
        private.insert(
            path("/org/bluez/hci0/dev_4A_11_22_33_44_55"),
            device("4A:11:22:33:44:55", "random", true),
        );
        assert!(pick_device(&private, "4A:11:22:33:44:55")
            .unwrap()
            .is_none());
        // Two unbonded objects with the identity address are ambiguous.
        objects.insert(
            path("/org/bluez/hci0/dev_6B_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", false),
        );
        assert!(
            pick_device(&objects, "C4:11:22:33:44:55")
                .unwrap()
                .is_some(),
            "one bonded wins"
        );
        objects.insert(
            path("/org/bluez/hci0/dev_7C_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", true),
        );
        assert_eq!(
            pick_device(&objects, "C4:11:22:33:44:55"),
            Err(PairingError::Malformed)
        );
    }

    #[test]
    fn step_limits_are_clamped() {
        assert_eq!(
            step_limit(Duration::from_secs(3_600)),
            Duration::from_millis(MAX_STEP_TIMEOUT_MS)
        );
        assert_eq!(step_limit(Duration::from_secs(1)), Duration::from_secs(1));
    }
}
