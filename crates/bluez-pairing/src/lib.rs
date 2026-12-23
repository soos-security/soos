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
    /// Bonding failed for another reason (any BlueZ error of `Pair` without its own class).
    #[error("bonding failed")]
    BondFailed,
    /// Bonding failed: the phone and the PC did not agree on the keys
    /// (`org.bluez.Error.AuthenticationFailed`; GitHub #913).
    #[error("bonding failed: authentication failed")]
    BondAuthenticationFailed,
    /// Bonding failed: the link to the phone could not be set up
    /// (`org.bluez.Error.ConnectionAttemptFailed`; GitHub #913).
    #[error("bonding failed: the connection attempt failed")]
    BondConnectionFailed,
    /// Bonding failed: the adapter is not ready (`org.bluez.Error.NotReady`; GitHub #913).
    #[error("bonding failed: the Bluetooth adapter is not ready")]
    BondNotReady,
    /// Bonding failed: another pairing is in progress (`org.bluez.Error.InProgress`; GitHub #913).
    #[error("bonding failed: another pairing is already in progress")]
    BondInProgress,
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
    /// BlueZ knows no device with the paired identity address (no bond to remove).
    #[error("BlueZ knows no device with the paired address")]
    DeviceNotFound,
}

impl PairingError {
    /// What the owner can try after a failed bond (GitHub #913): one fixed sentence for each
    /// class of a failed `Pair`, `None` for every other error. Carries no device data.
    #[must_use]
    pub const fn advice(self) -> Option<&'static str> {
        match self {
            Self::BondAuthenticationFailed => Some(
                "On the phone, remove any old pairing with this PC in the Bluetooth settings, \
                 then run `sudo soos-admin proximity pair` again and compare the code on both \
                 screens.",
            ),
            Self::BondConnectionFailed => Some(
                "Keep the phone unlocked next to the PC with the proximity token on, then run \
                 `sudo soos-admin proximity pair` again.",
            ),
            Self::BondNotReady => Some(
                "Turn Bluetooth on on the PC (`bluetoothctl power on`), wait a few seconds, then \
                 run `sudo soos-admin proximity pair` again.",
            ),
            Self::BondInProgress => Some(
                "Wait for the other pairing to end, or cancel it on the phone, then run \
                 `sudo soos-admin proximity pair` again.",
            ),
            Self::BondFailed => Some(
                "Run `sudo soos-admin proximity pair` again with the phone unlocked next to the \
                 PC; if it fails again, turn Bluetooth off and on on both devices first.",
            ),
            _ => None,
        }
    }
}

/// The class of a failed `Pair` from its BlueZ error name (GitHub #913). Exact names only; any
/// other name is [`PairingError::BondFailed`]. The owner's own refusal of the code is decided by
/// the caller before this mapping.
#[must_use]
pub fn bond_error(name: &str) -> PairingError {
    match name {
        "org.bluez.Error.AuthenticationRejected"
        | "org.bluez.Error.AuthenticationCanceled"
        | "org.bluez.Error.Canceled" => PairingError::Rejected,
        "org.bluez.Error.AlreadyExists" => PairingError::AlreadyBonded,
        "org.bluez.Error.AuthenticationTimeout" => PairingError::Timeout,
        "org.bluez.Error.AuthenticationFailed" => PairingError::BondAuthenticationFailed,
        "org.bluez.Error.ConnectionAttemptFailed" => PairingError::BondConnectionFailed,
        "org.bluez.Error.NotReady" => PairingError::BondNotReady,
        "org.bluez.Error.InProgress" => PairingError::BondInProgress,
        _ => PairingError::BondFailed,
    }
}

/// A BlueZ device object (its path names the address, so it is redacted in `Debug`).
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceHandle(String);

impl DeviceHandle {
    /// A device object path of the first adapter (`/org/bluez/hci0/dev_…`); `None` for any
    /// other path. BlueZ names the object after the address the device was first seen with (a
    /// resolvable private address for a phone) and keeps that path after bonding, so a handle is
    /// only ever taken from BlueZ itself (a scan or [`PairingBluez::device_for_address`]), never
    /// built from an identity address.
    #[must_use]
    pub fn from_object_path(path: &str) -> Option<Self> {
        let prefix = format!("{ADAPTER_PATH}/dev_");
        let ok = path.strip_prefix(&prefix).is_some_and(|rest| {
            !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        });
        ok.then(|| Self(path.to_string()))
    }

    /// The BlueZ object path; for the adapter only, never for output.
    #[must_use]
    pub fn object_path(&self) -> &str {
        &self.0
    }
}

/// Whether an address BlueZ reports (`Address`, `AddressType`) is the paired identity address
/// `identity` (`XX:XX:XX:XX:XX:XX`, either case): equal text, and either a public address or a
/// static random one (two most significant bits set). A private address never matches.
#[must_use]
pub fn is_identity_match(reported: &str, kind: AddressKind, identity: &str) -> bool {
    if !reported.eq_ignore_ascii_case(identity) {
        return false;
    }
    match kind {
        AddressKind::Public => true,
        AddressKind::Random => reported
            .get(..2)
            .and_then(|hi| u8::from_str_radix(hi, 16).ok())
            .is_some_and(|first| first & 0xC0 == 0xC0),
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

    /// The device object BlueZ holds for the paired identity address `address`, found through
    /// one bounded `GetManagedObjects` by its `Address` and `AddressType` properties (the object
    /// path does not name the identity address; see [`DeviceHandle::from_object_path`]).
    /// `Ok(None)` when BlueZ knows no such device.
    ///
    /// # Errors
    /// `Malformed` when several objects match, or a bus failure.
    fn device_for_address(&self, address: &str) -> Result<Option<DeviceHandle>, PairingError>;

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
        let handle =
            DeviceHandle::from_object_path("/org/bluez/hci0/dev_5A_C1_38_00_11_22").unwrap();
        assert_eq!(
            handle.object_path(),
            "/org/bluez/hci0/dev_5A_C1_38_00_11_22"
        );
        assert_eq!(format!("{handle:?}"), "DeviceHandle(<redacted>)");
        for bad in [
            "",
            "/org/bluez/hci0/dev_",
            "/org/bluez/hci1/dev_5A_C1_38_00_11_22",
            "/org/bluez/hci0/dev_5A/../x",
            "/org/bluez/hci0",
        ] {
            assert!(DeviceHandle::from_object_path(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn identity_match_needs_equal_text_and_a_stable_kind() {
        assert!(is_identity_match(
            "C4:11:22:33:44:55",
            AddressKind::Random,
            "c4:11:22:33:44:55"
        ));
        assert!(is_identity_match(
            "00:1A:7D:DA:71:13",
            AddressKind::Public,
            "00:1A:7D:DA:71:13"
        ));
        assert!(!is_identity_match(
            "4A:11:22:33:44:55",
            AddressKind::Random,
            "4A:11:22:33:44:55"
        ));
        assert!(!is_identity_match(
            "C4:11:22:33:44:56",
            AddressKind::Random,
            "C4:11:22:33:44:55"
        ));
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
