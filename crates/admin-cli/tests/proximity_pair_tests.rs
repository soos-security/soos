//! Contract tests of `soos-admin proximity pair | unpair` (GitHub #682; ADR 2026-12-12
//! "Proximity Pairing, Calibration and the Phone Contract"; matrix PXY34–PXY37).
//!
//! Nothing here talks to the system bus: BlueZ is the scripted [`MockBluez`] (`AI/MOCK_STRATEGY.md`
//! "Proximity Token Doubles") and the owner is the scripted [`ScriptedUi`]. The store is a
//! temporary directory owned by the test user (the store's owner rule is "the effective user").

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::panic_in_result_fn,
    reason = "Contractual test suite uses direct assertions"
)]

use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use soos_admin_cli::proximity::{write_record, PAIRING_FILE};
use soos_admin_cli::proximity_pair::{
    pair, unpair, PairError, PairStep, PairingUi, UnpairOutcome, BOND_TIMEOUT,
    CALIBRATION_DURATION, KEY_READ_TIMEOUT, SCAN_TIMEOUT,
};
use soos_bluez_pairing::{
    AddressKind, BondMethod, ConfirmationCode, DeviceAddress, DeviceHandle, PairingBluez,
    PairingError,
};
use soos_proximity::{
    calibrate, decode_pairing_record, encode_pairing_record, CalibrationError, DeviceId,
    DevicePublicKey, IdentityAddress, PairedDevice, PairingRecord, DEVICE_ID_LEN,
    MAX_CALIBRATION_SAMPLES, PROXIMITY_KEY_CHARACTERISTIC_UUID, PROXIMITY_SERVICE_UUID,
    PUBLIC_KEY_LEN,
};

// ---------------------------------------------------------------------------------------------
// Doubles
// ---------------------------------------------------------------------------------------------

/// The static identity address the mock reports after bonding.
const ADDRESS: &str = "C4:11:22:33:44:55";
const CODE: u32 = 4_242;
const DESK: [i16; 12] = [-61, -60, -62, -59, -61, -60, -63, -60, -61, -62, -60, -61];

/// The stored record's identity address, and the object BlueZ holds for it: named after the
/// private address the phone was first seen with, not after the identity address (review
/// MAJOR of #682).
const STORED_ADDRESS: &str = "D0:00:00:00:00:02";
const STORED_OBJECT: &str = "/org/bluez/hci0/dev_6E_AA_BB_CC_DD_EE";

/// The phone's public key: the P-256 generator point, uncompressed (a point on the curve).
fn key() -> Vec<u8> {
    let mut key = Vec::with_capacity(PUBLIC_KEY_LEN);
    key.push(0x04);
    for half in [
        "6B17D1F2E12C4247F8BCE6E563A440F277037D812DEB33A0F4A13945D898C296",
        "4FE342E2FE1A7F9B8EE7EB4A7C0F9E162BCE33576B315ECECBB6406837BF51F5",
    ] {
        for pair in half.as_bytes().chunks(2) {
            let digits = std::str::from_utf8(pair).unwrap();
            key.push(u8::from_str_radix(digits, 16).unwrap());
        }
    }
    assert_eq!(key.len(), PUBLIC_KEY_LEN);
    key
}

/// Well formed (`0x04`, 65 bytes) but not a point of P-256.
fn off_curve_key() -> Vec<u8> {
    let mut key = vec![0x5A_u8; PUBLIC_KEY_LEN];
    key[0] = 0x04;
    key
}

/// How the scripted bond behaves.
#[derive(Clone, Copy)]
enum Bond {
    /// BlueZ asks to confirm [`CODE`], then completes if the confirmer accepted.
    Compare,
    /// The bond completes without any confirmation (Just Works).
    JustWorks,
    /// The bond fails with this error before any confirmation.
    Fail(PairingError),
}

#[derive(Clone)]
struct Script {
    adapter: Result<(), PairingError>,
    find: Result<(), PairingError>,
    bond: Bond,
    address: Result<DeviceAddress, PairingError>,
    key: Result<Vec<u8>, PairingError>,
    rssi: Result<Vec<i16>, PairingError>,
    /// What `device_for_address` answers: the (identity address, object path) BlueZ knows.
    lookup: Result<Vec<(&'static str, &'static str)>, PairingError>,
    remove: Result<(), PairingError>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            adapter: Ok(()),
            find: Ok(()),
            bond: Bond::Compare,
            address: Ok(DeviceAddress {
                text: ADDRESS.to_string(),
                kind: AddressKind::Random,
            }),
            key: Ok(key()),
            rssi: Ok(DESK.to_vec()),
            lookup: Ok(vec![(STORED_ADDRESS, STORED_OBJECT)]),
            remove: Ok(()),
        }
    }
}

