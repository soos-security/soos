//! BlueZ bonding client of `soos-admin proximity pair | unpair` (GitHub #682; ADR 2026-12-12
//! "Proximity Pairing, Calibration and the Phone Contract"; `Docs/BLUEZ_PAIRING_CRATE.md`).
//!
//! - [`PairingBluez`]: the synchronous seam the admin CLI drives (mocked in its tests,
//!   `AI/MOCK_STRATEGY.md` "Proximity Token Doubles");
//! - [`ZbusPairingBluez`]: the production client on the pinned system bus address
//!   ([`SYSTEM_BUS_ADDRESS`], never the environment). Every BlueZ call is bounded.
//!
//! The crate moves strings and bytes only: the address, key and RSSI validation, the
//! calibration and the store belong to the caller (`soos-admin-cli` with `soos-proximity`).
//! [`DeviceHandle`], [`DeviceAddress`] and [`ConfirmationCode`] are redacted in `Debug` and have
//! no `Display`; [`PairingError`] carries no payload. Nothing here logs, prints or touches a file.

#![forbid(unsafe_code)]

use std::fmt;
use std::time::Duration;

mod zbus_client;

pub use zbus_client::ZbusPairingBluez;

/// The system bus, pinned (never `DBUS_SYSTEM_BUS_ADDRESS`).
pub const SYSTEM_BUS_ADDRESS: &str = "unix:path=/run/dbus/system_bus_socket";
/// Bound of one ordinary BlueZ call (ms).
pub const CALL_TIMEOUT_MS: u64 = 2_000;
/// Longest bond a caller may ask for (ms); a longer timeout is clamped.
pub const MAX_BOND_TIMEOUT_MS: u64 = 120_000;
/// Longest scan, characteristic read or RSSI sampling a caller may ask for (ms).
pub const MAX_STEP_TIMEOUT_MS: u64 = 60_000;
/// Largest characteristic value accepted (bytes).
pub const MAX_CHARACTERISTIC_LEN: usize = 512;
/// Most devices advertising the service that one scan keeps track of.
pub const MAX_CANDIDATES: usize = 8;
/// Object path of the first Bluetooth adapter.
pub const ADAPTER_PATH: &str = "/org/bluez/hci0";

/// A BlueZ pairing failure. Carries no address, path, code, key or bus message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PairingError {
    /// The system bus could not be reached, or the connection broke.
    #[error("the system bus is unavailable")]
    BusUnavailable,
    /// A BlueZ call exceeded its deadline.
    #[error("a BlueZ call timed out")]
    Timeout,
    /// No Bluetooth adapter (or no BlueZ).
    #[error("no Bluetooth adapter")]
    AdapterMissing,
    /// The adapter is powered off.
    #[error("the Bluetooth adapter is powered off")]
    AdapterOff,
    /// No device advertising the soos service was seen during the scan.
    #[error("no phone advertising the soos proximity service was found")]
    NoPhoneFound,
    /// More than one device advertises the soos service.
    #[error("several phones advertise the soos proximity service")]
    SeveralPhones,
    /// The phone is already bonded to this PC (remove the old bond first).
    #[error("the phone is already bonded to this PC")]
    AlreadyBonded,
    /// The confirmation code was refused (on the PC or on the phone) or pairing was cancelled.
    #[error("pairing was rejected or cancelled")]
    Rejected,
    /// The pairing agent could not be registered.
    #[error("the pairing agent could not be registered")]
    Agent,
    /// Bonding failed for another reason.
    #[error("bonding failed")]
    BondFailed,
    /// The bonded device does not serve the soos proximity service.
    #[error("the device does not serve the soos proximity service")]
    ServiceMissing,
    /// The service has no public-key characteristic.
    #[error("the soos proximity service has no public-key characteristic")]
    CharacteristicMissing,
    /// A reply did not have the expected shape (or a value is too large).
    #[error("a BlueZ reply was malformed")]
    Malformed,
    /// BlueZ answered with another error.
    #[error("a BlueZ call failed")]
    Call,
}

/// A BlueZ device object (its path names the address, so it is redacted in `Debug`).
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceHandle(String);

impl DeviceHandle {
    /// The device object of `address` (`XX:XX:XX:XX:XX:XX`, hex of either case) on the first
    /// adapter; `None` for any other shape.
    #[must_use]
    pub fn from_address(address: &str) -> Option<Self> {
        let parts: Vec<&str> = address.split(':').collect();
        let ok = parts.len() == 6
            && parts
                .iter()
                .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_hexdigit()));
        ok.then(|| {
            Self(format!(
                "{ADAPTER_PATH}/dev_{}",
                address.to_ascii_uppercase().replace(':', "_")
            ))
        })
    }

    /// The BlueZ object path; for the adapter only, never for output.
    #[must_use]
    pub fn object_path(&self) -> &str {
        &self.0
    }

    pub(crate) fn from_object_path(path: String) -> Self {
        Self(path)
    }
}

impl fmt::Debug for DeviceHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DeviceHandle(<redacted>)")
    }
}

/// Kind of a Bluetooth LE address, as BlueZ reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressKind {
    /// A public (IEEE) address.
    Public,
    /// A random address (static, resolvable or non-resolvable: the caller checks).
    Random,
}

