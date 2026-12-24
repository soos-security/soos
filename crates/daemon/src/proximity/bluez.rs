//! Production [`BluezAdapter`]: `org.bluez` on the pinned system bus address
//! ([`SYSTEM_BUS_ADDRESS`], never the environment). The connection registers no object server,
//! no well-known name and no signal match. Every round trip is bounded twice: by the zbus
//! `method_timeout` and by an explicit `tokio::time::timeout` of [`BLUEZ_CALL_TIMEOUT_MS`]
//! (the monitor adds its own deadline on top). The first adapter (`hci0`) is used.
//!
//! The device object is found by its `Address` / `AddressType` properties through one bounded
//! `GetManagedObjects`, never from an object path built from the identity address: BlueZ names
//! the object after the address the phone was first seen with (a resolvable private address)
//! and keeps that path after bonding (review MAJOR of GitHub #682). The resolved path is cached
//! until BlueZ forgets it or the connection is reset.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::time::Duration;

use soos_proximity::{link_step, IdentityAddress, LinkStep};
use zbus::{OwnedObjectPath, OwnedVariant, Variant};

use super::adapter::{BluezAdapter, BluezError};
use super::BLUEZ_CALL_TIMEOUT_MS;
use crate::presence::logind::method_error_name;
use crate::presence::{DBUS_CONNECT_TIMEOUT_MS, SYSTEM_BUS_ADDRESS};

/// BlueZ bus name (owned by root only).
const BLUEZ_DESTINATION: &str = "org.bluez";
/// Object of the first Bluetooth adapter.
const ADAPTER_PATH: &str = "/org/bluez/hci0";
/// Adapter interface.
const ADAPTER_IFACE: &str = "org.bluez.Adapter1";
/// Device interface.
const DEVICE_IFACE: &str = "org.bluez.Device1";
/// Standard properties interface.
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
/// Standard object manager interface (BlueZ serves it at `/`).
const OBJECT_MANAGER_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
/// Most device objects inspected in one lookup.
const MAX_DEVICE_OBJECTS: usize = 256;
/// After a lookup that found no device object (or an ambiguous one), no `GetManagedObjects` is
/// sent again before this delay (review of #823): the phone is out of range, and one poll per
/// second must not list every BlueZ object each time.
pub const DEVICE_LOOKUP_RETRY_MS: u64 = 3_000;

/// The not-found cache of the device lookup: one deadline, nothing else.
#[derive(Debug, Default, Clone, Copy)]
struct LookupThrottle {
    retry_at: Option<std::time::Instant>,
}

impl LookupThrottle {
    /// `true` when a lookup may run at `now`.
    fn allows(&self, now: std::time::Instant) -> bool {
        self.retry_at.is_none_or(|at| now >= at)
    }

    /// Records a lookup that found nothing at `now`.
    fn note_miss(&mut self, now: std::time::Instant) {
        self.retry_at = now.checked_add(Duration::from_millis(DEVICE_LOOKUP_RETRY_MS));
    }

    /// Forgets the miss (connection reset).
    fn clear(&mut self) {
        self.retry_at = None;
    }
}
/// Error names meaning "no adapter".
const MISSING_ERRORS: [&str; 2] = [
    "org.freedesktop.DBus.Error.UnknownObject",
    "org.freedesktop.DBus.Error.ServiceUnknown",
];
/// Error names meaning "the adapter is off or not ready".
const OFF_ERRORS: [&str; 2] = ["org.bluez.Error.NotReady", "org.bluez.Error.Failed"];
/// Error name of a discovery this connection already started.
const IN_PROGRESS: &str = "org.bluez.Error.InProgress";
/// Error names of an RSSI read meaning "no reading" (device object gone, property absent).
const NO_READING_ERRORS: [&str; 2] = [
    "org.freedesktop.DBus.Error.UnknownObject",
    "org.freedesktop.DBus.Error.InvalidArgs",
];
/// Bound of the queue of unsolicited messages held by the connection.
const MAX_QUEUED_MESSAGES: NonZeroUsize = match NonZeroUsize::new(16) {
    Some(n) => n,
    None => NonZeroUsize::MIN,
};