/// Scripted BlueZ: records every call, the timeouts it was given and the removed bonds.
struct MockBluez {
    script: Script,
    calls: RefCell<Vec<&'static str>>,
    removed: RefCell<Vec<String>>,
    bonded: Cell<bool>,
    timeouts: RefCell<Vec<Duration>>,
    uuids: RefCell<Vec<String>>,
}

impl MockBluez {
    fn new(script: Script) -> Self {
        Self {
            script,
            calls: RefCell::new(Vec::new()),
            removed: RefCell::new(Vec::new()),
            bonded: Cell::new(false),
            timeouts: RefCell::new(Vec::new()),
            uuids: RefCell::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<&'static str> {
        self.calls.borrow().clone()
    }

    fn handle() -> DeviceHandle {
        DeviceHandle::from_object_path("/org/bluez/hci0/dev_7A_00_00_00_00_01").unwrap()
    }
}

impl PairingBluez for MockBluez {
    fn ensure_adapter(&self) -> Result<(), PairingError> {
        self.calls.borrow_mut().push("ensure_adapter");
        self.script.adapter
    }

    fn find_phone(&self, uuid: &str, scan_for: Duration) -> Result<DeviceHandle, PairingError> {
        self.calls.borrow_mut().push("find_phone");
        self.uuids.borrow_mut().push(uuid.to_string());
        self.timeouts.borrow_mut().push(scan_for);
        self.script.find.map(|()| Self::handle())
    }

    fn bond(
        &self,
        device: &DeviceHandle,
        confirm: &mut dyn FnMut(ConfirmationCode) -> bool,
        timeout: Duration,
    ) -> Result<BondMethod, PairingError> {
        self.calls.borrow_mut().push("bond");
        self.timeouts.borrow_mut().push(timeout);
        assert_eq!(device, &Self::handle());
        match self.script.bond {
            Bond::Compare => {
                if confirm(ConfirmationCode::new(CODE)) {
                    self.bonded.set(true);
                    Ok(BondMethod::NumericComparison)
                } else {
                    Err(PairingError::Rejected)
                }
            }
            Bond::JustWorks => {
                self.bonded.set(true);
                Ok(BondMethod::WithoutConfirmation)
            }
            Bond::Fail(error) => Err(error),
        }
    }

    fn identity_address(&self, _device: &DeviceHandle) -> Result<DeviceAddress, PairingError> {
        self.calls.borrow_mut().push("identity_address");
        self.script.address.clone()
    }

    fn read_characteristic(
        &self,
        _device: &DeviceHandle,
        service: &str,
        characteristic: &str,
        timeout: Duration,
    ) -> Result<Vec<u8>, PairingError> {
        self.calls.borrow_mut().push("read_characteristic");
        self.uuids.borrow_mut().push(service.to_string());
        self.uuids.borrow_mut().push(characteristic.to_string());
        self.timeouts.borrow_mut().push(timeout);
        self.script.key.clone()
    }

    fn sample_rssi(
        &self,
        _device: &DeviceHandle,
        duration: Duration,
        max_samples: usize,
    ) -> Result<Vec<i16>, PairingError> {
        self.calls.borrow_mut().push("sample_rssi");
        self.timeouts.borrow_mut().push(duration);
        assert!(max_samples <= MAX_CALIBRATION_SAMPLES);
        self.script.rssi.clone()
    }

    fn device_for_address(&self, address: &str) -> Result<Option<DeviceHandle>, PairingError> {
        self.calls.borrow_mut().push("device_for_address");
        let known = self.script.lookup.clone()?;
        Ok(known
            .iter()
            .find(|(text, _)| text.eq_ignore_ascii_case(address))
            .map(|(_, path)| DeviceHandle::from_object_path(path).unwrap()))
    }

