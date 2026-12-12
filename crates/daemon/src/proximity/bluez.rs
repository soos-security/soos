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

use soos_proximity::IdentityAddress;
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
    }

    /// The object path of the device whose `Address` / `AddressType` is `address`, from one
    /// bounded `GetManagedObjects` (cached); `None` when BlueZ knows no such device.
    async fn device_object(&self, address: &IdentityAddress) -> Result<Option<String>, BluezError> {
        if let Some(path) = self.device.lock().await.clone() {
            return Ok(Some(path));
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
        if let Some(path) = &found {
            *self.device.lock().await = Some(path.clone());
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
/// `AddressType` (public, or static random: two most significant bits set); a bonded object
/// is preferred. At most [`MAX_DEVICE_OBJECTS`] objects are inspected.
fn find_device_object(objects: &Objects, address: &IdentityAddress) -> Option<String> {
    let wanted = address.to_bluez_string();
    let prefix = format!("{ADAPTER_PATH}/dev_");
    let mut fallback = None;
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
        let paired = matches!(
            device.get("Paired").map(|v| &**v),
            Some(Variant::Bool(true))
        );
        if paired {
            return Some(path.as_str().to_string());
        }
        fallback.get_or_insert_with(|| path.as_str().to_string());
    }
    fallback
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

    #[test]
    fn client_targets_the_pinned_system_bus() {
        assert_eq!(ZbusBluez::new().address(), SYSTEM_BUS_ADDRESS);
    }
}