/// One call failure, before mapping.
enum CallFailure {
    /// BlueZ answered with this error name.
    Method(String),
    /// Transport failure or timeout: the connection is dropped.
    Transport(BluezError),
}

/// The reply of `GetManagedObjects`: object path → interface → property → value.
type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

/// BlueZ access over the pinned system bus; no I/O before the first [`BluezAdapter::connect`].
#[derive(Debug, Default)]
pub struct ZbusBluez {
    slot: tokio::sync::Mutex<Option<zbus::Connection>>,
    /// The object path resolved for the paired device (never logged).
    device: tokio::sync::Mutex<Option<String>>,
    /// When the last lookup found nothing, the earliest time of the next one.
    lookup: tokio::sync::Mutex<LookupThrottle>,
    /// Tap unlock characteristic object paths by (device object, UUID) (GitHub #684); every hit
    /// is re-checked with one bounded `UUID` read before use; cleared by [`Self::reset`] and
    /// after any failed call on one of them.
    tap_paths: tokio::sync::Mutex<TapPathCache>,
}

/// Resolved tap characteristic paths, keyed by (device object path, UUID). Only the current
/// device's entries are kept, so it holds at most one entry per tap UUID.
#[derive(Debug, Default)]
struct TapPathCache {
    paths: HashMap<(String, &'static str), String>,
}

impl TapPathCache {
    /// The cached path of `uuid` under `device`, if any (not yet verified).
    fn get(&self, device: &str, uuid: &'static str) -> Option<String> {
        self.paths.get(&(device.to_string(), uuid)).cloned()
    }

    /// Stores `path` for (`device`, `uuid`), dropping every entry of another device.
    fn insert(&mut self, device: &str, uuid: &'static str, path: String) {
        self.paths.retain(|(cached, _), _| cached == device);
        self.paths.insert((device.to_string(), uuid), path);
    }

    /// Drops every entry of `uuid`.
    fn forget(&mut self, uuid: &'static str) {
        self.paths.retain(|(_, cached), _| *cached != uuid);
    }

    /// Drops everything (connection reset).
    fn clear(&mut self) {
        self.paths.clear();
    }

    /// Number of entries.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.paths.len()
    }
}

/// `true` when a cached tap characteristic `path` may be used: a strict child of the current
/// `device` object, and BlueZ `reported` the requested `uuid` as its `GattCharacteristic1.UUID`
/// (ASCII case-insensitive, as [`find_characteristic`]). Anything else is refused.
fn cached_tap_path_verified(device: &str, path: &str, uuid: &str, reported: &OwnedVariant) -> bool {
    let under_device = path
        .strip_prefix(device)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|child| !child.is_empty());
    under_device
        && !uuid.is_empty()
        && matches!(&**reported, Variant::Str(s) if s.as_str().eq_ignore_ascii_case(uuid))
}

