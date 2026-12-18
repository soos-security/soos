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

// ---------------------------------------------------------------------------------------------
// PXY30: the runtime view of the proximity gate (GitHub #683, ADR 2026-12-12 "Proximity Gate and
// Walk-Away Lock"): read from `<runtime_dir>/proximity-status`, an ignored gate is visible.
// ---------------------------------------------------------------------------------------------

use soos_admin_cli::proximity::{
    gate_effect, read_runtime, runtime_summary, RuntimeView, DEFAULT_RUNTIME_DIR, STATUS_FILE,
};
use soos_proximity::{
    encode_status, AdapterHealth, GateMode, PairingState, ProximityState, RuntimeStatus,
    MAX_STATUS_LEN,
};

fn status(gate: GateMode, state: ProximityState, adapter: AdapterHealth) -> RuntimeStatus {
    RuntimeStatus {
        gate,
        walk_away: true,
        pairing: PairingState::Paired,
        state,
        adapter,
    }
}

fn write_runtime(dir: &Path, status: &RuntimeStatus) {
    fs::write(dir.join(STATUS_FILE), encode_status(status)).unwrap();
}

/// PXY30: the defaults equal the daemon's runtime directory and status file name.
#[test]
fn test_pxy30_runtime_defaults() {
    assert_eq!(DEFAULT_RUNTIME_DIR, "/run/soos");
    assert_eq!(STATUS_FILE, "proximity-status");
}

/// PXY30: a missing file is "not running"; a valid one is read; anything else is invalid, a
/// symlink and a FIFO included (never followed, never blocking).
#[test]
fn test_pxy30_read_runtime() {
    let temp = tempfile::tempdir().unwrap();
    assert_eq!(read_runtime(temp.path()), RuntimeView::NotRunning);
    let s = status(
        GateMode::FaceAndPresence,
        ProximityState::Near,
        AdapterHealth::Working,
    );
    write_runtime(temp.path(), &s);
    assert_eq!(read_runtime(temp.path()), RuntimeView::Running(s));

    let file = temp.path().join(STATUS_FILE);
    fs::write(&file, "garbage\n").unwrap();
    assert_eq!(read_runtime(temp.path()), RuntimeView::Invalid);
    fs::write(&file, vec![b'a'; MAX_STATUS_LEN + 1]).unwrap();
    assert_eq!(read_runtime(temp.path()), RuntimeView::Invalid);

    fs::remove_file(&file).unwrap();
    let target = temp.path().join("real");
    write_runtime(temp.path(), &s);
    fs::rename(&file, &target).unwrap();
    symlink(&target, &file).unwrap();
    assert_eq!(read_runtime(temp.path()), RuntimeView::Invalid);

    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert_eq!(read_runtime(temp.path()), RuntimeView::Invalid);
    fs::remove_dir(&file).unwrap();
    assert!(Command::new("mkfifo")
        .arg(&file)
        .status()
        .unwrap()
        .success());
    assert_eq!(read_runtime(temp.path()), RuntimeView::Invalid);
}

/// PXY30: what the gate does now, for every adapter condition; an ignored gate is upper case.
#[test]
fn test_pxy30_gate_effect_labels() {
    let face = GateMode::FaceAndPresence;
    assert_eq!(
        gate_effect(&status(
            GateMode::Off,
            ProximityState::Away,
            AdapterHealth::Working
        )),
        "off"
    );
    assert_eq!(
        gate_effect(&status(face, ProximityState::Near, AdapterHealth::Working)),
        "open (phone near)"
    );
    assert_eq!(
        gate_effect(&status(face, ProximityState::Away, AdapterHealth::Working)),
        "closed (phone away)"
    );
    assert_eq!(
        gate_effect(&status(
            face,
            ProximityState::Uncertain,
            AdapterHealth::Unknown
        )),
        "closed (phone not detected)"
    );
    for (adapter, needle) in [
        (AdapterHealth::Off, "IGNORED (Bluetooth off"),
        (AdapterHealth::Missing, "IGNORED (no Bluetooth adapter"),
        (AdapterHealth::Broken, "IGNORED (Bluetooth adapter errors"),
    ] {
        let label = gate_effect(&status(face, ProximityState::Uncertain, adapter));
        assert!(label.starts_with(needle), "{label}");
        assert!(label.contains("work without the phone"), "{label}");
        let summary = runtime_summary(RuntimeView::Running(status(
            GateMode::PresenceOnly,
            ProximityState::Uncertain,
            adapter,
        )));
        assert!(summary.starts_with(needle), "{summary}");
        assert!(summary.contains(adapter.as_str()), "{summary}");
    }
    let mut unpaired = status(face, ProximityState::Uncertain, AdapterHealth::Unknown);
    unpaired.pairing = PairingState::NotPaired;
    assert_eq!(gate_effect(&unpaired), "IGNORED (no phone paired)");
    assert_eq!(runtime_summary(RuntimeView::NotRunning), "off");
    assert!(runtime_summary(RuntimeView::Unreadable).contains("run as root"));
}

