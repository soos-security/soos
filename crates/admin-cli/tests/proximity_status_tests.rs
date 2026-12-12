//! Contract tests of `soos-admin proximity status` (GitHub #682 second slice; ADR 2026-12-12
//! "BLE Proximity Adapter Seam and Pairing Store"; matrix PXY20): read-only, fail closed on a
//! record it cannot trust, and never prints an address or a key.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses direct assertions and unwrap"
)]

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::process::Command;

use soos_admin_cli::proximity::{PairingStatus, ProximityStatusReport, DEFAULT_PROXIMITY_DIR};
use soos_proximity::{
    encode_record, DeviceId, DevicePublicKey, IdentityAddress, PairedDevice, DEVICE_ID_LEN,
    PUBLIC_KEY_LEN,
};

const ADDRESS: &str = "A4:C1:38:00:11:22";

fn device() -> PairedDevice {
    let mut key = [0x42_u8; PUBLIC_KEY_LEN];
    key[0] = 0x04;
    PairedDevice::new(
        DeviceId::from_bytes([0x11; DEVICE_ID_LEN]),
        IdentityAddress::parse(ADDRESS).unwrap(),
        DevicePublicKey::from_sec1_uncompressed(&key).unwrap(),
    )
}

/// Writes a valid store the way the daemon does (`0700` directory, `0600` record).
fn write_store(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    let record = dir.join("device");
    fs::write(&record, encode_record(&device())).unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_soos-admin"))
        .args(args)
        .output()
        .unwrap()
}

/// PXY20: the default directory is the daemon's.
#[test]
fn test_pxy20_default_dir() {
    assert_eq!(DEFAULT_PROXIMITY_DIR, "/var/lib/soos/proximity");
}

/// PXY20: no store reads as not paired; the gate is reported off and the monitor not running.
#[test]
fn test_pxy20_status_not_paired() {
    let temp = tempfile::tempdir().unwrap();
    let report = ProximityStatusReport::probe(&temp.path().join("proximity"));
    assert_eq!(report.pairing, PairingStatus::NotPaired);
    assert_eq!(report.device_id, None);
    assert_eq!(report.gate, "off");
    assert_eq!(report.monitor, "not running");
}

/// PXY20: a valid store reports the random device id only, never the address or the key.
#[test]
fn test_pxy20_status_paired_shows_id_only() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("proximity");
    write_store(&dir);
    let report = ProximityStatusReport::probe(&dir);
    assert_eq!(report.pairing, PairingStatus::Paired);
    assert_eq!(report.device_id, Some("11".repeat(DEVICE_ID_LEN)));
    for text in [
        report.format_table(),
        report.to_json(),
        format!("{report:?}"),
    ] {
        assert!(!text.to_uppercase().contains("A4:C1"), "{text}");
        assert!(!text.contains("4242"), "{text}");
    }
}

/// PXY20: a record it cannot trust (symlink, loose mode, malformed) is `invalid`, never
/// `not paired` and never `paired`.
#[test]
fn test_pxy20_status_untrusted_record_is_invalid() {
    let temp = tempfile::tempdir().unwrap();

    let dir = temp.path().join("loose");
    write_store(&dir);
    fs::set_permissions(dir.join("device"), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(
        ProximityStatusReport::probe(&dir).pairing,
        PairingStatus::Invalid
    );

    let real = temp.path().join("real");
    write_store(&real);
    let dir = temp.path().join("linked");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    symlink(real.join("device"), dir.join("device")).unwrap();
    assert_eq!(
        ProximityStatusReport::probe(&dir).pairing,
        PairingStatus::Invalid
    );

    let dir_link = temp.path().join("dir-link");
    symlink(&real, &dir_link).unwrap();
    assert_eq!(
        ProximityStatusReport::probe(&dir_link).pairing,
        PairingStatus::Invalid
    );

    let dir = temp.path().join("broken");
    write_store(&dir);
    fs::write(dir.join("device"), b"soos-proximity-pairing v1\n").unwrap();
    let report = ProximityStatusReport::probe(&dir);
    assert_eq!(report.pairing, PairingStatus::Invalid);
    assert_eq!(report.device_id, None);
}

/// PXY20: the CLI is read-only: it writes nothing and exits 0; JSON carries the fields.
#[test]
fn test_pxy20_cli_status_is_read_only() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("proximity");
    let out = run(&["proximity", "status", "--dir", dir.to_str().unwrap()]);
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("not paired"), "{stdout}");
    assert!(!dir.exists(), "status never creates the store");

    write_store(&dir);
    let out = run(&[
        "--format",
        "json",
        "proximity",
        "status",
        "--dir",
        dir.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{out:?}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["pairing"], "paired");
    assert_eq!(json["device_id"], "11".repeat(DEVICE_ID_LEN));
    assert_eq!(json["gate"], "off");
    assert!(!String::from_utf8_lossy(&out.stdout).contains("A4:C1"));
}