impl ZbusBluez {
    /// Creates the client; performs no I/O.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The pinned system bus address.
    #[must_use]
    pub const fn address(&self) -> &'static str {
        SYSTEM_BUS_ADDRESS
    }

    async fn reset(&self) {
        *self.slot.lock().await = None;
        *self.device.lock().await = None;
        self.lookup.lock().await.clear();
        self.tap_paths.lock().await.clear();
    }

    /// The object path of the device whose `Address` / `AddressType` is `address`, from one
    /// bounded `GetManagedObjects` (cached); `None` when BlueZ knows no such device or several
    /// (ambiguous). A miss is cached for [`DEVICE_LOOKUP_RETRY_MS`].
    async fn device_object(&self, address: &IdentityAddress) -> Result<Option<String>, BluezError> {
        if let Some(path) = self.device.lock().await.clone() {
            return Ok(Some(path));
        }
        if !self.lookup.lock().await.allows(std::time::Instant::now()) {
            return Ok(None);
        }
        let reply = self
            .call("/", OBJECT_MANAGER_IFACE, "GetManagedObjects", &())
            .await
            .map_err(Self::adapter_failure)?;
        let Ok(objects) = reply.body().deserialize::<Objects>() else {
            self.reset().await;
            return Err(BluezError::Malformed);
        };
        let found = find_device_object(&objects, address);
        match &found {
            Some(path) => *self.device.lock().await = Some(path.clone()),
            None => self
                .lookup
                .lock()
                .await
                .note_miss(std::time::Instant::now()),
        }
        Ok(found)
    }

    /// One bounded method call to BlueZ on the held connection.
    async fn call<B>(
        &self,
        path: &str,
        interface: &str,
        method: &'static str,
        body: &B,
    ) -> Result<zbus::Message, CallFailure>
    where
        B: serde::Serialize + zbus::DynamicType + Sync,
    {
        let connection = self
            .slot
            .lock()
            .await
            .as_ref()
            .cloned()
            .ok_or(CallFailure::Transport(BluezError::BusUnavailable))?;
        let reply = tokio::time::timeout(
            Duration::from_millis(BLUEZ_CALL_TIMEOUT_MS),
            connection.call_method(Some(BLUEZ_DESTINATION), path, Some(interface), method, body),
        )
        .await;
        match reply {
            Ok(Ok(message)) => Ok(message),
            Ok(Err(error)) => match method_error_name(&error) {
                Some(name) => Err(CallFailure::Method(name)),
                None => {
                    self.reset().await;
                    Err(CallFailure::Transport(BluezError::BusUnavailable))
                }
            },
            Err(_) => {
                self.reset().await;
                Err(CallFailure::Transport(BluezError::Timeout))
            }
        }
    }

    /// Maps an adapter call failure.
    fn adapter_failure(failure: CallFailure) -> BluezError {
        match failure {
            CallFailure::Method(name) if MISSING_ERRORS.contains(&name.as_str()) => {
                BluezError::AdapterMissing
            }
            CallFailure::Method(name) if OFF_ERRORS.contains(&name.as_str()) => {
                BluezError::PoweredOff
            }
            CallFailure::Method(_) => BluezError::Call,
            CallFailure::Transport(error) => error,
        }
    }
}

/// The device object of the first adapter whose `Address` is `address` with a stable
/// `AddressType` (public, or static random: two most significant bits set). The pairing side's
/// rule (`soos_bluez_pairing`, review of #823): a lone match, or the single bonded one among
/// several; anything else is ambiguous and gives `None` (no reading). At most
/// [`MAX_DEVICE_OBJECTS`] objects are inspected.
fn find_device_object(objects: &Objects, address: &IdentityAddress) -> Option<String> {
    let wanted = address.to_bluez_string();
    let prefix = format!("{ADAPTER_PATH}/dev_");
    let mut matches = 0_usize;
    let mut only = None;
    let mut bonded = 0_usize;
    let mut only_bonded = None;
    for (path, interfaces) in objects.iter().take(MAX_DEVICE_OBJECTS) {
        if !path.as_str().starts_with(&prefix) {
            continue;
        }
        let Some(device) = interfaces.get(DEVICE_IFACE) else {
            continue;
        };
        let text = device.get("Address").and_then(|v| match &**v {
            Variant::Str(s) => Some(s.as_str().to_string()),
            _ => None,
        });
        let kind = device.get("AddressType").and_then(|v| match &**v {
            Variant::Str(s) => Some(s.as_str().to_string()),
            _ => None,
        });
        let stable = match kind.as_deref() {
            Some("public") => true,
            Some("random") => address.as_bytes().first().is_some_and(|b| b & 0xC0 == 0xC0),
            _ => false,
        };
        if !stable || !text.is_some_and(|t| t.eq_ignore_ascii_case(&wanted)) {
            continue;
        }
        matches = matches.saturating_add(1);
        only = Some(path.as_str().to_string());
        if matches!(
            device.get("Paired").map(|v| &**v),
            Some(Variant::Bool(true))
        ) {
            bonded = bonded.saturating_add(1);
            only_bonded = Some(path.as_str().to_string());
        }
    }
    match (matches, bonded) {
        (1, _) => only,
        (_, 1) => only_bonded,
        _ => None,
    }
}