/// PXY30: the report carries the runtime view; the table and JSON show it and never the address
/// or the key.
#[test]
fn test_pxy30_report_with_runtime() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("proximity");
    write_store(&dir);
    let view = RuntimeView::Running(status(
        GateMode::FaceAndPresence,
        ProximityState::Uncertain,
        AdapterHealth::Off,
    ));
    let report = ProximityStatusReport::probe_with_runtime(&dir, view);
    assert_eq!(report.pairing, PairingStatus::Paired);
    assert_eq!(report.gate, "face_and_presence");
    assert_eq!(report.monitor, "running");
    assert_eq!(report.walk_away_lock, "on");
    assert_eq!(report.state, Some("uncertain"));
    assert_eq!(report.adapter, Some("off"));
    assert!(report.gate_effect.starts_with("IGNORED"));
    for text in [
        report.format_table(),
        report.to_json(),
        format!("{report:?}"),
    ] {
        assert!(text.contains("IGNORED"), "{text}");
        assert!(!text.contains(ADDRESS) && !text.contains("A4:C1"), "{text}");
        assert!(!text.contains(&"42".repeat(8)), "{text}");
    }
}

/// PXY30: the CLI reads the runtime file of `--runtime-dir` (proximity status) and of the
/// socket directory (`soos-admin status`), and writes nothing.
#[test]
fn test_pxy30_cli_shows_the_runtime_view() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("proximity");
    write_store(&dir);
    let runtime = temp.path().join("run");
    fs::create_dir(&runtime).unwrap();
    write_runtime(
        &runtime,
        &status(
            GateMode::FaceAndPresence,
            ProximityState::Away,
            AdapterHealth::Broken,
        ),
    );
    let out = run(&[
        "--format",
        "json",
        "proximity",
        "status",
        "--dir",
        dir.to_str().unwrap(),
        "--runtime-dir",
        runtime.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{out:?}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["gate"], "face_and_presence");
    assert_eq!(json["adapter"], "broken");
    assert_eq!(json["state"], "away");
    assert!(json["gate_effect"].as_str().unwrap().starts_with("IGNORED"));

    let socket = runtime.join("daemon.sock");
    let out = run(&["--socket-path", socket.to_str().unwrap(), "status"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout
        .lines()
        .find(|l| l.starts_with("Proximity Gate:"))
        .unwrap_or_else(|| panic!("status shows the proximity gate: {stdout}"));
    assert!(line.contains("IGNORED (Bluetooth adapter errors"), "{line}");
    assert_eq!(
        fs::read_dir(&runtime).unwrap().count(),
        1,
        "nothing written"
    );
}

// ---------------------------------------------------------------------------------------------
// PXY42: `soos-admin status` names the pairing; `proximity status` shows the calibrated
// thresholds of the record, never the address or the key (GitHub #682 last code slice).
// ---------------------------------------------------------------------------------------------

use soos_proximity::{encode_pairing_record, PairingRecord, RssiThresholds};

/// PXY42: the summary line names the pairing of the runtime view.
#[test]
fn test_pxy42_summary_names_the_pairing() {
    let mut s = status(
        GateMode::FaceAndPresence,
        ProximityState::Near,
        AdapterHealth::Working,
    );
    let summary = runtime_summary(RuntimeView::Running(s));
    assert!(summary.starts_with("open (phone near)"), "{summary}");
    assert!(summary.contains("pairing paired"), "{summary}");
    s.pairing = PairingState::NotPaired;
    let summary = runtime_summary(RuntimeView::Running(s));
    assert!(summary.contains("pairing not paired"), "{summary}");
    s.pairing = PairingState::Invalid;
    let summary = runtime_summary(RuntimeView::Running(s));
    assert!(summary.contains("pairing INVALID"), "{summary}");
    // The admin label is the shared one.
    assert_eq!(gate_effect(&s), soos_proximity::gate_effect(&s));
}

/// PXY42: a calibrated record shows its thresholds; a v1 record shows the defaults; neither
/// shows the address or the key.
#[test]
fn test_pxy42_report_shows_the_thresholds() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("proximity");
    write_store(&dir);
    let report = ProximityStatusReport::probe(&dir);
    assert_eq!(report.thresholds, None);
    assert!(
        report
            .format_table()
            .contains("Thresholds:  default (not calibrated)"),
        "{}",
        report.format_table()
    );

    let thresholds = RssiThresholds::new(-60, -72).unwrap();
    let record = PairingRecord::new(device(), Some(thresholds));
    fs::write(dir.join("device"), encode_pairing_record(&record)).unwrap();
    let report = ProximityStatusReport::probe(&dir);
    assert_eq!(report.thresholds, Some(thresholds));
    let table = report.format_table();
    assert!(
        table.contains("Thresholds:  near >= -60 dBm, away <= -72 dBm (calibrated)"),
        "{table}"
    );
    let json: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(json["thresholds"]["near_dbm"], -60);
    assert_eq!(json["thresholds"]["away_dbm"], -72);
    for text in [table, report.to_json(), format!("{report:?}")] {
        assert!(!text.contains(ADDRESS) && !text.contains("A4:C1"), "{text}");
        assert!(!text.contains(&"42".repeat(8)), "{text}");
    }
}
