//! Contract of `soos-lights probe list` and `probe flash` against the fake OpenRGB server
//! (GitHub #743 Part 3b, architect spec `AI/architect_spec_intruder_alarm.md` §3b.6; test
//! contract §3b.7 tests 8, 9 and 10; matrix ITA52, ITA53): `probe flash` honours
//! `lights.toml` with the service's uniqueness rule on the full listing (`--pattern` optional
//! and winning when given, a refused file exits 78 before any connection) and applies the
//! base-off; `probe list` states the after-alarm behaviour and the base-off per device,
//! without serial or location. Every run uses `env_clear()` with temporary
//! `XDG_RUNTIME_DIR`, `XDG_CONFIG_HOME` and `XDG_STATE_HOME`: the real home is never read.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::fake_server::{FakeServer, Packet, ID_SETCUSTOMMODE, ID_UPDATELEDS, ID_UPDATEMODE};
use common::fixtures::{
    self, capture_g502, capture_legion, capture_receiver, capture_wooting, CAPTURE_LEGION_DIRECT,
    CAPTURE_LEGION_STATIC,
};
use common::{driver_frames, min_gap_ms, visible_state};
use soos_lights::record::stable_hash;
use soos_lights::sdk::codec::Controller;

const WARN_AMBIGUOUS: &str = "light override ambiguous";
const LINE_CURRENT: &str = "  after the alarm: restored to its current state";
const LINE_WHITE: &str = "  after the alarm: lighting not readable by OpenRGB: set to white after the alarm (replug or power-cycle the device for its onboard profile)";
const LINE_SAVING_BASE: &str =
    "  saving base: set to black at the alarm start and restored at the end";

/// The private directories of one run.
struct Env {
    runtime: tempfile::TempDir,
    config: tempfile::TempDir,
    state: tempfile::TempDir,
}

fn env() -> Env {
    let runtime = common::runtime_dir();
    let config = common::runtime_dir();
    let state = common::runtime_dir();
    fs::create_dir(config.path().join("soos")).unwrap();
    Env {
        runtime,
        config,
        state,
    }
}

