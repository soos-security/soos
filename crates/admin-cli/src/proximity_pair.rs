//! `soos-admin proximity pair | unpair` (GitHub #682; ADR 2026-12-12 "Proximity Pairing,
//! Calibration and the Phone Contract"; `Docs/PROXIMITY_PAIRING.md`).
//!
//! [`pair`] bonds the owner's phone through BlueZ with numeric comparison, checks that it serves
//! the soos proximity service, reads the app's public key, calibrates the `Near` / `Away`
//! thresholds at the desk and writes one calibrated record. It never overwrites a pairing, and
//! **nothing is stored on any failure**: once `pair` has asked BlueZ to bond, any failure (a
//! refused code or a bond timeout included) removes the bond of that device again (best
//! effort) before the error is returned. The phone's public key is checked to be a point of
//! P-256 before it is stored.
//!
//! [`unpair`] removes the record first (the PC stops trusting the phone even with Bluetooth
//! off), then the bond; without a record it does nothing (idempotent). The bond is found
//! through BlueZ by the device's `Address` / `AddressType` properties, never by an object path
//! built from the identity address: BlueZ keeps the object named after the private address the
//! phone was first seen with. A record whose bond BlueZ does not know is reported
//! ([`PairingError::DeviceNotFound`]), not taken as success.
//!
//! The daemon reads the pairing only at start: both commands end with "restart soos-daemon"
//! and never signal the daemon (no new signal, IPC verb or privilege path).
//!
//! Generic over [`PairingBluez`] (mocked in the tests) and [`PairingUi`]. Errors and outcomes
//! never carry the Bluetooth address, the public key or the confirmation code; nothing here
//! logs.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use soos_bluez_pairing::{
    AddressKind, BondMethod, ConfirmationCode, DeviceHandle, PairingBluez, PairingError,
};
use soos_proximity::{
    calibrate, CalibrationError, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice,
    PairingRecord, RssiThresholds, DEVICE_ID_LEN, MAX_CALIBRATION_SAMPLES,
    PROXIMITY_KEY_CHARACTERISTIC_UUID, PROXIMITY_SERVICE_UUID,
};

use crate::proximity::{read_record, remove_record, write_record, ReadFailure, WriteError};

/// How long the scan for the phone advertising the soos service may last.
pub const SCAN_TIMEOUT: Duration = Duration::from_secs(30);
/// Bound of the bond (the owner compares the code on both screens meanwhile).
pub const BOND_TIMEOUT: Duration = Duration::from_secs(60);
/// Bound of the connection, the service discovery and the public-key read.
pub const KEY_READ_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the RSSI is sampled at the desk.
pub const CALIBRATION_DURATION: Duration = Duration::from_secs(10);
/// How long the terminal waits for the owner's answer to the code: under BlueZ's own 60 s limit
/// for an agent request, so a late answer never races BlueZ's timeout.
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(45);

/// A step of [`pair`], shown to the owner (no value attached).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairStep {
    /// Scanning for the phone.
    Scanning,
    /// Bonding (the code comparison).
    Bonding,
    /// Reading the app public key over GATT.
    ReadingKey,
    /// Sampling the signal at the desk.
    Calibrating,
    /// Writing the record.
    Saving,
}

impl PairStep {
    /// What the owner reads for this step.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Scanning => {
                "Looking for a phone running the soos app with proximity on (up to 30 s)..."
            }
            Self::Bonding => "Bonding with the phone...",
            Self::ReadingKey => "Reading the phone's soos key...",
            Self::Calibrating => {
                "Calibrating: leave the phone where it usually lies at your desk (10 s)..."
            }
            Self::Saving => "Saving the pairing...",
        }
    }
}

/// The owner's side of [`pair`].
pub trait PairingUi {
    /// Shows a step.
    fn step(&mut self, step: PairStep);
    /// Shows the code and returns whether the owner confirms that the phone shows the same one.
    /// Must bound its own wait.
    fn confirm_code(&mut self, code: ConfirmationCode) -> bool;
}

