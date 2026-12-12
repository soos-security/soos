//! Production [`BluezAdapter`]: `org.bluez` on the pinned system bus address
//! ([`SYSTEM_BUS_ADDRESS`], never the environment). The connection registers no object server,
//! no well-known name and no signal match. Every round trip is bounded twice: by the zbus
//! `method_timeout` and by an explicit `tokio::time::timeout` of [`BLUEZ_CALL_TIMEOUT_MS`]
//! (the monitor adds its own deadline on top). The first adapter (`hci0`) is used.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::time::Duration;

use soos_proximity::IdentityAddress;
use zbus::{OwnedVariant, Variant};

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

/// BlueZ access over the pinned system bus; no I/O before the first [`BluezAdapter::connect`].
#[derive(Debug, Default)]
pub struct ZbusBluez {
    slot: tokio::sync::Mutex<Option<zbus::Connection>>,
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

/// BlueZ object path of a device on the first adapter (`dev_XX_XX_XX_XX_XX_XX`).
fn device_path(address: &IdentityAddress) -> String {
    format!(
        "{ADAPTER_PATH}/dev_{}",
        address.to_bluez_string().replace(':', "_")
    )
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
        let path = device_path(address);
        let reply = match self
            .call(&path, PROPERTIES_IFACE, "Get", &(DEVICE_IFACE, "RSSI"))
            .await
        {
            Ok(message) => message,
            Err(CallFailure::Method(name)) if NO_READING_ERRORS.contains(&name.as_str()) => {
                return Ok(None)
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

    #[test]
    fn device_path_uses_the_bluez_object_form() {
        let address = IdentityAddress::parse("a4:c1:38:00:11:22").unwrap();
        assert_eq!(
            device_path(&address),
            "/org/bluez/hci0/dev_A4_C1_38_00_11_22"
        );
    }

    #[test]
    fn client_targets_the_pinned_system_bus() {
        assert_eq!(ZbusBluez::new().address(), SYSTEM_BUS_ADDRESS);
    }
}