fn write_toml(e: &Env, content: &str, mode: u32) {
    let path = e.config.path().join("soos").join("lights.toml");
    fs::write(&path, content).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Runs `soos-lights probe <args> --port P --server-uid U` with only the three temporary
/// XDG directories in its environment; bounded.
fn probe(e: &Env, server: &FakeServer, args: &[&str]) -> Output {
    let uid = common::uid().to_string();
    let port = server.port.to_string();
    let child = Command::new(env!("CARGO_BIN_EXE_soos-lights"))
        .env_clear()
        .env("XDG_RUNTIME_DIR", e.runtime.path())
        .env("XDG_CONFIG_HOME", e.config.path())
        .env("XDG_STATE_HOME", e.state.path())
        .arg("probe")
        .args(args)
        .args(["--port", &port, "--server-uid", &uid])
        // Part 5 §5.10 (L10): never reach the real system bus.
        .args(["--keyboard-backlight", "off"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    rx.recv_timeout(Duration::from_secs(20))
        .expect("probe did not exit in time")
        .unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn is_change(p: &Packet) -> bool {
    matches!(p.id, ID_UPDATEMODE | ID_UPDATELEDS | ID_SETCUSTOMMODE)
}

/// The Legion's change packets before its `UPDATEMODE(Direct)`.
fn before_direct(packets: &[Packet], device: u32) -> Vec<Packet> {
    let mut out = Vec::new();
    for p in packets
        .iter()
        .filter(|p| p.device == device && is_change(p))
    {
        if p.update_mode(4)
            .is_some_and(|(i, _)| i == CAPTURE_LEGION_DIRECT as i32)
        {
            return out;
        }
        out.push(p.clone());
    }
    panic!("device {device} never switched to Direct");
}

fn assert_one_base_off(packets: &[Packet], legion: &Controller) {
    let before = before_direct(packets, 0);
    assert_eq!(before.len(), 2, "one base-off: {before:?}");
    assert_eq!(before[0].leds().unwrap(), vec![0; legion.leds.len()]);
    let (index, mode) = before[1].update_mode(4).unwrap();
    assert_eq!(index, CAPTURE_LEGION_STATIC as i32);
    assert_eq!(mode, legion.modes[CAPTURE_LEGION_STATIC]);
}

fn pulse_toml(c: &Controller) -> String {
    format!("[devices]\n\"{}\" = \"pulse\"\n", stable_hash(c))
}

// ---------------------------------------------------------------------------------------
// Test 8 — probe flash honours lights.toml
// ---------------------------------------------------------------------------------------

/// ITA52 (§3b.7 test 8): without `--pattern`, `probe flash` applies the device's
/// `lights.toml` pattern (`pulse` on the Legion): one base-off, then 1 Hz driver frames; the
/// device is restored exactly.
#[test]
fn test_ita52_probe_flash_applies_the_lights_toml_pattern() {
    let legion = capture_legion();
    let server = FakeServer::start(vec![legion.clone()]);
    let e = env();
    write_toml(&e, &pulse_toml(&legion), 0o600);
    let out = probe(&e, &server, &["flash", "--device", "0", "--seconds", "3"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let packets = server.packets();
    assert_one_base_off(&packets, &legion);
    let f: Vec<Instant> = driver_frames(&packets, 0).iter().map(|f| f.0).collect();
    assert!(f.len() >= 3, "{} frames", f.len());
    assert!(min_gap_ms(&f) >= 400, "pulse from lights.toml");
    assert_eq!(visible_state(&server.devices()[0]), visible_state(&legion));
}

/// ITA52 (§3b.7 test 8): `--pattern strobe` wins over the `lights.toml` entry.
#[test]
fn test_ita52_probe_flash_pattern_flag_wins() {
    let legion = capture_legion();
    let server = FakeServer::start(vec![legion.clone()]);
    let e = env();
    write_toml(&e, &pulse_toml(&legion), 0o600);
    let out = probe(
        &e,
        &server,
        &[
            "flash",
            "--device",
            "0",
            "--pattern",
            "strobe",
            "--seconds",
            "2",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let packets = server.packets();
    assert_one_base_off(&packets, &legion);
    let f: Vec<Instant> = driver_frames(&packets, 0).iter().map(|f| f.0).collect();
    assert!(f.len() >= 3, "{} frames", f.len());
    assert!(min_gap_ms(&f) < 400, "the flag's strobe");
}

/// ITA52 (§3b.7 test 8): two identical devices share the `id_stable` of an entry; flashing
/// one of them applies no override (the uniqueness rule runs on the full listing) and writes
/// one `light override ambiguous` WARN; the other device is never touched.
#[test]
fn test_ita52_probe_flash_ambiguous_override_on_the_full_listing() {
    let mut a = capture_legion();
    a.location = b"HID: /dev/hidraw20".to_vec();
    let mut b = capture_legion();
    b.location = b"HID: /dev/hidraw21".to_vec();
    assert_eq!(stable_hash(&a), stable_hash(&b));
    let server = FakeServer::start(vec![a.clone(), b]);
    let e = env();
    write_toml(&e, &pulse_toml(&a), 0o600);
    let out = probe(&e, &server, &["flash", "--device", "0", "--seconds", "2"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(
        stderr(&out).matches(WARN_AMBIGUOUS).count(),
        1,
        "{}",
        stderr(&out)
    );
    let packets = server.packets();
    let f: Vec<Instant> = driver_frames(&packets, 0).iter().map(|f| f.0).collect();
    assert!(f.len() >= 3);
    assert!(min_gap_ms(&f) < 400, "no override: the default strobe");
    assert!(
        packets
            .iter()
            .filter(|p| is_change(p))
            .all(|p| p.device == 0),
        "only the flashed device is written"
    );
}

/// ITA52 (§3b.7 test 8): a refused `lights.toml` (group/other-writable, malformed) exits 78
/// before any connection, with or without `--pattern`.
#[test]
fn test_ita52_probe_flash_refused_lights_toml_exits_78() {
    let legion = capture_legion();
    let cases: Vec<(String, u32)> = vec![
        (pulse_toml(&legion), 0o666),
        ("[devices\n".to_owned(), 0o600),
    ];
    for (content, mode) in cases {
        for with_pattern in [false, true] {
            let server = FakeServer::start(vec![legion.clone()]);
            let e = env();
            write_toml(&e, &content, mode);
            let mut args = vec!["flash", "--device", "0", "--seconds", "1"];
            if with_pattern {
                args.extend(["--pattern", "strobe"]);
            }
            let out = probe(&e, &server, &args);
            assert_eq!(
                out.status.code(),
                Some(78),
                "mode {mode:o} pattern {with_pattern}: {}",
                stderr(&out)
            );
            thread::sleep(Duration::from_millis(100));
            assert_eq!(server.connections(), 0, "no connection");
            assert!(server.packets().is_empty(), "no packet sent");
        }
    }
}

// ---------------------------------------------------------------------------------------
// Test 9 — probe list
// ---------------------------------------------------------------------------------------

/// ITA53 (§3b.7 test 9): `probe list` prints, after each `id_stable` line, the after-alarm
/// line (white for the G502 and the Wooting, current for the Legion, the receiver and a
/// device without LEDs) and the base-off line for the Legion only; never a serial or a
/// location.
#[test]
fn test_ita53_probe_list_states_the_after_alarm_behaviour() {
    let mut legion = capture_legion();
    legion.location = b"HID: /dev/hidraw3".to_vec();
    let mut g502 = capture_g502();
    g502.serial = b"SER-4242".to_vec();
    g502.location = b"HID: /dev/hidraw5".to_vec();
    let devices = vec![
        legion,
        capture_receiver(),
        g502,
        capture_wooting(),
        fixtures::receiver(),
    ];
    let server = FakeServer::start(devices.clone());
    let e = env();
    let out = probe(&e, &server, &["list"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let lines: Vec<&str> = stdout.lines().collect();
    let expected: [(&str, bool); 5] = [
        (LINE_CURRENT, true),
        (LINE_CURRENT, false),
        (LINE_WHITE, false),
        (LINE_WHITE, false),
        (LINE_CURRENT, false),
    ];
    for (c, (after, saving)) in devices.iter().zip(expected) {
        let id_line = format!("  id_stable {}", stable_hash(c));
        let at = lines
            .iter()
            .position(|l| *l == id_line)
            .unwrap_or_else(|| panic!("no id_stable line for {:?}: {stdout}", c.name));
        assert_eq!(lines.get(at + 1).copied(), Some(after), "{stdout}");
        let next = lines.get(at + 2).copied().unwrap_or("");
        assert_eq!(next == LINE_SAVING_BASE, saving, "{stdout}");
    }
    assert_eq!(stdout.matches(LINE_SAVING_BASE).count(), 1);
    for private in ["hidraw", "SER-4242"] {
        assert!(!stdout.contains(private), "probe list leaks {private}");
    }
    assert!(
        server.packets().iter().all(|p| !is_change(p)),
        "probe list writes nothing"
    );
}