    fn remove_bond(&self, device: &DeviceHandle) -> Result<(), PairingError> {
        self.calls.borrow_mut().push("remove_bond");
        self.removed
            .borrow_mut()
            .push(device.object_path().to_string());
        self.script.remove
    }
}

/// Scripted owner: answers the code prompt and records what it was shown.
struct ScriptedUi {
    accept: bool,
    codes: Vec<String>,
    steps: Vec<PairStep>,
}

impl ScriptedUi {
    fn new(accept: bool) -> Self {
        Self {
            accept,
            codes: Vec::new(),
            steps: Vec::new(),
        }
    }
}

impl PairingUi for ScriptedUi {
    fn step(&mut self, step: PairStep) {
        self.steps.push(step);
    }

    fn confirm_code(&mut self, code: ConfirmationCode) -> bool {
        self.codes.push(code.digits());
        self.accept
    }
}

fn store_dir(temp: &tempfile::TempDir) -> PathBuf {
    temp.path().join("proximity")
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

/// Nothing was stored: no record and no temporary file.
fn assert_nothing_stored(dir: &Path, case: &str) {
    assert!(!dir.join(PAIRING_FILE).exists(), "{case}: no record");
    if dir.exists() {
        let leftovers: Vec<_> = fs::read_dir(dir).unwrap().flatten().collect();
        assert!(leftovers.is_empty(), "{case}: nothing left in the store");
    }
}

fn existing_record() -> PairingRecord {
    PairingRecord::new(
        PairedDevice::new(
            DeviceId::from_bytes([0x77; DEVICE_ID_LEN]),
            IdentityAddress::parse(STORED_ADDRESS).unwrap(),
            DevicePublicKey::from_sec1_uncompressed(&key()).unwrap(),
        ),
        None,
    )
}

// ---------------------------------------------------------------------------------------------
// PXY34: pair success
// ---------------------------------------------------------------------------------------------

/// PXY34: the documented step bounds.
#[test]
fn test_pxy34_step_timeouts() {
    assert_eq!(SCAN_TIMEOUT, Duration::from_secs(30));
    assert_eq!(BOND_TIMEOUT, Duration::from_secs(60));
    assert_eq!(KEY_READ_TIMEOUT, Duration::from_secs(15));
    assert_eq!(CALIBRATION_DURATION, Duration::from_secs(10));
}

/// PXY34: a phone that serves the soos service and confirms the code is stored as a calibrated
/// v2 record, `0600` in a `0700` directory; the owner saw the code once; the bond is kept.
#[test]
fn test_pxy34_pair_success_stores_a_calibrated_record() {
    let temp = tempfile::tempdir().unwrap();
    let dir = store_dir(&temp);
    let bluez = MockBluez::new(Script::default());
    let mut ui = ScriptedUi::new(true);
    let outcome = pair(&bluez, &dir, &mut ui).unwrap();
    assert_eq!(
        bluez.calls(),
        [
            "ensure_adapter",
            "find_phone",
            "bond",
            "identity_address",
            "read_characteristic",
            "sample_rssi"
        ]
    );
    assert_eq!(
        *bluez.uuids.borrow(),
        [
            PROXIMITY_SERVICE_UUID,
            PROXIMITY_SERVICE_UUID,
            PROXIMITY_KEY_CHARACTERISTIC_UUID
        ]
    );
    assert_eq!(
        *bluez.timeouts.borrow(),
        [
            SCAN_TIMEOUT,
            BOND_TIMEOUT,
            KEY_READ_TIMEOUT,
            CALIBRATION_DURATION
        ]
    );
    assert_eq!(ui.codes, ["004242"]);
    assert_eq!(
        ui.steps,
        [
            PairStep::Scanning,
            PairStep::Bonding,
            PairStep::ReadingKey,
            PairStep::Calibrating,
            PairStep::Saving
        ]
    );
    assert!(bluez.removed.borrow().is_empty(), "the bond is kept");
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join(PAIRING_FILE)), 0o600);
    let record = decode_pairing_record(&fs::read(dir.join(PAIRING_FILE)).unwrap()).unwrap();
    assert_eq!(
        record.device().identity_address(),
        &IdentityAddress::parse(ADDRESS).unwrap()
    );
    assert_eq!(record.device().public_key().as_bytes().as_slice(), key());
    assert_eq!(record.thresholds(), Some(calibrate(&DESK).unwrap()));
    assert_eq!(outcome.device_id, record.device().id().to_hex());
    assert_eq!(outcome.thresholds, calibrate(&DESK).unwrap());
    let shown = format!("{outcome:?} {}", outcome.summary());
    assert!(shown.contains(&outcome.device_id));
    assert!(shown.contains("restart soos-daemon"), "{shown}");
    for secret in ["C4:11", "c4:11", "6b17d1", "6B17D1", "4242"] {
        assert!(!shown.contains(secret), "outcome shows `{secret}`: {shown}");
    }
}