/// A refused `pair` or `unpair`. Carries no address, key or code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PairError {
    /// A phone is already paired (one phone at most): run `unpair` first.
    #[error("a phone is already paired: run `soos-admin proximity unpair` first")]
    AlreadyPaired,
    /// The store is not trusted, or cannot be read.
    #[error(
        "the proximity store is refused (wrong owner, mode, type or a symlink) or unreadable; \
         run as root and check /var/lib/soos/proximity"
    )]
    StoreRefused,
    /// A BlueZ step failed.
    #[error("Bluetooth: {0}")]
    Bluez(PairingError),
    /// The bond completed without a code comparison (Just Works).
    #[error("the phone bonded without a confirmation code; numeric comparison is required")]
    NoNumericComparison,
    /// The phone did not give a stable identity address (no IRK distributed).
    #[error("the phone did not give a stable identity address; it cannot be followed")]
    NotIdentityAddress,
    /// The public-key characteristic does not hold an uncompressed P-256 key on the curve.
    #[error("the phone's soos key is invalid")]
    InvalidKey,
    /// The calibration was refused.
    #[error("calibration failed: {0}")]
    Calibration(CalibrationError),
    /// No random device id could be drawn.
    #[error("the system random number generator failed")]
    Random,
    /// Writing the record failed.
    #[error("the pairing could not be saved: {0}")]
    Store(WriteError),
}

impl PairError {
    /// What the owner can try, for a failed bond (GitHub #913): the fixed advice of its class
    /// ([`PairingError::advice`]); `None` for every other refusal.
    #[must_use]
    pub const fn advice(self) -> Option<&'static str> {
        match self {
            Self::Bluez(error) => error.advice(),
            _ => None,
        }
    }
}

/// A successful pairing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairOutcome {
    /// Random device id (32 hex digits); never the Bluetooth address.
    pub device_id: String,
    /// The calibrated thresholds.
    pub thresholds: RssiThresholds,
}

impl PairOutcome {
    /// What the CLI prints.
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "Paired.\nDevice id:   {}\nThresholds:  near at or above {} dBm, away at or below {} \
             dBm\nThe daemon reads the pairing only at start: restart soos-daemon to apply \
             (systemctl restart soos-daemon).\n",
            self.device_id,
            self.thresholds.near_dbm(),
            self.thresholds.away_dbm()
        )
    }
}

/// What `unpair` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnpairOutcome {
    /// No record: nothing to do.
    NotPaired,
    /// The record was removed; `bond` is the result of the bond removal.
    Removed {
        /// The bond removal.
        bond: Result<(), PairingError>,
    },
    /// A record with invalid content was removed (no address known, no bond removed).
    RemovedInvalidRecord,
}

impl UnpairOutcome {
    /// What the CLI prints.
    #[must_use]
    pub fn summary(&self) -> String {
        const RESTART: &str = "restart soos-daemon to apply (systemctl restart soos-daemon).";
        match self {
            Self::NotPaired => "Not paired: nothing to remove.\n".to_string(),
            Self::Removed { bond: Ok(()) } => {
                format!("Unpaired: the pairing and the Bluetooth bond are removed; {RESTART}\n")
            }
            Self::Removed { bond: Err(error) } => format!(
                "The pairing is removed, but the Bluetooth bond could not be removed ({error}); \
                 remove it with bluetoothctl. {RESTART}\n"
            ),
            Self::RemovedInvalidRecord => format!(
                "An invalid pairing record was removed; remove any old bond of the phone with \
                 bluetoothctl. {RESTART}\n"
            ),
        }
    }

    /// Exit code: 1 when the bond could not be removed.
    #[must_use]
    pub const fn exit_code(&self) -> i32 {
        match self {
            Self::Removed { bond: Err(_) } => 1,
            _ => 0,
        }
    }
}

/// A random device id from the system generator.
fn random_device_id() -> Result<DeviceId, PairError> {
    let mut bytes = [0_u8; DEVICE_ID_LEN];
    getrandom::fill(&mut bytes).map_err(|_| PairError::Random)?;
    Ok(DeviceId::from_bytes(bytes))
}

/// The identity address of a bonded device: a public address, or a static random one (the two
/// most significant bits set). A resolvable or non-resolvable private address is refused.
fn identity(text: &str, kind: AddressKind) -> Result<IdentityAddress, PairError> {
    let address = IdentityAddress::parse(text).map_err(|_| PairError::NotIdentityAddress)?;
    let first = address.as_bytes().first().copied().unwrap_or(0);
    match kind {
        AddressKind::Public => Ok(address),
        AddressKind::Random if first & 0xC0 == 0xC0 => Ok(address),
        AddressKind::Random => Err(PairError::NotIdentityAddress),
    }
}