impl BluezAdapter for ZbusBluez {
    async fn connect(&self) -> Result<(), BluezError> {
        let mut slot = self.slot.lock().await;
        if slot.is_some() {
            return Ok(());
        }
        let builder = zbus::connection::Builder::address(self.address())
            .method_timeout(Duration::from_millis(BLUEZ_CALL_TIMEOUT_MS))
            .max_queued(MAX_QUEUED_MESSAGES);
        match tokio::time::timeout(
            Duration::from_millis(DBUS_CONNECT_TIMEOUT_MS),
            builder.build(),
        )
        .await
        {
            Ok(Ok(connection)) => {
                *slot = Some(connection);
                Ok(())
            }
            Ok(Err(_)) => Err(BluezError::BusUnavailable),
            Err(_) => Err(BluezError::Timeout),
        }
    }

    async fn start_discovery(&self, address: &IdentityAddress) -> Result<(), BluezError> {
        let pattern = address.to_bluez_string();
        let mut filter: HashMap<&str, Variant<'_>> = HashMap::new();
        filter.insert("Transport", Variant::from("le"));
        filter.insert("DuplicateData", Variant::from(true));
        filter.insert("Pattern", Variant::from(pattern.as_str()));
        self.call(
            ADAPTER_PATH,
            ADAPTER_IFACE,
            "SetDiscoveryFilter",
            &(filter,),
        )
        .await
        .map_err(Self::adapter_failure)?;
        match self
            .call(ADAPTER_PATH, ADAPTER_IFACE, "StartDiscovery", &())
            .await
        {
            Ok(_) => Ok(()),
            Err(CallFailure::Method(name)) if name == IN_PROGRESS => Ok(()),
            Err(failure) => Err(Self::adapter_failure(failure)),
        }
    }

    async fn device_rssi(&self, address: &IdentityAddress) -> Result<Option<i16>, BluezError> {
        let Some(path) = self.device_object(address).await? else {
            return Ok(None);
        };
        let reply = match self
            .call(&path, PROPERTIES_IFACE, "Get", &(DEVICE_IFACE, "RSSI"))
            .await
        {
            Ok(message) => message,
            Err(CallFailure::Method(name)) if NO_READING_ERRORS.contains(&name.as_str()) => {
                // The object may be gone: resolve it again on the next reading.
                *self.device.lock().await = None;
                return Ok(None);
            }
            Err(failure) => return Err(Self::adapter_failure(failure)),
        };
        let Ok(value) = reply.body().deserialize::<OwnedVariant>() else {
            self.reset().await;
            return Err(BluezError::Malformed);
        };
        match &*value {
            Variant::I16(rssi) => Ok(Some(*rssi)),
            _ => {
                self.reset().await;
                Err(BluezError::Malformed)
            }
        }
    }
}

/// GATT characteristic interface of BlueZ (tap unlock, GitHub #684).
const GATT_CHARACTERISTIC_IFACE: &str = "org.bluez.GattCharacteristic1";