/// PXY34: a public identity address is accepted; two pairings draw different device ids.
#[test]
fn test_pxy34_public_address_and_random_ids() {
    let mut ids = Vec::new();
    for _ in 0..2 {
        let temp = tempfile::tempdir().unwrap();
        let dir = store_dir(&temp);
        let bluez = MockBluez::new(Script {
            address: Ok(DeviceAddress {
                text: "00:1A:7D:DA:71:13".into(),
                kind: AddressKind::Public,
            }),
            ..Script::default()
        });
        ids.push(
            pair(&bluez, &dir, &mut ScriptedUi::new(true))
                .unwrap()
                .device_id,
        );
    }
    assert_ne!(ids[0], ids[1]);
}

// ---------------------------------------------------------------------------------------------
// PXY35: every failure stores nothing; a bond created by `pair` is removed
// ---------------------------------------------------------------------------------------------

/// PXY35: failures before any bond is requested: nothing stored, nothing removed.
#[test]
fn test_pxy35_failures_before_the_bond_store_nothing() {
    let cases: Vec<(&str, Script, bool, PairError)> = vec![
        (
            "adapter off",
            Script {
                adapter: Err(PairingError::AdapterOff),
                ..Script::default()
            },
            true,
            PairError::Bluez(PairingError::AdapterOff),
        ),
        (
            "no adapter",
            Script {
                adapter: Err(PairingError::AdapterMissing),
                ..Script::default()
            },
            true,
            PairError::Bluez(PairingError::AdapterMissing),
        ),
        (
            "no phone",
            Script {
                find: Err(PairingError::NoPhoneFound),
                ..Script::default()
            },
            true,
            PairError::Bluez(PairingError::NoPhoneFound),
        ),
        (
            "several phones",
            Script {
                find: Err(PairingError::SeveralPhones),
                ..Script::default()
            },
            true,
            PairError::Bluez(PairingError::SeveralPhones),
        ),
        (
            "already bonded",
            Script {
                find: Err(PairingError::AlreadyBonded),
                ..Script::default()
            },
            true,
            PairError::Bluez(PairingError::AlreadyBonded),
        ),
    ];
    for (case, script, accept, expected) in cases {
        let temp = tempfile::tempdir().unwrap();
        let dir = store_dir(&temp);
        let bluez = MockBluez::new(script);
        let error = pair(&bluez, &dir, &mut ScriptedUi::new(accept)).unwrap_err();
        assert_eq!(error, expected, "{case}");
        assert_nothing_stored(&dir, case);
        assert!(
            bluez.removed.borrow().is_empty(),
            "{case}: no bond to remove"
        );
        assert!(!bluez.calls().contains(&"read_characteristic"), "{case}");
    }
}

/// PXY35 (review MINOR 1 of #682): a bond that fails or times out can leave a half-made bond in
/// BlueZ: it is removed (best effort) and nothing is stored.
#[test]
fn test_pxy35_failed_bond_is_removed_and_stores_nothing() {
    let cases: Vec<(&str, Script, bool, PairError)> = vec![
        (
            "code refused on the PC",
            Script::default(),
            false,
            PairError::Bluez(PairingError::Rejected),
        ),
        (
            "code refused on the phone",
            Script {
                bond: Bond::Fail(PairingError::Rejected),
                ..Script::default()
            },
            true,
            PairError::Bluez(PairingError::Rejected),
        ),
        (
            "bond timeout",
            Script {
                bond: Bond::Fail(PairingError::Timeout),
                ..Script::default()
            },
            true,
            PairError::Bluez(PairingError::Timeout),
        ),
        (
            "bond call fails",
            Script {
                bond: Bond::Fail(PairingError::BondFailed),
                ..Script::default()
            },
            true,
            PairError::Bluez(PairingError::BondFailed),
        ),
    ];
    for (case, script, accept, expected) in cases {
        let temp = tempfile::tempdir().unwrap();
        let dir = store_dir(&temp);
        let bluez = MockBluez::new(script);
        let error = pair(&bluez, &dir, &mut ScriptedUi::new(accept)).unwrap_err();
        assert_eq!(error, expected, "{case}");
        assert_nothing_stored(&dir, case);
        assert_eq!(
            *bluez.removed.borrow(),
            [MockBluez::handle().object_path().to_string()],
            "{case}: the half-made bond is removed"
        );
        assert!(!bluez.calls().contains(&"read_characteristic"), "{case}");
    }
}