/// Pairs the owner's phone into the store in `dir`: see the module documentation.
///
/// # Errors
/// [`PairError`]; nothing is stored, and a bond created here is removed.
pub fn pair<B: PairingBluez + ?Sized>(
    bluez: &B,
    dir: &Path,
    ui: &mut dyn PairingUi,
) -> Result<PairOutcome, PairError> {
    match read_record(dir) {
        Ok(None) => {}
        Ok(Some(_)) | Err(ReadFailure::Content) => return Err(PairError::AlreadyPaired),
        Err(ReadFailure::Denied | ReadFailure::Untrusted) => return Err(PairError::StoreRefused),
    }
    ui.step(PairStep::Scanning);
    bluez.ensure_adapter().map_err(PairError::Bluez)?;
    let device = bluez
        .find_phone(PROXIMITY_SERVICE_UUID, SCAN_TIMEOUT)
        .map_err(PairError::Bluez)?;
    ui.step(PairStep::Bonding);
    let mut confirm = |code: ConfirmationCode| ui.confirm_code(code);
    let result = match bluez.bond(&device, &mut confirm, BOND_TIMEOUT) {
        // A bond that existed before this run is not ours to remove.
        Err(PairingError::AlreadyBonded) => {
            return Err(PairError::Bluez(PairingError::AlreadyBonded));
        }
        Err(error) => Err(PairError::Bluez(error)),
        Ok(method) => after_bond(bluez, &device, method, dir, ui),
    };
    if result.is_err() {
        // Nothing is stored on failure, the bond included: a refused code or a timed-out bond
        // can still leave a half-made bond in BlueZ (best effort; the error is the one that
        // stopped the pairing).
        let _ = bluez.remove_bond(&device);
    }
    result
}

/// Whether `sec1` (65 bytes, `0x04 || X || Y`) is a point of P-256, not only well formed.
fn is_p256_point(sec1: &[u8]) -> bool {
    p256::PublicKey::from_sec1_bytes(sec1).is_ok()
}

/// Everything after the bond exists.
fn after_bond<B: PairingBluez + ?Sized>(
    bluez: &B,
    device: &DeviceHandle,
    method: BondMethod,
    dir: &Path,
    ui: &mut dyn PairingUi,
) -> Result<PairOutcome, PairError> {
    if method != BondMethod::NumericComparison {
        return Err(PairError::NoNumericComparison);
    }
    let address = bluez.identity_address(device).map_err(PairError::Bluez)?;
    let address = identity(&address.text, address.kind)?;
    ui.step(PairStep::ReadingKey);
    let key = bluez
        .read_characteristic(
            device,
            PROXIMITY_SERVICE_UUID,
            PROXIMITY_KEY_CHARACTERISTIC_UUID,
            KEY_READ_TIMEOUT,
        )
        .map_err(PairError::Bluez)?;
    if !is_p256_point(&key) {
        return Err(PairError::InvalidKey);
    }
    let key = DevicePublicKey::from_sec1_uncompressed(&key).map_err(|_| PairError::InvalidKey)?;
    ui.step(PairStep::Calibrating);
    let samples = bluez
        .sample_rssi(device, CALIBRATION_DURATION, MAX_CALIBRATION_SAMPLES)
        .map_err(PairError::Bluez)?;
    let thresholds = calibrate(&samples).map_err(PairError::Calibration)?;
    let id = random_device_id()?;
    ui.step(PairStep::Saving);
    let record = PairingRecord::new(PairedDevice::new(id, address, key), Some(thresholds));
    write_record(dir, &record).map_err(PairError::Store)?;
    Ok(PairOutcome {
        device_id: id.to_hex(),
        thresholds,
    })
}

/// Unpairs: removes the record, then the bond it names (looked up by address through BlueZ).
/// See the module documentation.
///
/// # Errors
/// [`PairError::StoreRefused`] for an untrusted or unreadable store, [`PairError::Store`] when
/// the record cannot be removed.
pub fn unpair<B: PairingBluez + ?Sized>(bluez: &B, dir: &Path) -> Result<UnpairOutcome, PairError> {
    match read_record(dir) {
        Ok(None) => Ok(UnpairOutcome::NotPaired),
        Ok(Some(record)) => {
            remove_record(dir).map_err(PairError::Store)?;
            let address = record.device().identity_address().to_bluez_string();
            // The record says a bond exists: a device BlueZ does not know is reported.
            let bond = bluez
                .device_for_address(&address)
                .and_then(|found| found.ok_or(PairingError::DeviceNotFound))
                .and_then(|handle| bluez.remove_bond(&handle));
            Ok(UnpairOutcome::Removed { bond })
        }
        Err(ReadFailure::Content) => {
            remove_record(dir).map_err(PairError::Store)?;
            Ok(UnpairOutcome::RemovedInvalidRecord)
        }
        Err(ReadFailure::Denied | ReadFailure::Untrusted) => Err(PairError::StoreRefused),
    }
}

impl fmt::Display for PairStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}