/// The one characteristic with `uuid` under `device` (`<device>/serviceXXXX/charYYYY`); none or
/// several is `None`.
fn find_characteristic(objects: &Objects, device: &str, uuid: &str) -> Option<String> {
    let prefix = format!("{device}/");
    let mut found = objects
        .iter()
        .take(MAX_DEVICE_OBJECTS)
        .filter(|(path, _)| path.as_str().starts_with(&prefix))
        .filter(|(_, interfaces)| {
            interfaces
                .get(GATT_CHARACTERISTIC_IFACE)
                .and_then(|props| props.get("UUID"))
                .is_some_and(
                    |v| matches!(&**v, Variant::Str(s) if s.as_str().eq_ignore_ascii_case(uuid)),
                )
        })
        .map(|(path, _)| path.as_str().to_string());
    match (found.next(), found.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

impl ZbusBluez {
    /// Checks that BlueZ reports the bonded phone connected (it keeps the encrypted LE link up
    /// through the GATT profile, GitHub #917; nothing is connected from here) and resolves the
    /// tap characteristic `uuid` under it. Every call is bounded by [`BLUEZ_CALL_TIMEOUT_MS`].
    async fn tap_characteristic(
        &self,
        address: &IdentityAddress,
        uuid: &'static str,
    ) -> Result<String, BluezError> {
        BluezAdapter::connect(self).await?;
        let Some(device) = self.device_object(address).await? else {
            return Err(BluezError::Call);
        };
        // GitHub #917: never `Device1.Connect` (it brings up the phone's classic profiles); the
        // GATT profile of `gatt_link` makes BlueZ auto-connect the phone over LE.
        let get = self.call(
            &device,
            PROPERTIES_IFACE,
            "Get",
            &(DEVICE_IFACE, "Connected"),
        );
        let reply = get.await.map_err(Self::adapter_failure)?;
        let connected = reply
            .body()
            .deserialize::<OwnedVariant>()
            .ok()
            .and_then(|value| bool::try_from(&*value).ok());
        if link_step(connected) == LinkStep::Wait {
            return Err(BluezError::Call);
        }
        let cached = self.tap_paths.lock().await.get(&device, uuid);
        if let Some(path) = cached {
            // A re-pair, another device or a re-enumerated GATT database may leave the cached
            // object stale or pointing elsewhere: one bounded read of its UUID before any use.
            let verified = match self
                .call(
                    &path,
                    PROPERTIES_IFACE,
                    "Get",
                    &(GATT_CHARACTERISTIC_IFACE, "UUID"),
                )
                .await
            {
                Ok(reply) => reply
                    .body()
                    .deserialize::<OwnedVariant>()
                    .is_ok_and(|value| cached_tap_path_verified(&device, &path, uuid, &value)),
                Err(CallFailure::Method(_)) => false,
                Err(CallFailure::Transport(error)) => return Err(error),
            };
            if verified {
                return Ok(path);
            }
            self.tap_paths.lock().await.forget(uuid);
        }
        let reply = self
            .call("/", OBJECT_MANAGER_IFACE, "GetManagedObjects", &())
            .await
            .map_err(Self::adapter_failure)?;
        let Ok(objects) = reply.body().deserialize::<Objects>() else {
            self.reset().await;
            return Err(BluezError::Malformed);
        };
        let path = find_characteristic(&objects, &device, uuid).ok_or(BluezError::Call)?;
        self.tap_paths
            .lock()
            .await
            .insert(&device, uuid, path.clone());
        Ok(path)
    }

    /// Forgets the cached path of `uuid` after a failed call on it.
    async fn forget_tap_path(&self, uuid: &'static str) {
        self.tap_paths.lock().await.forget(uuid);
    }
}

impl super::tap_unlock::TapTransport for ZbusBluez {
    async fn write_challenge(
        &self,
        address: &IdentityAddress,
        challenge: &[u8; soos_proximity::CHALLENGE_LEN],
    ) -> Result<(), BluezError> {
        let path = self
            .tap_characteristic(address, soos_proximity::TAP_CHALLENGE_CHARACTERISTIC_UUID)
            .await?;
        let mut options: HashMap<&str, Variant<'_>> = HashMap::new();
        options.insert("type", Variant::from("request"));
        let uuid = soos_proximity::TAP_CHALLENGE_CHARACTERISTIC_UUID;
        match self
            .call(
                &path,
                GATT_CHARACTERISTIC_IFACE,
                "WriteValue",
                &(challenge.to_vec(), options),
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(failure) => {
                self.forget_tap_path(uuid).await;
                Err(Self::adapter_failure(failure))
            }
        }
    }

    async fn read_answer(&self, address: &IdentityAddress) -> Result<Vec<u8>, BluezError> {
        let path = self
            .tap_characteristic(address, soos_proximity::TAP_RESPONSE_CHARACTERISTIC_UUID)
            .await?;
        let options: HashMap<&str, Variant<'_>> = HashMap::new();
        let reply = match self
            .call(&path, GATT_CHARACTERISTIC_IFACE, "ReadValue", &(options,))
            .await
        {
            Ok(reply) => reply,
            Err(failure) => {
                self.forget_tap_path(soos_proximity::TAP_RESPONSE_CHARACTERISTIC_UUID)
                    .await;
                return Err(Self::adapter_failure(failure));
            }
        };
        match reply.body().deserialize::<Vec<u8>>() {
            Ok(value) if value.len() <= super::tap_unlock::MAX_TAP_ANSWER_LEN => Ok(value),
            Ok(_) | Err(_) => Err(BluezError::Malformed),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "unit test")]
mod tests {
    use super::*;

    fn device(
        address: &str,
        kind: &str,
        paired: bool,
    ) -> HashMap<String, HashMap<String, OwnedVariant>> {
        let mut props = HashMap::new();
        for (name, value) in [
            ("Address", Variant::from(address)),
            ("AddressType", Variant::from(kind)),
        ] {
            props.insert(name.to_string(), OwnedVariant::try_from(value).unwrap());
        }
        props.insert(
            "Paired".to_string(),
            OwnedVariant::try_from(Variant::from(paired)).unwrap(),
        );
        HashMap::from([(DEVICE_IFACE.to_string(), props)])
    }

    fn path(p: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(p).unwrap()
    }

    /// A device seen under its public address keeps the `dev_<address>` object form.
    #[test]
    fn device_path_uses_the_bluez_object_form() {
        let address = IdentityAddress::parse("a4:c1:38:00:11:22").unwrap();
        let objects: Objects = HashMap::from([(
            path("/org/bluez/hci0/dev_A4_C1_38_00_11_22"),
            device("A4:C1:38:00:11:22", "public", true),
        )]);
        assert_eq!(
            find_device_object(&objects, &address).as_deref(),
            Some("/org/bluez/hci0/dev_A4_C1_38_00_11_22")
        );
    }

    /// Review MAJOR of #682: a phone bonded while advertising a resolvable private address
    /// keeps the object `dev_<RPA>`; the lookup goes by `Address` / `AddressType`.
    #[test]
    fn device_object_is_found_by_address_not_by_path() {
        let address = IdentityAddress::parse("C4:11:22:33:44:55").unwrap();
        let mut objects: Objects = HashMap::from([
            (
                path("/org/bluez/hci0/dev_5A_11_22_33_44_55"),
                device("C4:11:22:33:44:55", "random", true),
            ),
            (
                path("/org/bluez/hci0/dev_C4_11_22_33_44_66"),
                device("C4:11:22:33:44:66", "random", true),
            ),
        ]);
        assert_eq!(
            find_device_object(&objects, &address).as_deref(),
            Some("/org/bluez/hci0/dev_5A_11_22_33_44_55")
        );
        // The path that names the identity address is not the device when its properties
        // say otherwise.
        objects.clear();
        objects.insert(
            path("/org/bluez/hci0/dev_C4_11_22_33_44_55"),
            device("4A:00:00:00:00:01", "random", false),
        );
        assert_eq!(find_device_object(&objects, &address), None);
        // A bonded object wins over an unbonded one with the same address.
        objects.insert(
            path("/org/bluez/hci0/dev_6B_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", false),
        );
        objects.insert(
            path("/org/bluez/hci0/dev_7C_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", true),
        );
        assert_eq!(
            find_device_object(&objects, &address).as_deref(),
            Some("/org/bluez/hci0/dev_7C_11_22_33_44_55")
        );
        // Another adapter's object is ignored.
        let other: Objects = HashMap::from([(
            path("/org/bluez/hci1/dev_5A_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", true),
        )]);
        assert_eq!(find_device_object(&other, &address), None);
    }

    /// PXY44 (review of #823): the pairing side's rule. One match, or the single bonded one among
    /// several; two bonded matches, or several unbonded ones, are ambiguous and give no reading.
    #[test]
    fn several_bonded_matches_are_ambiguous() {
        let address = IdentityAddress::parse("C4:11:22:33:44:55").unwrap();
        let mut objects: Objects = HashMap::from([(
            path("/org/bluez/hci0/dev_6B_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", false),
        )]);
        // A lone unbonded match is the device.
        assert_eq!(
            find_device_object(&objects, &address).as_deref(),
            Some("/org/bluez/hci0/dev_6B_11_22_33_44_55")
        );
        // Two unbonded matches: ambiguous.
        objects.insert(
            path("/org/bluez/hci0/dev_7C_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", false),
        );
        assert_eq!(find_device_object(&objects, &address), None);
        // One bonded among them: that one.
        objects.insert(
            path("/org/bluez/hci0/dev_5A_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", true),
        );
        assert_eq!(
            find_device_object(&objects, &address).as_deref(),
            Some("/org/bluez/hci0/dev_5A_11_22_33_44_55")
        );
        // Two bonded: ambiguous, whatever the iteration order.
        objects.insert(
            path("/org/bluez/hci0/dev_4D_11_22_33_44_55"),
            device("C4:11:22:33:44:55", "random", true),
        );
        assert_eq!(find_device_object(&objects, &address), None);
    }

    /// PXY44 (review of #823): a lookup that found nothing is not repeated for
    /// `DEVICE_LOOKUP_RETRY_MS`; a reset allows it at once; the state is one deadline.
    #[test]
    fn missed_lookup_is_throttled_and_bounded() {
        let start = std::time::Instant::now();
        let mut throttle = LookupThrottle::default();
        assert!(throttle.allows(start), "a first lookup is allowed");
        throttle.note_miss(start);
        assert!(!throttle.allows(start));
        let almost = start + Duration::from_millis(DEVICE_LOOKUP_RETRY_MS - 1);
        assert!(!throttle.allows(almost));
        let after = start + Duration::from_millis(DEVICE_LOOKUP_RETRY_MS);
        assert!(throttle.allows(after));
        throttle.note_miss(after);
        throttle.clear();
        assert!(throttle.allows(after), "a reset allows a lookup at once");
        assert!((1_000..=10_000).contains(&DEVICE_LOOKUP_RETRY_MS));
        assert_eq!(
            std::mem::size_of::<LookupThrottle>(),
            std::mem::size_of::<Option<std::time::Instant>>()
        );
    }

    #[test]
    fn client_targets_the_pinned_system_bus() {
        assert_eq!(ZbusBluez::new().address(), SYSTEM_BUS_ADDRESS);
    }
}

/// Cached tap characteristic paths are re-checked before use (review follow-up of GitHub #684).
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "unit test")]
mod tap_path_cache_tests {
    use super::*;
    use soos_proximity::{TAP_CHALLENGE_CHARACTERISTIC_UUID, TAP_RESPONSE_CHARACTERISTIC_UUID};

    const DEV_A: &str = "/org/bluez/hci0/dev_5A_11_22_33_44_55";
    const DEV_B: &str = "/org/bluez/hci0/dev_6B_11_22_33_44_55";

    fn uuid_variant(text: &str) -> OwnedVariant {
        OwnedVariant::try_from(Variant::from(text)).unwrap()
    }

    /// PTU29: the cache is keyed by (device object, UUID); a path resolved under one device is
    /// never returned for another; storing a path for a new device drops every entry of the old
    /// one (at most one entry per UUID); forgetting a UUID and a reset empty it.
    #[test]
    fn test_ptu29_cache_is_keyed_by_device_and_uuid() {
        let challenge = TAP_CHALLENGE_CHARACTERISTIC_UUID;
        let response = TAP_RESPONSE_CHARACTERISTIC_UUID;
        let mut cache = TapPathCache::default();
        assert_eq!(cache.get(DEV_A, challenge), None);
        cache.insert(DEV_A, challenge, format!("{DEV_A}/service0010/char0011"));
        cache.insert(DEV_A, response, format!("{DEV_A}/service0010/char0013"));
        assert_eq!(
            cache.get(DEV_A, challenge).as_deref(),
            Some("/org/bluez/hci0/dev_5A_11_22_33_44_55/service0010/char0011")
        );
        assert_eq!(cache.get(DEV_B, challenge), None, "another device misses");
        assert_eq!(cache.get(DEV_B, response), None, "another device misses");
        assert_eq!(cache.len(), 2);
        // Another paired device (re-pair, new object): the old device's entries go.
        cache.insert(DEV_B, challenge, format!("{DEV_B}/service0020/char0021"));
        assert_eq!(cache.get(DEV_A, challenge), None);
        assert_eq!(cache.get(DEV_A, response), None);
        assert_eq!(cache.len(), 1, "bounded: one device at a time");
        cache.insert(DEV_B, challenge, format!("{DEV_B}/service0030/char0031"));
        assert_eq!(cache.len(), 1, "one entry per (device, UUID)");
        assert_eq!(
            cache.get(DEV_B, challenge).as_deref(),
            Some("/org/bluez/hci0/dev_6B_11_22_33_44_55/service0030/char0031")
        );
        cache.insert(DEV_B, response, format!("{DEV_B}/service0030/char0033"));
        cache.forget(challenge);
        assert_eq!(cache.get(DEV_B, challenge), None);
        assert!(cache.get(DEV_B, response).is_some());
        cache.clear();
        assert_eq!(cache.len(), 0);
    }

    /// PTU30: a cached path is used only when it sits under the current device object and BlueZ
    /// reports the requested UUID for it (ASCII case-insensitive, as `find_characteristic`);
    /// another device, a prefix look-alike, the device object itself, another UUID or a
    /// non-string `UUID` value is refused.
    #[test]
    fn test_ptu30_cached_path_verification() {
        let uuid = TAP_CHALLENGE_CHARACTERISTIC_UUID;
        let path = format!("{DEV_A}/service0010/char0011");
        let upper = uuid.to_ascii_uppercase();
        assert!(cached_tap_path_verified(
            DEV_A,
            &path,
            uuid,
            &uuid_variant(uuid)
        ));
        assert!(cached_tap_path_verified(
            DEV_A,
            &path,
            uuid,
            &uuid_variant(&upper)
        ));
        // Under another device object.
        assert!(!cached_tap_path_verified(
            DEV_B,
            &path,
            uuid,
            &uuid_variant(uuid)
        ));
        // A prefix look-alike: `dev_..._55` is not the parent of `dev_..._551/...`.
        let lookalike = format!("{DEV_A}1/service0010/char0011");
        assert!(!cached_tap_path_verified(
            DEV_A,
            &lookalike,
            uuid,
            &uuid_variant(uuid)
        ));
        // The device object itself, or an empty child.
        assert!(!cached_tap_path_verified(
            DEV_A,
            DEV_A,
            uuid,
            &uuid_variant(uuid)
        ));
        let empty_child = format!("{DEV_A}/");
        assert!(!cached_tap_path_verified(
            DEV_A,
            &empty_child,
            uuid,
            &uuid_variant(uuid)
        ));
        // BlueZ reports another characteristic (re-enumerated GATT database).
        let other = uuid_variant(TAP_RESPONSE_CHARACTERISTIC_UUID);
        assert!(!cached_tap_path_verified(DEV_A, &path, uuid, &other));
        assert!(!cached_tap_path_verified(
            DEV_A,
            &path,
            uuid,
            &uuid_variant("")
        ));
        // A value that is not a string.
        let number = OwnedVariant::try_from(Variant::from(7_u32)).unwrap();
        assert!(!cached_tap_path_verified(DEV_A, &path, uuid, &number));
    }

    /// PTU31: the resolution path. On a cache hit, one bounded `Properties.Get` of the
    /// characteristic `UUID` runs and its answer goes through `cached_tap_path_verified` before
    /// the path is returned; a refused check forgets the entry and falls back to
    /// `GetManagedObjects`; a fresh resolution is stored under the current device object.
    #[test]
    fn test_ptu31_cache_hit_is_verified_before_use() {
        let source = include_str!("bluez.rs");
        let body = source
            .split("async fn tap_characteristic(")
            .nth(1)
            .and_then(|rest| rest.split("\n    }\n").next())
            .unwrap();
        let hit = body.find("tap_paths.lock().await.get(").unwrap();
        let get = body
            .find("(GATT_CHARACTERISTIC_IFACE, \"UUID\")")
            .expect("one Get of the characteristic UUID");
        let verified = body.find("cached_tap_path_verified(").unwrap();
        let fallback = body.find("\"GetManagedObjects\"").unwrap();
        assert!(hit < get && get < verified && verified < fallback);
        assert!(body.contains("PROPERTIES_IFACE"));
        assert!(
            body.contains("self.call("),
            "through the bounded call helper"
        );
        assert!(
            body.contains(".forget(uuid)"),
            "a refused entry is forgotten"
        );
        assert!(
            body.contains(".insert(&device, uuid,"),
            "keyed by the device object"
        );
        assert_eq!(
            body.matches("return Ok(path)").count(),
            1,
            "one early return"
        );
    }
}