/// PXY35: a bond BlueZ reports as already existing was not made by `pair`: it is kept.
#[test]
fn test_pxy35_existing_bond_reported_by_bond_is_kept() {
    let temp = tempfile::tempdir().unwrap();
    let dir = store_dir(&temp);
    let bluez = MockBluez::new(Script {
        bond: Bond::Fail(PairingError::AlreadyBonded),
        ..Script::default()
    });
    assert_eq!(
        pair(&bluez, &dir, &mut ScriptedUi::new(true)).unwrap_err(),
        PairError::Bluez(PairingError::AlreadyBonded)
    );
    assert_nothing_stored(&dir, "already bonded at bond time");
    assert!(bluez.removed.borrow().is_empty());
}

/// PXY35: failures after the bond exists: nothing stored and the bond removed (Just Works, a
/// private address, no soos service, an invalid key, a failed or impossible calibration).
#[test]
fn test_pxy35_failures_after_the_bond_remove_it_and_store_nothing() {
    let mut short_key = key();
    short_key.pop();
    let mut compressed = key();
    compressed[0] = 0x02;
    let cases: Vec<(&str, Script, PairError)> = vec![
        (
            "just works",
            Script {
                bond: Bond::JustWorks,
                ..Script::default()
            },
            PairError::NoNumericComparison,
        ),
        (
            "resolvable private address",
            Script {
                address: Ok(DeviceAddress {
                    text: "4A:11:22:33:44:55".into(),
                    kind: AddressKind::Random,
                }),
                ..Script::default()
            },
            PairError::NotIdentityAddress,
        ),
        (
            "non-resolvable private address",
            Script {
                address: Ok(DeviceAddress {
                    text: "0A:11:22:33:44:55".into(),
                    kind: AddressKind::Random,
                }),
                ..Script::default()
            },
            PairError::NotIdentityAddress,
        ),
        (
            "malformed address",
            Script {
                address: Ok(DeviceAddress {
                    text: "C4:11:22:33:44".into(),
                    kind: AddressKind::Random,
                }),
                ..Script::default()
            },
            PairError::NotIdentityAddress,
        ),
        (
            "address read fails",
            Script {
                address: Err(PairingError::Timeout),
                ..Script::default()
            },
            PairError::Bluez(PairingError::Timeout),
        ),
        (
            "no soos service",
            Script {
                key: Err(PairingError::ServiceMissing),
                ..Script::default()
            },
            PairError::Bluez(PairingError::ServiceMissing),
        ),
        (
            "no key characteristic",
            Script {
                key: Err(PairingError::CharacteristicMissing),
                ..Script::default()
            },
            PairError::Bluez(PairingError::CharacteristicMissing),
        ),
        (
            "short key",
            Script {
                key: Ok(short_key),
                ..Script::default()
            },
            PairError::InvalidKey,
        ),
        (
            "compressed key",
            Script {
                key: Ok(compressed),
                ..Script::default()
            },
            PairError::InvalidKey,
        ),
        (
            "off-curve key",
            Script {
                key: Ok(off_curve_key()),
                ..Script::default()
            },
            PairError::InvalidKey,
        ),
        (
            "sampling fails",
            Script {
                rssi: Err(PairingError::AdapterOff),
                ..Script::default()
            },
            PairError::Bluez(PairingError::AdapterOff),
        ),
        (
            "phone not heard",
            Script {
                rssi: Ok(vec![-60, -61]),
                ..Script::default()
            },
            PairError::Calibration(CalibrationError::TooFewSamples),
        ),
        (
            "phone too far",
            Script {
                rssi: Ok(vec![-95; 10]),
                ..Script::default()
            },
            PairError::Calibration(CalibrationError::SignalTooWeak),
        ),
    ];
    for (case, script, expected) in cases {
        let temp = tempfile::tempdir().unwrap();
        let dir = store_dir(&temp);
        let bluez = MockBluez::new(script);
        let error = pair(&bluez, &dir, &mut ScriptedUi::new(true)).unwrap_err();
        assert_eq!(error, expected, "{case}");
        assert_nothing_stored(&dir, case);
        assert_eq!(
            *bluez.removed.borrow(),
            [MockBluez::handle().object_path().to_string()],
            "{case}: the bond pair created is removed"
        );
        let shown = format!("{error} {error:?}");
        for secret in [
            "C4:11", "4A:11", "0A:11", "6b17d1", "6B17D1", "5a5a", "4242",
        ] {
            assert!(!shown.contains(secret), "{case}: {shown}");
        }
    }
}