/// The address BlueZ reports for a bonded device (its identity address once the phone
/// distributed its IRK). Redacted in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceAddress {
    /// `XX:XX:XX:XX:XX:XX` as BlueZ spells it.
    pub text: String,
    /// Public or random.
    pub kind: AddressKind,
}

impl fmt::Debug for DeviceAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceAddress")
            .field("text", &"<redacted>")
            .field("kind", &self.kind)
            .finish()
    }
}

/// The six-digit numeric-comparison code BlueZ asks to confirm. Redacted in `Debug`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ConfirmationCode(u32);

impl ConfirmationCode {
    /// Wraps a passkey (`0..=999_999` in the protocol; larger values are kept as they are).
    #[must_use]
    pub const fn new(passkey: u32) -> Self {
        Self(passkey)
    }

    /// The code as the phone shows it: six digits with leading zeros. For the terminal of the
    /// person pairing only, never for a log.
    #[must_use]
    pub fn digits(&self) -> String {
        format!("{:06}", self.0)
    }
}

impl fmt::Debug for ConfirmationCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ConfirmationCode(<redacted>)")
    }
}

/// How a bond completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BondMethod {
    /// BlueZ asked to confirm a code and the confirmer accepted it.
    NumericComparison,
    /// The bond completed without any confirmation (Just Works): the caller refuses it.
    WithoutConfirmation,
}

/// Mockable BlueZ pairing access. Every implementation bounds every call: the production client
/// by [`CALL_TIMEOUT_MS`] per call and the caller's timeouts (clamped) per step.
pub trait PairingBluez {
    /// Connects and checks that the first adapter exists and is powered.
    ///
    /// # Errors
    /// `AdapterMissing`, `AdapterOff`, `BusUnavailable`, `Timeout` or `Call`.
    fn ensure_adapter(&self) -> Result<(), PairingError>;

    /// Scans for `scan_for` and returns the one device advertising `service_uuid`.
    ///
    /// # Errors
    /// `NoPhoneFound`, `SeveralPhones`, `AlreadyBonded` (the device is bonded already), or a
    /// bus failure.
    fn find_phone(
        &self,
        service_uuid: &str,
        scan_for: Duration,
    ) -> Result<DeviceHandle, PairingError>;

    /// Bonds with `device` through a one-shot `DisplayYesNo` agent; `confirm` decides on the
    /// code (it must bound its own wait). The whole bond is bounded by `timeout`.
    ///
    /// # Errors
    /// `Rejected` when the code is refused or pairing is cancelled, `Agent`, `BondFailed`,
    /// `Timeout` or a bus failure.
    fn bond(
        &self,
        device: &DeviceHandle,
        confirm: &mut dyn FnMut(ConfirmationCode) -> bool,
        timeout: Duration,
    ) -> Result<BondMethod, PairingError>;

    /// The address and its kind BlueZ now reports for the bonded `device`.
    ///
    /// # Errors
    /// `Malformed` or a bus failure.
    fn identity_address(&self, device: &DeviceHandle) -> Result<DeviceAddress, PairingError>;

    /// Connects to `device`, waits for its GATT services and reads one characteristic.
    ///
    /// # Errors
    /// `ServiceMissing`, `CharacteristicMissing`, `Malformed` (over
    /// [`MAX_CHARACTERISTIC_LEN`]), `Timeout` or a bus failure.
    fn read_characteristic(
        &self,
        device: &DeviceHandle,
        service_uuid: &str,
        characteristic_uuid: &str,
        timeout: Duration,
    ) -> Result<Vec<u8>, PairingError>;

    /// Samples the RSSI of `device` from its advertisements for `duration`, at most
    /// `max_samples` values (dBm, unvalidated).
    ///
    /// # Errors
    /// A bus failure.
    fn sample_rssi(
        &self,
        device: &DeviceHandle,
        duration: Duration,
        max_samples: usize,
    ) -> Result<Vec<i16>, PairingError>;

    /// Removes the bond of `device`; a device BlueZ does not know is success.
    ///
    /// # Errors
    /// A bus failure.
    fn remove_bond(&self, device: &DeviceHandle) -> Result<(), PairingError>;
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "unit test")]
mod tests {
    use super::*;

    #[test]
    fn handle_paths_and_redaction() {
        let handle = DeviceHandle::from_address("a4:c1:38:00:11:22").unwrap();
        assert_eq!(
            handle.object_path(),
            "/org/bluez/hci0/dev_A4_C1_38_00_11_22"
        );
        assert_eq!(format!("{handle:?}"), "DeviceHandle(<redacted>)");
        for bad in [
            "",
            "a4:c1:38:00:11",
            "a4:c1:38:00:11:2g",
            "a4-c1-38-00-11-22",
            "a4:c1:38:00:11:22:33",
        ] {
            assert!(DeviceHandle::from_address(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn code_and_address_are_redacted() {
        let code = ConfirmationCode::new(42);
        assert_eq!(code.digits(), "000042");
        assert!(!format!("{code:?}").contains("42"));
        let address = DeviceAddress {
            text: "A4:C1:38:00:11:22".into(),
            kind: AddressKind::Random,
        };
        assert!(!format!("{address:?}").contains("A4:C1"));
    }
}