/// PXY35: a store write failure after a successful exchange removes the bond and leaves no
/// record or temporary file.
#[test]
fn test_pxy35_write_failure_removes_the_bond() {
    let temp = tempfile::tempdir().unwrap();
    // The parent of the store directory does not exist: the directory cannot be created.
    let dir = temp.path().join("missing").join("proximity");
    let bluez = MockBluez::new(Script::default());
    let error = pair(&bluez, &dir, &mut ScriptedUi::new(true)).unwrap_err();
    assert!(matches!(error, PairError::Store(_)), "{error:?}");
    assert!(!dir.exists());
    assert_eq!(bluez.removed.borrow().len(), 1);
}

// ---------------------------------------------------------------------------------------------
// PXY36: unpair
// ---------------------------------------------------------------------------------------------

/// PXY36: unpair removes the record and the bond of the stored address, found through BlueZ by
/// its address although the object path names another (private) address; a second unpair is
/// "not paired" and touches nothing (idempotent).
#[test]
fn test_pxy36_unpair_removes_record_and_bond_and_is_idempotent() {
    let temp = tempfile::tempdir().unwrap();
    let dir = store_dir(&temp);
    write_record(&dir, &existing_record()).unwrap();
    let bluez = MockBluez::new(Script::default());
    assert_eq!(
        unpair(&bluez, &dir).unwrap(),
        UnpairOutcome::Removed { bond: Ok(()) }
    );
    assert_nothing_stored(&dir, "unpair");
    assert_eq!(*bluez.removed.borrow(), [STORED_OBJECT.to_string()]);
    assert_eq!(bluez.calls(), ["device_for_address", "remove_bond"]);
    let again = MockBluez::new(Script::default());
    assert_eq!(unpair(&again, &dir).unwrap(), UnpairOutcome::NotPaired);
    assert!(again.calls().is_empty(), "nothing to remove");
}

/// PXY36: with Bluetooth off the record is still removed (the PC stops trusting the phone) and
/// the bond failure is reported.
#[test]
fn test_pxy36_unpair_with_bluetooth_off_still_removes_the_record() {
    let temp = tempfile::tempdir().unwrap();
    let dir = store_dir(&temp);
    write_record(&dir, &existing_record()).unwrap();
    let bluez = MockBluez::new(Script {
        remove: Err(PairingError::AdapterOff),
        ..Script::default()
    });
    assert_eq!(
        unpair(&bluez, &dir).unwrap(),
        UnpairOutcome::Removed {
            bond: Err(PairingError::AdapterOff)
        }
    );
    assert_nothing_stored(&dir, "unpair, Bluetooth off");
}

/// PXY36 (review MAJOR of #682): when the record names a bond BlueZ does not know, or the
/// lookup fails, the record is still removed and the missing bond is reported, never taken as
/// success (exit code 1); no bond is removed.
#[test]
fn test_pxy36_unpair_reports_a_bond_bluez_does_not_know() {
    let cases: Vec<(&str, Script, PairingError)> = vec![
        (
            "unknown device",
            Script {
                lookup: Ok(vec![(
                    "C4:11:22:33:44:55",
                    "/org/bluez/hci0/dev_5A_11_22_33_44_55",
                )]),
                ..Script::default()
            },
            PairingError::DeviceNotFound,
        ),
        (
            "lookup fails",
            Script {
                lookup: Err(PairingError::Timeout),
                ..Script::default()
            },
            PairingError::Timeout,
        ),
    ];
    for (case, script, expected) in cases {
        let temp = tempfile::tempdir().unwrap();
        let dir = store_dir(&temp);
        write_record(&dir, &existing_record()).unwrap();
        let bluez = MockBluez::new(script);
        let outcome = unpair(&bluez, &dir).unwrap();
        assert_eq!(
            outcome,
            UnpairOutcome::Removed {
                bond: Err(expected)
            },
            "{case}"
        );
        assert_eq!(outcome.exit_code(), 1, "{case}");
        assert_nothing_stored(&dir, case);
        assert!(bluez.removed.borrow().is_empty(), "{case}");
        assert!(!outcome.summary().contains("D0:00"), "{case}");
    }
}

/// PXY36: a record with invalid content in a trusted directory is removed (no bond is known).
#[test]
fn test_pxy36_unpair_removes_an_invalid_record() {
    let temp = tempfile::tempdir().unwrap();
    let dir = store_dir(&temp);
    write_record(&dir, &existing_record()).unwrap();
    fs::write(dir.join(PAIRING_FILE), b"garbage\n").unwrap();
    let bluez = MockBluez::new(Script::default());
    assert_eq!(
        unpair(&bluez, &dir).unwrap(),
        UnpairOutcome::RemovedInvalidRecord
    );
    assert_nothing_stored(&dir, "invalid record");
    assert!(bluez.calls().is_empty());
}

// ---------------------------------------------------------------------------------------------
// PXY37: store permissions and refusals
// ---------------------------------------------------------------------------------------------

/// PXY37: `pair` never overwrites: an existing pairing is refused before any BlueZ call.
#[test]
fn test_pxy37_pair_refuses_when_already_paired() {
    let temp = tempfile::tempdir().unwrap();
    let dir = store_dir(&temp);
    write_record(&dir, &existing_record()).unwrap();
    let before = fs::read(dir.join(PAIRING_FILE)).unwrap();
    let bluez = MockBluez::new(Script::default());
    assert_eq!(
        pair(&bluez, &dir, &mut ScriptedUi::new(true)).unwrap_err(),
        PairError::AlreadyPaired
    );
    assert!(bluez.calls().is_empty());
    assert_eq!(fs::read(dir.join(PAIRING_FILE)).unwrap(), before);
}

/// PXY37: a store the daemon would refuse (group/other bits, a symlinked directory) refuses
/// `pair` and `unpair` before any BlueZ call and is left untouched.
#[test]
fn test_pxy37_untrusted_store_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let open = store_dir(&temp);
    fs::create_dir(&open).unwrap();
    fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
    let real = temp.path().join("real");
    write_record(&real, &existing_record()).unwrap();
    let link = temp.path().join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    for dir in [&open, &link] {
        let bluez = MockBluez::new(Script::default());
        assert!(matches!(
            pair(&bluez, dir, &mut ScriptedUi::new(true)).unwrap_err(),
            PairError::StoreRefused
        ));
        assert!(matches!(
            unpair(&bluez, dir).unwrap_err(),
            PairError::StoreRefused
        ));
        assert!(bluez.calls().is_empty());
    }
    assert!(
        real.join(PAIRING_FILE).exists(),
        "the link target is untouched"
    );
    assert_eq!(mode(&open), 0o755);
}

/// PXY37: the writer creates the directory `0700` and the record `0600`, replaces a stale
/// temporary file (a symlink is unlinked, never followed), and refuses an untrusted directory.
#[test]
fn test_pxy37_writer_modes_and_atomicity() {
    let temp = tempfile::tempdir().unwrap();
    let dir = store_dir(&temp);
    let record = existing_record();
    write_record(&dir, &record).unwrap();
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join(PAIRING_FILE)), 0o600);
    assert_eq!(
        fs::read(dir.join(PAIRING_FILE)).unwrap(),
        encode_pairing_record(&record).into_bytes()
    );
    let victim = temp.path().join("victim");
    fs::write(&victim, b"keep").unwrap();
    std::os::unix::fs::symlink(&victim, dir.join(".device.tmp")).unwrap();
    write_record(&dir, &record).unwrap();
    assert_eq!(
        fs::read(&victim).unwrap(),
        b"keep",
        "a planted symlink is never followed"
    );
    assert!(!dir.join(".device.tmp").exists());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(write_record(&dir, &record).is_err());
}

/// PXY37: the CLI refuses `pair` and `unpair` without root before touching anything.
#[test]
fn test_pxy37_cli_pair_and_unpair_need_root() {
    if nix_is_root() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let dir = store_dir(&temp);
    for action in ["pair", "unpair"] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_soos-admin"))
            .args(["proximity", action, "--dir"])
            .arg(&dir)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{action}");
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(text.contains("root"), "{action}: {text}");
        assert!(!dir.exists(), "{action} wrote nothing");
    }
}

fn nix_is_root() -> bool {
    fs::metadata("/proc/self")
        .map(|m| {
            use std::os::unix::fs::MetadataExt;
            m.uid() == 0
        })
        .unwrap_or(false)
}
