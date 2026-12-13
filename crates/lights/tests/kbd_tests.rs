//! Contract of the UPower keyboard backlight fallback of `soos-lights` (GitHub #743 Part 5,
//! architect spec `AI/architect_spec_intruder_alarm.md` §5.3–§5.7 and §5.9 L1–L12; owner
//! ruling QK1 of 2026-12-13: both keyboards blink, only a driven OpenRGB laptop-type device
//! (19) suppresses the UPower blink in `auto`; matrix ITA57–ITA61).
//!
//! Every bus is the scripted fake of `soos-kbd-backlight` (feature `fake-bus`) in a
//! temporary directory, and every OpenRGB server the loopback fake of `tests/common`: no
//! test reaches the real system bus, and nothing here plays any sound.
//!
//! Log lines with an index follow the existing `"<fixed text> <index>"` form.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    clippy::too_many_lines,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::collections::HashMap;
use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use soos_intruder::alarm_signal::AlarmSignal;
use soos_kbd_backlight::fake_bus::{CallRecord, FakeBacklight, FakeBus, FakeUpower};
use soos_kbd_backlight::{BacklightPath, UPowerKbd, KBD_PATH_PREFIX};
use soos_lights::cli::{parse_args, CliError, Invocation};
use soos_lights::driver::{pattern_steps, LIGHTS_STROBE_STEPS};
use soos_lights::kbd::{
    drives_laptop, flash_one, kbd_wanted, probe_lines, recover_kbd_record, resolve_mode,
    run_kbd_driver, FlashError, KbdActivation, KbdDriverOutcome, KbdDriverSpec, KbdMode,
    KbdOptions, KbdRecovery, KbdReplayState, OpenRgbLaptop, INFO_KBD_DROPPED,
    INFO_KBD_LEFT_TO_OPENRGB_LAPTOP, INFO_KBD_REPLAYED, INFO_KBD_SKIPPED, INFO_KBD_SLOW_PULSE,
    INFO_NO_KBD_BACKLIGHT, INFO_UPOWER_UNAVAILABLE, KBD_MIN_WRITE_GAP_MS, KBD_RESTORE_DEADLINE_MS,
    KBD_SLOW_CALL_MS, KBD_SLOW_STREAK, KBD_START_DEADLINE_MS, OPENRGB_TYPE_LAPTOP,
    PROBE_LINE_BLINKS, PROBE_LINE_DISABLED, PROBE_LINE_LEFT_TO_OPENRGB, PROBE_UPOWER_UNAVAILABLE,
    WARN_KBD_NOT_ALLOWED, WARN_KBD_RECORD_DROPPED, WARN_KBD_RECORD_NOT_WRITTEN,
    WARN_KBD_RECORD_PRESENT, WARN_KBD_RESTORE_UNVERIFIED,
};
use soos_lights::kbd_record::{
    encode_kbd_record, parse_kbd_record, read_kbd_record, write_kbd_record, KbdRecord,
    KbdRecordEntry, KBD_RECORD_FILE_NAME, KBD_RECORD_MAX_AGE_S, KBD_RECORD_VERSION,
    MAX_KBD_RECORD_BYTES,
};
use soos_lights::lifecycle::{activate, run, DRIVER_JOIN_MS};
use soos_lights::overrides::{parse_overrides, OverrideError, Overrides, EXIT_CONFIG};
use soos_lights::record::RecordError;
use soos_lights::sdk::transport::Endpoint;
use soos_lights::{Clock, Log, Options, Pattern, SystemClock};

use common::fake_server::FakeServer;
use common::fixtures;
use common::{driver_frames, now_unix_ms, uid, write_live_signal, write_signal, RecLog};

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

const MAX: i32 = 3;
const CAPTURED: i32 = 1;

fn path_of(suffix: &str) -> String {
    if suffix.is_empty() {
        KBD_PATH_PREFIX.to_owned()
    } else {
        format!("{KBD_PATH_PREFIX}/{suffix}")
    }
}

fn bp(suffix: &str) -> BacklightPath {
    BacklightPath::parse(&path_of(suffix)).unwrap()
}

/// A loopback port with no listener (the OpenRGB server is unreachable).
fn dead_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Options for the keyboard alone: an unreachable OpenRGB server, the runtime directory
/// `dir`, the state directory `dir/soos`.
fn kbd_options(dir: &tempfile::TempDir, socket: Option<PathBuf>, mode: KbdMode) -> Options {
    Options {
        endpoint: Endpoint {
            port: dead_port(),
            ipv6: false,
        },
        expected_server_uid: uid(),
        reduce_motion: false,
        runtime_dir: dir.path().to_path_buf(),
        uid: uid(),
        overrides: Overrides::default(),
        state_dir: Some(dir.path().join("soos")),
        kbd: KbdOptions {
            mode,
            pattern: None,
            bus_socket: socket,
        },
    }
}

fn state(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("soos")
}

fn bus_with(
    backlights: Vec<FakeBacklight>,
    f: impl FnOnce(&mut FakeUpower),
) -> (tempfile::TempDir, FakeBus) {
    let d = tempfile::tempdir().unwrap();
    let mut u = FakeUpower {
        backlights,
        ..FakeUpower::default()
    };
    f(&mut u);
    let bus = FakeBus::with(d.path(), u);
    (d, bus)
}

fn one_backlight() -> Vec<FakeBacklight> {
    vec![FakeBacklight::new("kbd_a", MAX, CAPTURED)]
}

fn calls_of(bus: &FakeBus, member: &str) -> Vec<CallRecord> {
    bus.calls()
        .into_iter()
        .filter(|c| c.member == member)
        .collect()
}

/// The `SetBrightness` levels on one backlight, in order.
fn sets(bus: &FakeBus, suffix: &str) -> Vec<i32> {
    let p = path_of(suffix);
    calls_of(bus, "SetBrightness")
        .into_iter()
        .filter(|c| c.path == p)
        .filter_map(|c| c.arg)
        .collect()
}

fn set_records(bus: &FakeBus, suffix: &str) -> Vec<CallRecord> {
    let p = path_of(suffix);
    calls_of(bus, "SetBrightness")
        .into_iter()
        .filter(|c| c.path == p)
        .collect()
}

fn wait_for(timeout: Duration, pred: impl Fn() -> bool) -> bool {
    let end = Instant::now() + timeout;
    loop {
        if pred() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn dyn_log(log: &Arc<RecLog>) -> Arc<dyn Log> {
    Arc::clone(log) as Arc<dyn Log>
}

fn system_clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock::new())
}

fn start(options: &Options, log: &Arc<RecLog>, verdict: OpenRgbLaptop) -> Option<KbdActivation> {
    KbdActivation::start(options, system_clock(), dyn_log(log), verdict)
}

fn count(log: &RecLog, text: &str) -> usize {
    log.count_containing(text)
}

/// The INFO/WARN lines of the keyboard path.
fn kbd_lines(log: &RecLog) -> Vec<String> {
    log.all()
        .into_iter()
        .map(|(_, t)| t)
        .filter(|t| t.contains("keyboard") || t.contains("upower") || t.contains("system bus"))
        .collect()
}

/// Writes `lights-kbd.json` by hand (0700 directory, 0600 file).
fn plant_kbd_record(state: &Path, written_unix_ms: u64, entries: &[(&str, i32, i32)]) {
    fs::create_dir_all(state).unwrap();
    fs::set_permissions(state, fs::Permissions::from_mode(0o700)).unwrap();
    let items: Vec<String> = entries
        .iter()
        .map(|(suffix, level, max)| {
            format!(
                "{{\"path\":\"{}\",\"level\":{level},\"max\":{max}}}",
                path_of(suffix)
            )
        })
        .collect();
    let json = format!(
        "{{\"v\":1,\"written_unix_ms\":{written_unix_ms},\"backlights\":[{}]}}",
        items.join(",")
    );
    let path = state.join(KBD_RECORD_FILE_NAME);
    fs::write(&path, json).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}

/// The record entries as `(suffix-path, level, max)`, read as raw JSON (independent of the
/// codec under test); `None` when the file is absent.
fn record_entries(state: &Path) -> Option<Vec<(String, i64, i64)>> {
    let bytes = fs::read(state.join(KBD_RECORD_FILE_NAME)).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    Some(
        v["backlights"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["path"].as_str().unwrap().to_owned(),
                    e["level"].as_i64().unwrap(),
                    e["max"].as_i64().unwrap(),
                )
            })
            .collect(),
    )
}

const DAY_MS: u64 = 24 * 3600 * 1000;

/// The service loop in a thread.
struct Loop {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<i32>>,
}

impl Loop {
    fn start(options: Options, log: &Arc<RecLog>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let log = dyn_log(log);
        let s = Arc::clone(&stop);
        let handle = thread::spawn(move || run(&options, system_clock(), s, log));
        Self {
            stop,
            handle: Some(handle),
        }
    }

    fn stop(mut self) -> i32 {
        self.stop.store(true, Ordering::SeqCst);
        self.handle.take().unwrap().join().unwrap()
    }
}

impl Drop for Loop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

// ---------------------------------------------------------------------------------------
// Injected clocks
// ---------------------------------------------------------------------------------------

/// A virtual clock (as `driver_tests.rs`): `sleep_until_ms` jumps to the deadline (or to a
/// scripted late wake, or at most `early_wake_ms` ahead: a spurious early wake) and raises
/// the stop flag once the time reaches `stop_at`.
struct FakeClock {
    now: Mutex<u64>,
    late: Mutex<HashMap<u64, u64>>,
    early_wake_ms: Option<u64>,
    stop_at: u64,
    stop: Arc<AtomicBool>,
}

impl FakeClock {
    fn new(stop_at: u64, stop: &Arc<AtomicBool>) -> Self {
        Self {
            now: Mutex::new(0),
            late: Mutex::new(HashMap::new()),
            early_wake_ms: None,
            stop_at,
            stop: Arc::clone(stop),
        }
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        *self.now.lock().unwrap()
    }

    fn sleep_until_ms(&self, deadline_ms: u64) {
        let actual = self
            .late
            .lock()
            .unwrap()
            .remove(&deadline_ms)
            .unwrap_or(deadline_ms);
        let mut now = self.now.lock().unwrap();
        let actual = match self.early_wake_ms {
            Some(step) => actual.min((*now).saturating_add(step)),
            None => actual,
        };
        *now = (*now).max(actual);
        if *now >= self.stop_at {
            self.stop.store(true, Ordering::SeqCst);
        }
    }
}

/// A real-time clock whose third sleep panics (a driver panic).
struct PanicClock {
    inner: SystemClock,
    sleeps: AtomicUsize,
}

impl Clock for PanicClock {
    fn now_ms(&self) -> u64 {
        self.inner.now_ms()
    }

    fn sleep_until_ms(&self, deadline_ms: u64) {
        assert!(
            self.sleeps.fetch_add(1, Ordering::SeqCst) < 2,
            "injected keyboard driver panic"
        );
        self.inner.sleep_until_ms(deadline_ms);
    }
}

/// The step boundaries of a table, from 0, strictly below `until`: `(time, on)`.
fn boundaries(table: &[(bool, u64)], until: u64) -> Vec<(u64, bool)> {
    let mut out = Vec::new();
    let mut t = 0;
    'outer: loop {
        for &(on, len) in table {
            if t >= until {
                break 'outer;
            }
            out.push((t, on));
            t += len;
        }
    }
    out
}

fn level_of(on: bool) -> i32 {
    if on {
        MAX
    } else {
        0
    }
}

fn driver_spec(bus: &FakeBus, suffix: &str, pattern: Pattern, reduced: bool) -> KbdDriverSpec {
    KbdDriverSpec {
        socket: bus.socket(),
        uid: uid(),
        path: bp(suffix),
        max: MAX,
        index: 0,
        pattern,
        reduced,
        origin_ms: 0,
    }
}

/// Runs a driver on a virtual clock until `stop_at`.
fn run_virtual(
    bus: &FakeBus,
    pattern: Pattern,
    reduced: bool,
    stop_at: u64,
    tune: impl FnOnce(&mut FakeClock),
) -> (KbdDriverOutcome, Arc<RecLog>) {
    let stop = Arc::new(AtomicBool::new(false));
    let mut clock = FakeClock::new(stop_at, &stop);
    tune(&mut clock);
    let log = Arc::new(RecLog::default());
    let outcome = run_kbd_driver(
        &driver_spec(bus, "kbd_a", pattern, reduced),
        None,
        &clock,
        &stop,
        log.as_ref(),
    );
    (outcome, log)
}

/// Runs a driver on the real clock for `ms`, then raises its stop flag.
fn run_real(
    bus: &FakeBus,
    pattern: Pattern,
    steps: Option<Vec<(bool, u64)>>,
    ms: u64,
) -> (KbdDriverOutcome, Arc<RecLog>) {
    let stop = Arc::new(AtomicBool::new(false));
    let log = Arc::new(RecLog::default());
    let spec = driver_spec(bus, "kbd_a", pattern, false);
    let handle = {
        let (stop, log) = (Arc::clone(&stop), Arc::clone(&log));
        thread::spawn(move || {
            let clock = SystemClock::new();
            run_kbd_driver(&spec, steps.as_deref(), &clock, &stop, log.as_ref())
        })
    };
    thread::sleep(Duration::from_millis(ms));
    stop.store(true, Ordering::SeqCst);
    (handle.join().unwrap(), log)
}

// ---------------------------------------------------------------------------------------
// L1 — decision
// ---------------------------------------------------------------------------------------

/// ITA57 (L1, QK1): only type 19 (laptop) counts; type 5 (keyboard) never does.
#[test]
fn test_ita57_l1_drives_laptop_only_for_type_19() {
    assert_eq!(OPENRGB_TYPE_LAPTOP, 19);
    assert!(drives_laptop(&[19]));
    assert!(drives_laptop(&[5, 2, 19]));
    assert!(
        !drives_laptop(&[5]),
        "a type-5 keyboard never suppresses the UPower blink"
    );
    for t in (0..=4).chain(6..=18).chain([20, 21, -1, 99]) {
        assert!(!drives_laptop(&[t]), "type {t}");
    }
    assert!(!drives_laptop(&[]));
}

/// ITA57 (L1): the 3 × 2 table of `kbd_wanted`.
#[test]
fn test_ita57_l1_kbd_wanted_table() {
    use OpenRgbLaptop::{Driven, NotDriven};
    assert!(kbd_wanted(KbdMode::Auto, NotDriven));
    assert!(!kbd_wanted(KbdMode::Auto, Driven));
    assert!(kbd_wanted(KbdMode::On, NotDriven));
    assert!(kbd_wanted(KbdMode::On, Driven));
    assert!(!kbd_wanted(KbdMode::Off, NotDriven));
    assert!(!kbd_wanted(KbdMode::Off, Driven));
    assert_eq!(KbdMode::default(), KbdMode::Auto);
}

/// ITA57 (L1): precedence CLI > `lights.toml` > `Auto`.
#[test]
fn test_ita57_l1_mode_precedence() {
    assert_eq!(resolve_mode(None, None), KbdMode::Auto);
    assert_eq!(resolve_mode(None, Some(KbdMode::Off)), KbdMode::Off);
    assert_eq!(resolve_mode(None, Some(KbdMode::On)), KbdMode::On);
    assert_eq!(
        resolve_mode(Some(KbdMode::On), Some(KbdMode::Off)),
        KbdMode::On
    );
    assert_eq!(
        resolve_mode(Some(KbdMode::Off), Some(KbdMode::On)),
        KbdMode::Off
    );
    assert_eq!(
        resolve_mode(Some(KbdMode::Auto), Some(KbdMode::Off)),
        KbdMode::Auto
    );
}

/// ITA57 (L1, §5.3): `Activation::drives_laptop` is true only for a driven type-19 device;
/// the type-5 Legion and Wooting captures, and a skipped type-19 device, are not.
#[test]
fn test_ita57_l1_activation_drives_laptop_verdict() {
    let mut laptop = fixtures::legion(4);
    laptop.device_type = OPENRGB_TYPE_LAPTOP;
    let mut skipped_laptop = fixtures::receiver();
    skipped_laptop.device_type = OPENRGB_TYPE_LAPTOP;
    for (devices, want) in [
        (
            vec![fixtures::capture_legion(), fixtures::capture_wooting()],
            false,
        ),
        (
            vec![fixtures::capture_g502(), fixtures::capture_receiver()],
            false,
        ),
        (vec![laptop], true),
        (vec![fixtures::wooting(), skipped_laptop], false),
    ] {
        let server = FakeServer::start(devices);
        let dir = common::runtime_dir();
        let options = common::options(&server, &dir);
        let log = Arc::new(RecLog::default());
        let a = activate(&options, system_clock(), dyn_log(&log)).unwrap();
        let got = a.drives_laptop();
        let _ = a.deactivate();
        assert_eq!(
            got,
            want,
            "{:?}",
            server
                .devices()
                .iter()
                .map(|c| c.device_type)
                .collect::<Vec<_>>()
        );
    }
}

/// ITA57 (§5.6): `Activation::request_stop` stops the OpenRGB drivers before `deactivate`.
#[test]
fn test_ita57_l1_activation_request_stop_stops_the_drivers() {
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let dir = common::runtime_dir();
    let options = common::options(&server, &dir);
    let log = Arc::new(RecLog::default());
    let a = activate(&options, system_clock(), dyn_log(&log)).unwrap();
    assert!(
        server.wait_until(Duration::from_secs(3), |s| !driver_frames(&s.packets, 0)
            .is_empty())
    );
    a.request_stop();
    thread::sleep(Duration::from_millis(DRIVER_JOIN_MS));
    let before = driver_frames(&server.packets(), 0).len();
    thread::sleep(Duration::from_millis(800));
    let after = driver_frames(&server.packets(), 0).len();
    let _ = a.deactivate();
    assert_eq!(before, after, "no driver frame after request_stop");
}

// ---------------------------------------------------------------------------------------
// L2 — lights.toml and the flag
// ---------------------------------------------------------------------------------------

/// ITA57 (L2): the `[keyboard_backlight]` table with each valid mode and pattern.
#[test]
fn test_ita57_l2_toml_table_modes_and_patterns() {
    for (text, mode) in [
        ("auto", KbdMode::Auto),
        ("on", KbdMode::On),
        ("off", KbdMode::Off),
    ] {
        let o = parse_overrides(format!("[keyboard_backlight]\nmode = \"{text}\"\n").as_bytes())
            .unwrap();
        assert_eq!(o.keyboard_backlight.mode, Some(mode), "{text}");
        assert_eq!(o.keyboard_backlight.pattern, None);
    }
    for (text, pattern) in [
        ("strobe", Pattern::Strobe),
        ("pulse", Pattern::Pulse),
        ("steady", Pattern::Steady),
    ] {
        let o = parse_overrides(
            format!("[keyboard_backlight]\nmode = \"on\"\npattern = \"{text}\"\n").as_bytes(),
        )
        .unwrap();
        assert_eq!(o.keyboard_backlight.pattern, Some(pattern), "{text}");
    }
    let both = parse_overrides(
        b"[devices]\n\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" = \"pulse\"\n\n[keyboard_backlight]\npattern = \"pulse\"\n",
    )
    .unwrap();
    assert_eq!(both.devices.len(), 1);
    assert_eq!(both.keyboard_backlight.mode, None);
    assert_eq!(both.keyboard_backlight.pattern, Some(Pattern::Pulse));
}

/// ITA57 (L2): a bad value or an unknown key in the table is refused with exit 78.
#[test]
fn test_ita57_l2_toml_bad_value_and_unknown_key_refused() {
    for (text, want) in [
        (
            "[keyboard_backlight]\nmode = \"sometimes\"\n",
            OverrideError::BadValue,
        ),
        (
            "[keyboard_backlight]\npattern = \"blink\"\n",
            OverrideError::BadValue,
        ),
        ("[keyboard_backlight]\nmode = 1\n", OverrideError::Malformed),
        (
            "[keyboard_backlight]\nmode = \"on\"\nspeed = 2\n",
            OverrideError::Malformed,
        ),
    ] {
        let got = parse_overrides(text.as_bytes());
        assert_eq!(got, Err(want), "{text}");
        assert_eq!(got.unwrap_err().exit_code(), EXIT_CONFIG);
    }
}

/// ITA57 (L2): a file without the table means `Auto` and no pattern (the strobe).
#[test]
fn test_ita57_l2_toml_without_table_is_auto_strobe() {
    for text in ["", "[devices]\n"] {
        let o = parse_overrides(text.as_bytes()).unwrap();
        assert_eq!(o.keyboard_backlight.mode, None);
        assert_eq!(resolve_mode(None, o.keyboard_backlight.mode), KbdMode::Auto);
        assert_eq!(o.keyboard_backlight.pattern, None);
    }
    assert_eq!(KbdOptions::default().mode, KbdMode::Auto);
    assert_eq!(KbdOptions::default().pattern, None);
    assert_eq!(KbdOptions::default().bus_socket, None);
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// ITA57 (L2, §5.3): `--keyboard-backlight auto|on|off`; a duplicate or a bad value is
/// refused.
#[test]
fn test_ita57_l2_cli_keyboard_backlight_flag() {
    for (text, mode) in [
        ("auto", KbdMode::Auto),
        ("on", KbdMode::On),
        ("off", KbdMode::Off),
    ] {
        match parse_args(&args(&["--keyboard-backlight", text]), None) {
            Ok(Invocation::Run(a)) => assert_eq!(a.keyboard_backlight, Some(mode), "{text}"),
            other => panic!("{text}: {other:?}"),
        }
    }
    match parse_args(&args(&[]), None) {
        Ok(Invocation::Run(a)) => assert_eq!(a.keyboard_backlight, None),
        other => panic!("{other:?}"),
    }
    for bad in [
        &["--keyboard-backlight"][..],
        &["--keyboard-backlight", "maybe"],
        &["--keyboard-backlight", "ON"],
        &["--keyboard-backlight", "on", "--keyboard-backlight", "off"],
    ] {
        assert_eq!(
            parse_args(&args(bad), None),
            Err(CliError::Invalid),
            "{bad:?}"
        );
    }
}

/// A private runtime directory, a config home and a state home for the binary.
struct Env {
    runtime: tempfile::TempDir,
    config: tempfile::TempDir,
    state: tempfile::TempDir,
}

fn env() -> Env {
    let e = Env {
        runtime: common::runtime_dir(),
        config: common::runtime_dir(),
        state: common::runtime_dir(),
    };
    fs::create_dir(e.config.path().join("soos")).unwrap();
    e
}

fn binary(e: &Env, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_soos-lights"));
    c.env_clear()
        .env("XDG_RUNTIME_DIR", e.runtime.path())
        .env("XDG_CONFIG_HOME", e.config.path())
        .env("XDG_STATE_HOME", e.state.path())
        .env("HOME", e.config.path())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}

fn output_within(mut c: Command, within: Duration) -> Option<Output> {
    let mut child = c.spawn().unwrap();
    let started = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            return Some(child.wait_with_output().unwrap());
        }
        if started.elapsed() > within {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn write_toml(e: &Env, content: &str) {
    let path = e.config.path().join("soos").join("lights.toml");
    fs::write(&path, content).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}

/// ITA57 (L2): the binary refuses a bad `--keyboard-backlight` and a bad table with 78.
#[test]
fn test_ita57_l2_binary_refusals_exit_78() {
    let e = env();
    let out = output_within(
        binary(&e, &["--port", "1", "--keyboard-backlight", "maybe"]),
        Duration::from_secs(10),
    )
    .expect("exits");
    assert_eq!(out.status.code(), Some(EXIT_CONFIG));
    write_toml(&e, "[keyboard_backlight]\nmode = \"sometimes\"\n");
    let out = output_within(
        binary(&e, &["--port", "1", "--keyboard-backlight", "off"]),
        Duration::from_secs(10),
    )
    .expect("exits");
    assert_eq!(out.status.code(), Some(EXIT_CONFIG));
}

/// ITA57 (L2): a valid table (mode `off`, the safe value here: no record, so no bus
/// connection) is accepted: the service runs.
#[test]
fn test_ita57_l2_binary_accepts_a_valid_table() {
    let e = env();
    write_toml(
        &e,
        "[keyboard_backlight]\nmode = \"off\"\npattern = \"pulse\"\n",
    );
    let out = output_within(
        binary(&e, &["--port", "1", "--keyboard-backlight", "off"]),
        Duration::from_millis(800),
    );
    assert!(out.is_none(), "the service runs: {out:?}");
}

// ---------------------------------------------------------------------------------------
// L3 — blink
// ---------------------------------------------------------------------------------------

/// ITA59 (L3, C17): the record file exists (0600) before the first `SetBrightness`.
#[test]
fn test_ita59_l3_record_durable_before_first_write() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    bus.watch(state(&dir).join(KBD_RECORD_FILE_NAME));
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert_eq!(a.backlight_count(), 1);
    assert!(wait_for(Duration::from_secs(2), || !sets(&bus, "kbd_a").is_empty()));
    let first = set_records(&bus, "kbd_a")[0].clone();
    assert!(
        first.watched_exists,
        "the record existed before the first write"
    );
    let meta = fs::symlink_metadata(state(&dir).join(KBD_RECORD_FILE_NAME)).unwrap();
    assert!(meta.file_type().is_file());
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("kbd_a"), i64::from(CAPTURED), i64::from(MAX))]
    );
    let _ = a.deactivate();
}

/// ITA58 (L3): with spurious early wakes, exactly one `SetBrightness` per boundary of the
/// lights strobe table over 3 s (max on, 0 off), and no other write.
#[test]
fn test_ita58_l3_one_write_per_boundary_with_spurious_wakes() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let (outcome, _) = run_virtual(&bus, Pattern::Strobe, false, 3000, |c| {
        c.early_wake_ms = Some(40);
    });
    assert_eq!(outcome, KbdDriverOutcome::Stopped);
    let want: Vec<i32> = boundaries(pattern_steps(Pattern::Strobe, false), 3000)
        .into_iter()
        .map(|(_, on)| level_of(on))
        .collect();
    assert_eq!(
        pattern_steps(Pattern::Strobe, false),
        &LIGHTS_STROBE_STEPS[..]
    );
    assert_eq!(want.len(), 12);
    assert_eq!(sets(&bus, "kbd_a"), want);
}

/// ITA58 (L3): reduced motion and `pulse` follow the 500/500 table.
#[test]
fn test_ita58_l3_reduced_motion_and_pulse_are_500_500() {
    for (pattern, reduced) in [(Pattern::Strobe, true), (Pattern::Pulse, false)] {
        let (_b, bus) = bus_with(one_backlight(), |_| {});
        let _ = run_virtual(&bus, pattern, reduced, 3000, |_| {});
        let want: Vec<i32> = boundaries(&[(true, 500), (false, 500)], 3000)
            .into_iter()
            .map(|(_, on)| level_of(on))
            .collect();
        assert_eq!(sets(&bus, "kbd_a"), want, "{pattern:?} reduced={reduced}");
    }
}

/// ITA58 (L3): `steady` is one write of max, held until the end.
#[test]
fn test_ita58_l3_steady_is_one_write_of_max() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let (outcome, _) = run_virtual(&bus, Pattern::Steady, false, 3000, |_| {});
    assert_eq!(outcome, KbdDriverOutcome::Stopped);
    assert_eq!(sets(&bus, "kbd_a"), vec![MAX]);
}

/// ITA58 (L3): a late wake skips to the current step (no catch-up, transitions only).
#[test]
fn test_ita58_l3_late_wake_skips_to_the_current_step() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let _ = run_virtual(&bus, Pattern::Strobe, false, 3000, |c| {
        // The sleep to the end of step 0 (150) wakes at 400: step 2 (on, 300–450) is
        // current; its level equals the last written one, so nothing is written until 450.
        c.late.lock().unwrap().insert(150, 400);
    });
    let want: Vec<i32> = boundaries(&LIGHTS_STROBE_STEPS, 3000)
        .into_iter()
        .filter(|(t, _)| *t != 150 && *t != 300)
        .map(|(_, on)| level_of(on))
        .collect();
    assert_eq!(want.len(), 10);
    let got = sets(&bus, "kbd_a");
    assert_eq!(got, want);
    assert!(got.windows(2).all(|w| w[0] != w[1]), "transitions only");
}

/// ITA58 (L3): boundaries closer than `KBD_MIN_WRITE_GAP_MS` (an injected 20/20 table) still
/// give write starts at least 100 ms apart, and the backlight still blinks.
#[test]
fn test_ita58_l3_writes_at_least_100_ms_apart() {
    assert_eq!(KBD_MIN_WRITE_GAP_MS, 100);
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let (_, _) = run_real(
        &bus,
        Pattern::Strobe,
        Some(vec![(true, 20), (false, 20)]),
        1200,
    );
    let times: Vec<Instant> = set_records(&bus, "kbd_a").iter().map(|c| c.at).collect();
    assert!(times.len() >= 5, "it blinks: {} writes", times.len());
    assert!(times.len() <= 13, "rate bounded: {} writes", times.len());
    let gaps: Vec<u128> = times
        .windows(2)
        .map(|w| w[1].duration_since(w[0]).as_millis())
        .collect();
    assert!(gaps.iter().all(|g| *g >= 95), "gaps {gaps:?}");
}

// ---------------------------------------------------------------------------------------
// L4 — slow EC
// ---------------------------------------------------------------------------------------

/// ITA58 (L4, F10): `SetBrightness` delayed 350 ms (over `KBD_SLOW_CALL_MS` by 3.5×): after
/// `KBD_SLOW_STREAK` slow writes the strobe switches to the 1 Hz pulse, with one INFO.
/// Measured: in the window 2–6 s after the first write the pulse makes about 8 transitions
/// (a slow strobe would make at most 4).
#[test]
fn test_ita58_l4_slow_writes_switch_strobe_to_pulse() {
    assert_eq!((KBD_SLOW_CALL_MS, KBD_SLOW_STREAK), (100, 3));
    let (_b, bus) = bus_with(one_backlight(), |u| {
        u.delays_ms.insert("SetBrightness".to_owned(), 350);
    });
    let (_, log) = run_real(&bus, Pattern::Strobe, None, 6500);
    assert_eq!(
        log.count_containing(&format!("{INFO_KBD_SLOW_PULSE} 0")),
        1,
        "{:?}",
        log.all()
    );
    let times: Vec<Instant> = set_records(&bus, "kbd_a").iter().map(|c| c.at).collect();
    assert!(!times.is_empty());
    let t0 = times[0];
    let window = times
        .iter()
        .filter(|t| {
            let d = t.duration_since(t0);
            d >= Duration::from_millis(2000) && d < Duration::from_millis(6000)
        })
        .count();
    assert!(window >= 7, "pulse transitions in 4 s: {window}");
}

/// ITA58 (L4): `SetBrightness` delayed 30 ms (3× under the threshold) never downgrades.
#[test]
fn test_ita58_l4_fast_writes_never_downgrade() {
    let (_b, bus) = bus_with(one_backlight(), |u| {
        u.delays_ms.insert("SetBrightness".to_owned(), 30);
    });
    let (_, log) = run_real(&bus, Pattern::Strobe, None, 3000);
    assert_eq!(log.count_containing(INFO_KBD_SLOW_PULSE), 0);
    assert!(sets(&bus, "kbd_a").len() >= 10, "{:?}", sets(&bus, "kbd_a"));
}

/// ITA58 (L4): a pulse backlight is never changed by slow writes.
#[test]
fn test_ita58_l4_pulse_never_changes() {
    let (_b, bus) = bus_with(one_backlight(), |u| {
        u.delays_ms.insert("SetBrightness".to_owned(), 350);
    });
    let (_, log) = run_real(&bus, Pattern::Pulse, None, 2500);
    assert_eq!(log.count_containing(INFO_KBD_SLOW_PULSE), 0);
    assert!(sets(&bus, "kbd_a").len() >= 3);
}

// ---------------------------------------------------------------------------------------
// L5 — errors
// ---------------------------------------------------------------------------------------

/// ITA58 (L5): one injected `GeneralError` → one reconnect (connection count +1) and the
/// same level retried; blinking continues.
#[test]
fn test_ita58_l5_one_error_reconnects_and_retries_the_same_level() {
    let (_b, bus) = bus_with(one_backlight(), |u| {
        u.errors.insert(
            ("SetBrightness".to_owned(), 2),
            "org.freedesktop.UPower.GeneralError".to_owned(),
        );
    });
    let (outcome, _) = run_virtual(&bus, Pattern::Strobe, false, 3000, |_| {});
    assert_eq!(outcome, KbdDriverOutcome::Stopped);
    assert_eq!(bus.connections(), 2, "one reconnect");
    let got = sets(&bus, "kbd_a");
    assert_eq!(got.len(), 13, "12 boundaries + 1 retry: {got:?}");
    assert_eq!(got[1], got[2], "the same level retried");
    assert_eq!(got[1], 0);
}

/// ITA58 (L5): two failures in a row → dropped (INFO with the index), still restored.
#[test]
fn test_ita58_l5_two_errors_drop_the_backlight_which_is_still_restored() {
    let (_b, bus) = bus_with(one_backlight(), |u| {
        for n in [2, 3] {
            u.errors.insert(
                ("SetBrightness".to_owned(), n),
                "org.freedesktop.DBus.Error.Failed".to_owned(),
            );
        }
    });
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert!(wait_for(Duration::from_secs(3), || {
        log.count_containing(&format!("{INFO_KBD_DROPPED} 0")) == 1
    }));
    let report = a.deactivate();
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED), "restored");
    assert_eq!(report.restored, 1);
    assert!(report.record_deleted);
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA58 (L5): `AccessDenied` on the first write → one WARN with the index, dropped; the
/// restore reads the level unchanged and writes nothing.
#[test]
fn test_ita58_l5_access_denied_first_write_is_fail_safe() {
    let (_b, bus) = bus_with(one_backlight(), |u| {
        u.errors.insert(
            ("SetBrightness".to_owned(), 1),
            "org.freedesktop.DBus.Error.AccessDenied".to_owned(),
        );
    });
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert!(wait_for(Duration::from_secs(2), || !sets(&bus, "kbd_a").is_empty()));
    thread::sleep(Duration::from_millis(600));
    let _ = a.deactivate();
    assert_eq!(
        log.count_containing(&format!("{WARN_KBD_NOT_ALLOWED} 0")),
        1
    );
    assert_eq!(sets(&bus, "kbd_a").len(), 1, "only the denied write");
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED));
    assert!(
        !calls_of(&bus, "GetBrightness").is_empty(),
        "the restore read it"
    );
    assert!(
        record_entries(&state(&dir)).is_none(),
        "nothing left to restore"
    );
}

/// ITA58 (L5): a backlight whose `GetBrightness` fails is skipped (INFO with its index) and
/// never written; the other one blinks.
#[test]
fn test_ita58_l5_failed_capture_is_skipped_and_never_written() {
    let (_b, bus) = bus_with(
        vec![
            FakeBacklight::new("kbd_a", MAX, CAPTURED),
            FakeBacklight::new("kbd_b", MAX, CAPTURED),
        ],
        |u| {
            u.path_errors.insert(
                ("kbd_b".to_owned(), "GetBrightness".to_owned()),
                "org.freedesktop.DBus.Error.Failed".to_owned(),
            );
        },
    );
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert_eq!(a.backlight_count(), 1);
    assert!(wait_for(Duration::from_secs(2), || sets(&bus, "kbd_a")
        .len()
        >= 3));
    let _ = a.deactivate();
    assert_eq!(log.count_containing(&format!("{INFO_KBD_SKIPPED} 1")), 1);
    assert!(sets(&bus, "kbd_b").is_empty());
    let entries = record_entries(&state(&dir));
    assert!(
        entries.is_none(),
        "kbd_a restored, kbd_b never recorded: {entries:?}"
    );
}

/// ITA58 (L5): one stalled backlight (2 s per `SetBrightness`) never delays another
/// backlight's writes.
#[test]
fn test_ita58_l5_stalled_backlight_never_delays_another() {
    let (_b, bus) = bus_with(
        vec![
            FakeBacklight::new("kbd_a", MAX, CAPTURED),
            FakeBacklight::new("kbd_b", MAX, CAPTURED),
        ],
        |u| {
            u.path_delays_ms
                .insert(("kbd_b".to_owned(), "SetBrightness".to_owned()), 2000);
        },
    );
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert_eq!(a.backlight_count(), 2);
    thread::sleep(Duration::from_millis(1600));
    let a_writes = sets(&bus, "kbd_a").len();
    let _ = a.deactivate();
    // Strobe over 1.6 s: transitions at 0, 150, 300, 450, 600, 750, 1500.
    assert!(a_writes >= 6, "kbd_a writes {a_writes}");
}

/// ITA58 (L5, F6): the stop flag is checked before the reconnect and the retry: a call that
/// fails after the stop was raised ends the driver without reconnecting.
#[test]
fn test_ita58_l5_stop_checked_before_reconnect_and_retry() {
    let (_b, bus) = bus_with(one_backlight(), |u| {
        u.delays_ms.insert("SetBrightness".to_owned(), 300);
        u.errors.insert(
            ("SetBrightness".to_owned(), 2),
            "org.freedesktop.DBus.Error.Failed".to_owned(),
        );
    });
    let stop = Arc::new(AtomicBool::new(false));
    let log = Arc::new(RecLog::default());
    let spec = driver_spec(&bus, "kbd_a", Pattern::Strobe, false);
    let handle = {
        let (stop, log) = (Arc::clone(&stop), Arc::clone(&log));
        thread::spawn(move || run_kbd_driver(&spec, None, &SystemClock::new(), &stop, log.as_ref()))
    };
    // Write 1 at ~0 ms (returns ~300); write 2 at ~450 ms fails at ~750 ms.
    assert!(wait_for(Duration::from_secs(2), || sets(&bus, "kbd_a")
        .len()
        >= 2));
    thread::sleep(Duration::from_millis(100));
    stop.store(true, Ordering::SeqCst);
    let started = Instant::now();
    let outcome = handle.join().unwrap();
    assert!(started.elapsed() < Duration::from_millis(600));
    assert_eq!(outcome, KbdDriverOutcome::Stopped);
    assert_eq!(bus.connections(), 1, "no reconnect after the stop");
    assert_eq!(sets(&bus, "kbd_a").len(), 2, "no retry after the stop");
}

// ---------------------------------------------------------------------------------------
// L6 — restore
// ---------------------------------------------------------------------------------------

/// ITA59 (L6): expiry restores the captured level (verified) and deletes the record.
#[test]
fn test_ita59_l6_expiry_restores_and_deletes_the_record() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    thread::sleep(Duration::from_millis(700));
    let started = Instant::now();
    let report = a.deactivate();
    assert!(started.elapsed() < Duration::from_millis(DRIVER_JOIN_MS + KBD_RESTORE_DEADLINE_MS));
    assert_eq!(report.restored, 1);
    assert_eq!(report.failed, 0);
    assert!(report.record_deleted);
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED));
    assert_eq!(*sets(&bus, "kbd_a").last().unwrap(), CAPTURED);
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA59 (L6): the stop flag of the service loop restores the keyboard and deletes the
/// record (exit 0).
#[test]
fn test_ita59_l6_loop_stop_restores() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    write_live_signal(&dir);
    let log = Arc::new(RecLog::default());
    let lp = Loop::start(kbd_options(&dir, Some(bus.socket()), KbdMode::Auto), &log);
    assert!(wait_for(Duration::from_secs(4), || sets(&bus, "kbd_a")
        .len()
        >= 3));
    assert_eq!(lp.stop(), 0);
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED));
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA59 (L6): a panicking driver is still restored.
#[test]
fn test_ita59_l6_panicking_driver_is_restored() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let clock: Arc<dyn Clock> = Arc::new(PanicClock {
        inner: SystemClock::new(),
        sleeps: AtomicUsize::new(0),
    });
    let a = KbdActivation::start(&options, clock, dyn_log(&log), OpenRgbLaptop::NotDriven)
        .expect("started");
    assert!(wait_for(Duration::from_secs(2), || !sets(&bus, "kbd_a").is_empty()));
    thread::sleep(Duration::from_millis(500));
    let report = a.deactivate();
    assert_eq!(report.restored, 1);
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED));
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA59 (L6): the restore reads first and writes nothing when the level already equals the
/// captured one (steady at max over a captured max).
#[test]
fn test_ita59_l6_restore_reads_first_and_writes_nothing_when_equal() {
    let (_b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, MAX)], |_| {});
    let dir = common::runtime_dir();
    let mut options = kbd_options(&dir, Some(bus.socket()), KbdMode::On);
    options.kbd.pattern = Some(Pattern::Steady);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert!(wait_for(Duration::from_secs(2), || !sets(&bus, "kbd_a").is_empty()));
    thread::sleep(Duration::from_millis(300));
    let gets_before = calls_of(&bus, "GetBrightness").len();
    let report = a.deactivate();
    assert_eq!(sets(&bus, "kbd_a"), vec![MAX], "the steady write only");
    assert!(
        calls_of(&bus, "GetBrightness").len() > gets_before,
        "the restore read"
    );
    assert_eq!(report.restored, 1);
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA59 (L6): a backlight that answers another level after the set gets one retry, then a
/// WARN with the index, and its entry stays in the record.
#[test]
fn test_ita59_l6_unverified_restore_retries_once_then_keeps_the_entry() {
    let (_b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, 2)], |u| {
        u.level_after_set.insert("kbd_a".to_owned(), 1);
    });
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert!(wait_for(Duration::from_secs(2), || !sets(&bus, "kbd_a").is_empty()));
    let report = a.deactivate();
    let restores = sets(&bus, "kbd_a").into_iter().filter(|l| *l == 2).count();
    assert_eq!(restores, 2, "one set and one retry");
    assert_eq!(
        log.count_containing(&format!("{WARN_KBD_RESTORE_UNVERIFIED} 0")),
        1
    );
    assert_eq!(report.failed, 1);
    assert!(!report.record_deleted);
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("kbd_a"), 2, i64::from(MAX))]
    );
}

// ---------------------------------------------------------------------------------------
// L7 — auto beside the OpenRGB fake server (QK1)
// ---------------------------------------------------------------------------------------

fn loop_options(
    server: &FakeServer,
    dir: &tempfile::TempDir,
    bus: &FakeBus,
    mode: KbdMode,
) -> Options {
    let mut o = common::options(server, dir);
    o.kbd = KbdOptions {
        mode,
        pattern: None,
        bus_socket: Some(bus.socket()),
    };
    o
}

fn laptop_device() -> soos_lights::sdk::codec::Controller {
    let mut c = fixtures::legion(4);
    c.device_type = OPENRGB_TYPE_LAPTOP;
    c
}

/// Runs the loop with a live signal for `ms`, then stops it.
fn live_for(options: Options, dir: &tempfile::TempDir, ms: u64) -> Arc<RecLog> {
    write_live_signal(dir);
    let log = Arc::new(RecLog::default());
    let lp = Loop::start(options, &log);
    thread::sleep(Duration::from_millis(ms));
    assert_eq!(lp.stop(), 0);
    log
}

/// ITA57 (L7, QK1): the driven Legion and Wooting captures (type 5) → the UPower backlight
/// blinks too; both run.
#[test]
fn test_ita57_l7_auto_type5_keyboards_both_blink() {
    let server = FakeServer::start(vec![
        fixtures::capture_legion(),
        fixtures::capture_wooting(),
    ]);
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let _log = live_for(loop_options(&server, &dir, &bus, KbdMode::Auto), &dir, 2500);
    assert!(
        sets(&bus, "kbd_a").len() >= 3,
        "UPower blinks: {:?}",
        sets(&bus, "kbd_a")
    );
    assert!(
        !driver_frames(&server.packets(), 1).is_empty(),
        "the Wooting strobes"
    );
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED), "restored at the stop");
}

/// ITA57 (L7): a driven type-19 device → zero `SetBrightness`, one INFO.
#[test]
fn test_ita57_l7_auto_driven_laptop_suppresses_upower() {
    let server = FakeServer::start(vec![laptop_device()]);
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let log = live_for(loop_options(&server, &dir, &bus, KbdMode::Auto), &dir, 2500);
    assert!(sets(&bus, "kbd_a").is_empty());
    assert_eq!(count(&log, INFO_KBD_LEFT_TO_OPENRGB_LAPTOP), 1);
    assert!(
        !driver_frames(&server.packets(), 0).is_empty(),
        "OpenRGB strobes"
    );
}

/// ITA57 (L7): OpenRGB unreachable → the UPower backlight blinks.
#[test]
fn test_ita57_l7_auto_openrgb_unreachable_blinks() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let _ = live_for(
        kbd_options(&dir, Some(bus.socket()), KbdMode::Auto),
        &dir,
        2000,
    );
    assert!(sets(&bus, "kbd_a").len() >= 3);
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED));
}

/// ITA57 (L7): only mouse and receiver captures → the UPower backlight blinks.
#[test]
fn test_ita57_l7_auto_mouse_and_receiver_only_blinks() {
    let server = FakeServer::start(vec![fixtures::capture_g502(), fixtures::capture_receiver()]);
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let _ = live_for(loop_options(&server, &dir, &bus, KbdMode::Auto), &dir, 2500);
    assert!(sets(&bus, "kbd_a").len() >= 3);
}

/// ITA57 (L7): a type-19 device that is skipped (no LED) does not count.
#[test]
fn test_ita57_l7_auto_skipped_laptop_blinks() {
    let mut skipped = fixtures::receiver();
    skipped.device_type = OPENRGB_TYPE_LAPTOP;
    let server = FakeServer::start(vec![fixtures::wooting(), skipped]);
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let log = live_for(loop_options(&server, &dir, &bus, KbdMode::Auto), &dir, 2500);
    assert!(sets(&bus, "kbd_a").len() >= 3);
    assert_eq!(count(&log, INFO_KBD_LEFT_TO_OPENRGB_LAPTOP), 0);
}

/// ITA57 (L7): `on` beside a driven type-19 device → both run.
#[test]
fn test_ita57_l7_on_with_driven_laptop_both_run() {
    let server = FakeServer::start(vec![laptop_device()]);
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let _ = live_for(loop_options(&server, &dir, &bus, KbdMode::On), &dir, 2500);
    assert!(sets(&bus, "kbd_a").len() >= 3);
    assert!(!driver_frames(&server.packets(), 0).is_empty());
}

/// ITA57 (L7, F5): `off` without a record → the fake bus sees zero connections.
#[test]
fn test_ita57_l7_off_without_record_opens_no_connection() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let _ = live_for(
        kbd_options(&dir, Some(bus.socket()), KbdMode::Off),
        &dir,
        1500,
    );
    assert_eq!(bus.connections(), 0);
}

/// ITA57 (L7, F5): `off` with a record whose backlight shows a blink level (0) → one replay
/// connection and the level replayed; no blink.
#[test]
fn test_ita57_l7_off_with_record_replays_once() {
    let (_b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, 0)], |_| {});
    let dir = common::runtime_dir();
    plant_kbd_record(&state(&dir), now_unix_ms(), &[("kbd_a", 2, MAX)]);
    let log = live_for(
        kbd_options(&dir, Some(bus.socket()), KbdMode::Off),
        &dir,
        2000,
    );
    assert_eq!(bus.connections(), 1, "one replay connection");
    assert_eq!(sets(&bus, "kbd_a"), vec![2], "the replay write only");
    assert_eq!(bus.level("kbd_a"), Some(2));
    assert_eq!(count(&log, &format!("{INFO_KBD_REPLAYED} 0")), 1);
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA57 (L7, F6): a type-19 OpenRGB server that becomes available during a live alarm
/// (the first negotiation times out, the retry succeeds) → the UPower backlight is restored
/// within `DRIVER_JOIN_MS + KBD_RESTORE_DEADLINE_MS + 500 ms` of the retried activation's
/// return (approximated by its first driver packet), with one INFO.
#[test]
fn test_ita57_l7_handover_when_a_laptop_controller_appears() {
    let server = FakeServer::with(
        vec![laptop_device()],
        common::fake_server::Behaviour {
            delay_protocol_reply_ms: HashMap::from([(0, 4000)]),
            ..common::fake_server::Behaviour::default()
        },
    );
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    write_live_signal(&dir);
    let log = Arc::new(RecLog::default());
    let lp = Loop::start(loop_options(&server, &dir, &bus, KbdMode::Auto), &log);
    assert!(
        wait_for(Duration::from_secs(4), || sets(&bus, "kbd_a").len() >= 2),
        "the keyboard blinks while OpenRGB is unavailable"
    );
    assert!(
        wait_for(Duration::from_secs(12), || {
            count(&log, INFO_KBD_LEFT_TO_OPENRGB_LAPTOP) == 1
                && bus.level("kbd_a") == Some(CAPTURED)
        }),
        "handed over: {:?}",
        log.all()
    );
    let driver_start = server
        .packets()
        .iter()
        .filter(|p| p.conn >= 2)
        .map(|p| p.at)
        .min()
        .expect("OpenRGB drivers started");
    let restore = set_records(&bus, "kbd_a")
        .iter()
        .filter(|c| c.arg == Some(CAPTURED))
        .map(|c| c.at)
        .max()
        .expect("restore write");
    let lag = restore.saturating_duration_since(driver_start);
    assert!(
        lag <= Duration::from_millis(DRIVER_JOIN_MS + KBD_RESTORE_DEADLINE_MS + 500),
        "hand-over took {lag:?}"
    );
    let writes = sets(&bus, "kbd_a").len();
    thread::sleep(Duration::from_millis(800));
    assert_eq!(
        sets(&bus, "kbd_a").len(),
        writes,
        "no keyboard write after the hand-over"
    );
    assert_eq!(lp.stop(), 0);
}

// ---------------------------------------------------------------------------------------
// L8 — absent UPower
// ---------------------------------------------------------------------------------------

fn assert_one_info_and_openrgb_strobes(
    options: Options,
    dir: &tempfile::TempDir,
    server: &FakeServer,
) -> Arc<RecLog> {
    let log = live_for(options, dir, 2500);
    let infos = count(&log, INFO_UPOWER_UNAVAILABLE) + count(&log, INFO_NO_KBD_BACKLIGHT);
    assert_eq!(infos, 1, "one INFO: {:?}", kbd_lines(&log));
    assert!(
        !driver_frames(&server.packets(), 0).is_empty(),
        "OpenRGB strobes as usual"
    );
    log
}

/// ITA57 (L8): no bus socket → one INFO, no retry during the live period, OpenRGB strobes.
#[test]
fn test_ita57_l8_no_socket_changes_nothing_else() {
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let dir = common::runtime_dir();
    let mut o = common::options(&server, &dir);
    o.kbd.bus_socket = Some(dir.path().join("no-bus-here"));
    let _ = assert_one_info_and_openrgb_strobes(o, &dir, &server);
}

/// ITA57 (L8): `ServiceUnknown` → one INFO, one connection (no retry), OpenRGB strobes.
#[test]
fn test_ita57_l8_service_unknown_changes_nothing_else() {
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let (_b, bus) = bus_with(Vec::new(), |u| u.present = false);
    let dir = common::runtime_dir();
    let log = assert_one_info_and_openrgb_strobes(
        loop_options(&server, &dir, &bus, KbdMode::Auto),
        &dir,
        &server,
    );
    assert_eq!(count(&log, INFO_UPOWER_UNAVAILABLE), 1);
    assert_eq!(bus.connections(), 1, "no retry");
}

/// ITA57 (L8, E-K1): an empty enumeration (the owner's host) → one INFO `no keyboard
/// backlight`, one connection, no record, OpenRGB strobes.
#[test]
fn test_ita57_l8_no_backlight_changes_nothing_else() {
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let (_b, bus) = bus_with(Vec::new(), |_| {});
    let dir = common::runtime_dir();
    let log = assert_one_info_and_openrgb_strobes(
        loop_options(&server, &dir, &bus, KbdMode::Auto),
        &dir,
        &server,
    );
    assert_eq!(count(&log, INFO_NO_KBD_BACKLIGHT), 1);
    assert_eq!(bus.connections(), 1, "no retry");
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA57 (L8, F7): a bus that delays every reply 3 s → `KbdActivation::start` returns within
/// `KBD_START_DEADLINE_MS` + 200 ms.
#[test]
fn test_ita57_l8_start_is_bounded() {
    assert_eq!(KBD_START_DEADLINE_MS, 2000);
    let (_b, bus) = bus_with(one_backlight(), |u| {
        for m in [
            "Hello",
            "EnumerateKbdBacklights",
            "GetMaxBrightness",
            "GetBrightness",
            "SetBrightness",
        ] {
            u.delays_ms.insert(m.to_owned(), 3000);
        }
    });
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let started = Instant::now();
    let a = start(&options, &log, OpenRgbLaptop::NotDriven);
    let elapsed = started.elapsed();
    assert!(
        elapsed <= Duration::from_millis(KBD_START_DEADLINE_MS + 200),
        "{elapsed:?}"
    );
    assert!(bus.connections() >= 1, "it tried");
    assert!(sets(&bus, "kbd_a").is_empty());
    if let Some(a) = a {
        let _ = a.deactivate();
    }
}

// ---------------------------------------------------------------------------------------
// L9 — record
// ---------------------------------------------------------------------------------------

fn entry(suffix: &str, level: i32, max: i32) -> KbdRecordEntry {
    KbdRecordEntry {
        path: path_of(suffix),
        level,
        max,
    }
}

fn record(entries: Vec<KbdRecordEntry>) -> KbdRecord {
    KbdRecord {
        v: KBD_RECORD_VERSION,
        written_unix_ms: 1_700_000_000_000,
        backlights: entries,
    }
}

/// ITA59 (L9): the codec round-trips; constants.
#[test]
fn test_ita59_l9_record_round_trip() {
    assert_eq!(KBD_RECORD_FILE_NAME, "lights-kbd.json");
    assert_eq!(KBD_RECORD_VERSION, 1);
    assert_eq!(MAX_KBD_RECORD_BYTES, 16 * 1024);
    assert_eq!(KBD_RECORD_MAX_AGE_S, 7 * 24 * 3600);
    let r = record(vec![entry("kbd_a", 1, 3), entry("", 0, 255)]);
    let bytes = encode_kbd_record(&r).unwrap();
    assert_eq!(parse_kbd_record(&bytes), Ok(r));
}

/// ITA59 (L9): bounds: 8 entries accepted, 9 refused; duplicate paths, invalid paths, levels
/// and maxima out of range, another version, an unknown field and 16 KiB + 1 refused.
#[test]
fn test_ita59_l9_record_bounds() {
    let eight: Vec<KbdRecordEntry> = (0..8).map(|k| entry(&format!("k{k}"), 0, 1)).collect();
    assert!(parse_kbd_record(&encode_kbd_record(&record(eight.clone())).unwrap()).is_ok());
    let mut nine = eight;
    nine.push(entry("k8", 0, 1));
    assert!(encode_kbd_record(&record(nine.clone())).is_err());
    let nine_json = serde_json::to_vec(&record(nine)).unwrap();
    assert!(parse_kbd_record(&nine_json).is_err(), "9 entries");
    for (case, r) in [
        (
            "duplicate",
            record(vec![entry("a", 0, 1), entry("a", 1, 1)]),
        ),
        (
            "bad path",
            record(vec![KbdRecordEntry {
                path: "/org/freedesktop/UPower/devices/x".to_owned(),
                level: 0,
                max: 1,
            }]),
        ),
        (
            "traversal",
            record(vec![KbdRecordEntry {
                path: format!("{KBD_PATH_PREFIX}/../x"),
                level: 0,
                max: 1,
            }]),
        ),
        ("level > max", record(vec![entry("a", 4, 3)])),
        ("level < 0", record(vec![entry("a", -1, 3)])),
        ("max 0", record(vec![entry("a", 0, 0)])),
        ("max > MAX_LEVEL", record(vec![entry("a", 0, 65_536)])),
        (
            "version",
            KbdRecord {
                v: 2,
                ..record(vec![entry("a", 0, 1)])
            },
        ),
    ] {
        let json = serde_json::to_vec(&r).unwrap();
        assert!(parse_kbd_record(&json).is_err(), "{case}");
        assert!(encode_kbd_record(&r).is_err(), "{case} (encode)");
    }
    let unknown = br#"{"v":1,"written_unix_ms":1,"backlights":[],"extra":1}"#;
    assert!(parse_kbd_record(unknown).is_err(), "unknown field");
    let unknown_entry = format!(
        r#"{{"v":1,"written_unix_ms":1,"backlights":[{{"path":"{}","level":0,"max":1,"x":0}}]}}"#,
        path_of("a")
    );
    assert!(
        parse_kbd_record(unknown_entry.as_bytes()).is_err(),
        "unknown entry field"
    );
    let mut big = br#"{"v":1,"written_unix_ms":1,"backlights":[]}"#.to_vec();
    big.resize(usize::try_from(MAX_KBD_RECORD_BYTES).unwrap() + 1, b' ');
    assert!(parse_kbd_record(&big).is_err(), "16 KiB + 1");
}

/// ITA59 (L9): written 0600 in the state directory and read back.
#[test]
fn test_ita59_l9_record_file_round_trip_0600() {
    let dir = common::runtime_dir();
    let st = state(&dir);
    fs::create_dir(&st).unwrap();
    fs::set_permissions(&st, fs::Permissions::from_mode(0o700)).unwrap();
    let r = record(vec![entry("kbd_a", 1, 3)]);
    write_kbd_record(&st, uid(), &r).unwrap();
    let meta = fs::symlink_metadata(st.join(KBD_RECORD_FILE_NAME)).unwrap();
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert_eq!(read_kbd_record(&st, uid()), Ok(Some(r)));
}

/// ITA59 (L9): a symbolic link, a 0644 file and another owner's file are refused, never
/// followed.
#[test]
fn test_ita59_l9_record_link_mode_and_owner_refused() {
    let dir = common::runtime_dir();
    let st = state(&dir);
    plant_kbd_record(&st, 1, &[("kbd_a", 1, 3)]);
    assert_eq!(
        read_kbd_record(&st, uid() + 1),
        Err(RecordError::WrongOwner)
    );
    fs::set_permissions(
        st.join(KBD_RECORD_FILE_NAME),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    assert_eq!(read_kbd_record(&st, uid()), Err(RecordError::InsecureMode));
    let target = dir.path().join("target.json");
    fs::rename(st.join(KBD_RECORD_FILE_NAME), &target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(&target, st.join(KBD_RECORD_FILE_NAME)).unwrap();
    assert_eq!(read_kbd_record(&st, uid()), Err(RecordError::NotRegular));
}

/// ITA59 (L9): a symlinked record is refused by the replay with a WARN, never followed (the
/// target is unchanged, nothing is written to the bus).
#[test]
fn test_ita59_l9_replay_refuses_a_symlinked_record() {
    let (_b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, 0)], |_| {});
    let dir = common::runtime_dir();
    let st = state(&dir);
    plant_kbd_record(&st, now_unix_ms(), &[("kbd_a", 2, MAX)]);
    let target = dir.path().join("target.json");
    fs::rename(st.join(KBD_RECORD_FILE_NAME), &target).unwrap();
    std::os::unix::fs::symlink(&target, st.join(KBD_RECORD_FILE_NAME)).unwrap();
    let before = fs::read(&target).unwrap();
    let log = Arc::new(RecLog::default());
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let _ = recover_kbd_record(
        &options,
        now_unix_ms(),
        log.as_ref(),
        &mut KbdReplayState::default(),
    );
    assert!(!log.warns().is_empty(), "a WARN");
    assert!(sets(&bus, "kbd_a").is_empty());
    assert_eq!(
        fs::read(&target).unwrap(),
        before,
        "the target is untouched"
    );
}

/// Replays a record of `entries` against a fake bus of `backlights`.
fn replay(
    backlights: Vec<FakeBacklight>,
    entries: &[(&str, i32, i32)],
    written: u64,
    tune: impl FnOnce(&mut FakeUpower),
) -> (
    KbdRecovery,
    FakeBus,
    tempfile::TempDir,
    tempfile::TempDir,
    Arc<RecLog>,
) {
    let (b, bus) = bus_with(backlights, tune);
    let dir = common::runtime_dir();
    plant_kbd_record(&state(&dir), written, entries);
    let log = Arc::new(RecLog::default());
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let outcome = recover_kbd_record(
        &options,
        now_unix_ms(),
        log.as_ref(),
        &mut KbdReplayState::default(),
    );
    (outcome, bus, dir, b, log)
}

/// ITA59 (L9, §5.5 replay table): current level equal to the entry → dropped, no write.
#[test]
fn test_ita59_l9_replay_equal_drops_without_write() {
    let (outcome, bus, dir, _b, _) = replay(
        one_backlight(),
        &[("kbd_a", CAPTURED, MAX)],
        now_unix_ms(),
        |_| {},
    );
    assert_eq!(outcome, KbdRecovery::Done);
    assert!(sets(&bus, "kbd_a").is_empty());
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA59 (L9): current level 0 or max (a blink level) → written, verified, dropped, INFO.
#[test]
fn test_ita59_l9_replay_blink_level_writes_and_drops() {
    for current in [0, MAX] {
        let (outcome, bus, dir, _b, log) = replay(
            vec![FakeBacklight::new("kbd_a", MAX, current)],
            &[("kbd_a", 2, MAX)],
            now_unix_ms(),
            |_| {},
        );
        assert_eq!(outcome, KbdRecovery::Done, "current {current}");
        assert_eq!(sets(&bus, "kbd_a"), vec![2]);
        assert_eq!(bus.level("kbd_a"), Some(2));
        assert_eq!(count(&log, &format!("{INFO_KBD_REPLAYED} 0")), 1);
        assert!(record_entries(&state(&dir)).is_none());
    }
}

/// ITA59 (L9): any other level (the user set it since) → dropped, no write.
#[test]
fn test_ita59_l9_replay_user_level_drops_without_write() {
    let (outcome, bus, dir, _b, _) = replay(
        vec![FakeBacklight::new("kbd_a", 5, 3)],
        &[("kbd_a", 2, 5)],
        now_unix_ms(),
        |_| {},
    );
    assert_eq!(outcome, KbdRecovery::Done);
    assert!(sets(&bus, "kbd_a").is_empty());
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA59 (L9): the backlight's max differs from the entry → dropped, no write.
#[test]
fn test_ita59_l9_replay_max_changed_drops_without_write() {
    let (outcome, bus, dir, _b, _) = replay(
        vec![FakeBacklight::new("kbd_a", 7, 0)],
        &[("kbd_a", 2, MAX)],
        now_unix_ms(),
        |_| {},
    );
    assert_eq!(outcome, KbdRecovery::Done);
    assert!(sets(&bus, "kbd_a").is_empty());
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA59 (L9): an absent path is kept, the others handled; UPower down keeps everything.
#[test]
fn test_ita59_l9_replay_absent_path_or_upower_down_keeps() {
    let (outcome, bus, dir, _b, _) = replay(
        vec![FakeBacklight::new("kbd_a", MAX, 0)],
        &[("kbd_a", 2, MAX), ("gone", 1, 9)],
        now_unix_ms(),
        |_| {},
    );
    assert_eq!(outcome, KbdRecovery::Kept);
    assert_eq!(sets(&bus, "kbd_a"), vec![2]);
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("gone"), 1, 9)]
    );

    let (outcome, bus, dir, _b, _) = replay(
        vec![FakeBacklight::new("kbd_a", MAX, 0)],
        &[("kbd_a", 2, MAX)],
        now_unix_ms(),
        |u| u.present = false,
    );
    assert_eq!(outcome, KbdRecovery::Kept);
    assert!(sets(&bus, "kbd_a").is_empty());
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("kbd_a"), 2, i64::from(MAX))]
    );
}

/// ITA59 (L9): a record older than seven days (by 1 ms) is deleted with a WARN, unreplayed.
#[test]
fn test_ita59_l9_replay_older_than_seven_days_dropped() {
    let now = now_unix_ms();
    let (outcome, bus, dir, _b, log) = replay(
        vec![FakeBacklight::new("kbd_a", MAX, 0)],
        &[("kbd_a", 2, MAX)],
        now - KBD_RECORD_MAX_AGE_S * 1000 - 1 - 2000,
        |_| {},
    );
    assert_eq!(outcome, KbdRecovery::Dropped);
    assert!(sets(&bus, "kbd_a").is_empty());
    assert_eq!(count(&log, WARN_KBD_RECORD_DROPPED), 1);
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA59 (L9): an unparsable record is deleted with a WARN.
#[test]
fn test_ita59_l9_replay_unparsable_record_dropped() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let st = state(&dir);
    plant_kbd_record(&st, now_unix_ms(), &[]);
    fs::write(st.join(KBD_RECORD_FILE_NAME), b"{not json").unwrap();
    let log = Arc::new(RecLog::default());
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let outcome = recover_kbd_record(
        &options,
        now_unix_ms(),
        log.as_ref(),
        &mut KbdReplayState::default(),
    );
    assert_eq!(outcome, KbdRecovery::Dropped);
    assert_eq!(count(&log, WARN_KBD_RECORD_DROPPED), 1);
    assert!(!st.join(KBD_RECORD_FILE_NAME).exists());
}

/// ITA59 (L9, F3): carry at activation: record level 2, the backlight reads 0 (or max) → the
/// new record still says 2 and the restore writes 2.
#[test]
fn test_ita59_l9_carry_from_a_blink_level() {
    for current in [0, MAX] {
        let (_b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, current)], |_| {});
        let dir = common::runtime_dir();
        plant_kbd_record(&state(&dir), now_unix_ms() - DAY_MS, &[("kbd_a", 2, MAX)]);
        let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
        let log = Arc::new(RecLog::default());
        let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
        assert_eq!(
            record_entries(&state(&dir)).unwrap(),
            vec![(path_of("kbd_a"), 2, i64::from(MAX))],
            "current {current}"
        );
        thread::sleep(Duration::from_millis(400));
        let _ = a.deactivate();
        assert_eq!(bus.level("kbd_a"), Some(2));
        assert_eq!(*sets(&bus, "kbd_a").last().unwrap(), 2);
    }
}

/// ITA59 (L9, F3): record level 2, the backlight reads 1 (a user level) → no carry: the
/// record says 1, 2 is never written, the restore brings 1 back.
#[test]
fn test_ita59_l9_no_carry_from_a_user_level() {
    let (_b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, 1)], |_| {});
    let dir = common::runtime_dir();
    plant_kbd_record(&state(&dir), now_unix_ms() - DAY_MS, &[("kbd_a", 2, MAX)]);
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("kbd_a"), 1, i64::from(MAX))]
    );
    thread::sleep(Duration::from_millis(400));
    let _ = a.deactivate();
    assert!(!sets(&bus, "kbd_a").contains(&2));
    assert_eq!(bus.level("kbd_a"), Some(1));
}

/// ITA59 (L9, F3): a record older than seven days is not carried.
#[test]
fn test_ita59_l9_no_carry_older_than_seven_days() {
    let (_b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, 0)], |_| {});
    let dir = common::runtime_dir();
    plant_kbd_record(
        &state(&dir),
        now_unix_ms() - 8 * DAY_MS,
        &[("kbd_a", 2, MAX)],
    );
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("kbd_a"), 0, i64::from(MAX))]
    );
    thread::sleep(Duration::from_millis(400));
    let _ = a.deactivate();
    assert!(!sets(&bus, "kbd_a").contains(&2));
    assert_eq!(bus.level("kbd_a"), Some(0));
}

/// ITA59 (L9, F3): a matched entry whose `max` differs is not carried.
#[test]
fn test_ita59_l9_no_carry_when_max_differs() {
    let (_b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, 0)], |_| {});
    let dir = common::runtime_dir();
    plant_kbd_record(&state(&dir), now_unix_ms(), &[("kbd_a", 2, 9)]);
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("kbd_a"), 0, i64::from(MAX))]
    );
    let _ = a.deactivate();
}

/// ITA59 (L9, F3): an entry whose path is not listed in this activation survives the
/// activation and the restore unchanged.
#[test]
fn test_ita59_l9_unlisted_entry_survives() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    plant_kbd_record(&state(&dir), now_unix_ms() - DAY_MS, &[("gone", 5, 9)]);
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    let during = record_entries(&state(&dir)).unwrap();
    assert!(during.contains(&(path_of("gone"), 5, 9)), "{during:?}");
    assert!(during.contains(&(path_of("kbd_a"), i64::from(CAPTURED), i64::from(MAX))));
    thread::sleep(Duration::from_millis(300));
    let report = a.deactivate();
    assert!(!report.record_deleted);
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("gone"), 5, 9)]
    );
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED));
}

/// ITA59 (L9, F8): `Denied` at the restore keeps the entry, with one WARN.
#[test]
fn test_ita59_l9_denied_at_restore_keeps_the_entry() {
    let (_b, bus) = bus_with(one_backlight(), |u| {
        u.errors.insert(
            ("SetBrightness".to_owned(), 2),
            "org.freedesktop.DBus.Error.AccessDenied".to_owned(),
        );
    });
    let dir = common::runtime_dir();
    let mut options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    options.kbd.pattern = Some(Pattern::Steady);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven).expect("started");
    assert!(wait_for(Duration::from_secs(2), || sets(&bus, "kbd_a") == vec![MAX]));
    let report = a.deactivate();
    assert_eq!(
        log.count_containing(WARN_KBD_NOT_ALLOWED),
        1,
        "{:?}",
        log.all()
    );
    assert_eq!(report.failed, 1);
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("kbd_a"), i64::from(CAPTURED), i64::from(MAX))]
    );
}

/// ITA59 (L9, F8): `Denied` at the replay keeps the entry, with one WARN per service run
/// (not per back-off tick).
#[test]
fn test_ita59_l9_denied_at_replay_one_warn_per_run() {
    let (_b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, 0)], |u| {
        u.path_errors.insert(
            ("kbd_a".to_owned(), "SetBrightness".to_owned()),
            "org.freedesktop.DBus.Error.AccessDenied".to_owned(),
        );
    });
    let dir = common::runtime_dir();
    plant_kbd_record(&state(&dir), now_unix_ms(), &[("kbd_a", 2, MAX)]);
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Auto);
    let log = Arc::new(RecLog::default());
    let mut run_state = KbdReplayState::default();
    for _ in 0..3 {
        assert_eq!(
            recover_kbd_record(&options, now_unix_ms(), log.as_ref(), &mut run_state),
            KbdRecovery::Kept
        );
    }
    assert_eq!(log.count_containing(WARN_KBD_NOT_ALLOWED), 1);
    assert_eq!(sets(&bus, "kbd_a").len(), 3, "one attempt per replay");
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("kbd_a"), 2, i64::from(MAX))]
    );
}

/// ITA59 (L9, C17): `state_dir = None` → WARN, nothing blinks, zero `SetBrightness`.
#[test]
fn test_ita59_l9_no_state_dir_no_blink() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let mut options = kbd_options(&dir, Some(bus.socket()), KbdMode::On);
    options.state_dir = None;
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven);
    thread::sleep(Duration::from_millis(400));
    assert!(a.is_none());
    assert_eq!(count(&log, WARN_KBD_RECORD_NOT_WRITTEN), 1);
    assert!(sets(&bus, "kbd_a").is_empty());
}

/// ITA59 (L9, C17): an unusable state directory (a file) → WARN, zero `SetBrightness`.
#[test]
fn test_ita59_l9_unusable_state_dir_no_blink() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    fs::write(state(&dir), b"not a directory").unwrap();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::On);
    let log = Arc::new(RecLog::default());
    let a = start(&options, &log, OpenRgbLaptop::NotDriven);
    thread::sleep(Duration::from_millis(400));
    assert!(a.is_none());
    assert_eq!(count(&log, WARN_KBD_RECORD_NOT_WRITTEN), 1);
    assert!(sets(&bus, "kbd_a").is_empty());
}

// ---------------------------------------------------------------------------------------
// L10 — isolation
// ---------------------------------------------------------------------------------------

/// ITA61 (L10, F5): `Off` without a record opens no connection (start and replay).
#[test]
fn test_ita61_l10_off_without_record_opens_no_connection() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Off);
    let log = Arc::new(RecLog::default());
    assert!(start(&options, &log, OpenRgbLaptop::NotDriven).is_none());
    assert_eq!(
        recover_kbd_record(
            &options,
            now_unix_ms(),
            log.as_ref(),
            &mut KbdReplayState::default()
        ),
        KbdRecovery::NoRecord
    );
    thread::sleep(Duration::from_millis(100));
    assert_eq!(bus.connections(), 0);
}

/// ITA61 (L10): `bus_socket: None` disables the keyboard path even in mode `on` and with a
/// record present.
#[test]
fn test_ita61_l10_no_bus_socket_disables_everything() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    plant_kbd_record(&state(&dir), now_unix_ms(), &[("kbd_a", 2, MAX)]);
    let options = kbd_options(&dir, None, KbdMode::On);
    let log = Arc::new(RecLog::default());
    assert!(start(&options, &log, OpenRgbLaptop::NotDriven).is_none());
    let _ = recover_kbd_record(
        &options,
        now_unix_ms(),
        log.as_ref(),
        &mut KbdReplayState::default(),
    );
    thread::sleep(Duration::from_millis(100));
    assert_eq!(bus.connections(), 0);
    assert!(
        record_entries(&state(&dir)).is_some(),
        "the record is left for later"
    );
}

// ---------------------------------------------------------------------------------------
// L11 — probe
// ---------------------------------------------------------------------------------------

fn client(bus: &FakeBus) -> UPowerKbd {
    UPowerKbd::connect(&bus.socket(), uid(), Duration::from_millis(500)).expect("connected")
}

/// ITA60 (L11): zero backlights → the count line only, exit 0.
#[test]
fn test_ita60_l11_probe_lines_zero_backlights() {
    let (_b, bus) = bus_with(Vec::new(), |_| {});
    let (lines, code) = probe_lines(&mut client(&bus), KbdMode::Auto, OpenRgbLaptop::NotDriven);
    assert_eq!(lines, vec!["upower keyboard backlights: 0".to_owned()]);
    assert_eq!(code, 0);
}

/// ITA60 (L11): two backlights → the fixed lines with the LED name element only; nothing
/// written.
#[test]
fn test_ita60_l11_probe_lines_two_backlights() {
    let (_b, bus) = bus_with(
        vec![
            FakeBacklight::new("kbd_a", 3, 1),
            FakeBacklight::new("kbd_b", 255, 0),
        ],
        |_| {},
    );
    let (lines, code) = probe_lines(&mut client(&bus), KbdMode::Auto, OpenRgbLaptop::NotDriven);
    assert_eq!(
        lines,
        vec![
            "upower keyboard backlights: 2".to_owned(),
            "kbd 0: max 3, level 1 (kbd_a)".to_owned(),
            PROBE_LINE_BLINKS.to_owned(),
            "kbd 1: max 255, level 0 (kbd_b)".to_owned(),
            PROBE_LINE_BLINKS.to_owned(),
        ]
    );
    assert_eq!(code, 0);
    assert!(calls_of(&bus, "SetBrightness").is_empty(), "writes nothing");
}

/// ITA60 (L11): UPower unavailable → one line, exit 1.
#[test]
fn test_ita60_l11_probe_lines_upower_unavailable() {
    let (_b, bus) = bus_with(Vec::new(), |u| u.present = false);
    let (lines, code) = probe_lines(&mut client(&bus), KbdMode::Auto, OpenRgbLaptop::NotDriven);
    assert_eq!(lines, vec![PROBE_UPOWER_UNAVAILABLE.to_owned()]);
    assert_eq!(code, 1);
}

/// ITA60 (L11, QK1): a type-5 OpenRGB device gives "blinks", a type-19 one "left to
/// OpenRGB"; mode `off` gives "disabled"; `on` blinks beside a laptop.
#[test]
fn test_ita60_l11_probe_behaviour_lines() {
    let verdict = |types: &[i32]| {
        if drives_laptop(types) {
            OpenRgbLaptop::Driven
        } else {
            OpenRgbLaptop::NotDriven
        }
    };
    for (mode, types, want) in [
        (KbdMode::Auto, &[5][..], PROBE_LINE_BLINKS),
        (KbdMode::Auto, &[19][..], PROBE_LINE_LEFT_TO_OPENRGB),
        (KbdMode::Auto, &[][..], PROBE_LINE_BLINKS),
        (KbdMode::On, &[19][..], PROBE_LINE_BLINKS),
        (KbdMode::Off, &[5][..], PROBE_LINE_DISABLED),
        (KbdMode::Off, &[][..], PROBE_LINE_DISABLED),
    ] {
        let (_b, bus) = bus_with(one_backlight(), |_| {});
        let (lines, code) = probe_lines(&mut client(&bus), mode, verdict(types));
        assert_eq!(code, 0);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[2], want, "{mode:?} {types:?}");
    }
}

/// ITA60 (L11): `flash_one` blinks the backlight and restores its level; the record is gone.
#[test]
fn test_ita60_l11_flash_one_restores_the_level() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Off);
    let log = Arc::new(RecLog::default());
    let stop = AtomicBool::new(false);
    let report = flash_one(
        &mut client(&bus),
        &options,
        &SystemClock::new(),
        log.as_ref(),
        0,
        Some(Pattern::Strobe),
        700,
        &stop,
    )
    .unwrap();
    assert_eq!(report.restored, 1);
    assert!(report.record_deleted);
    let got = sets(&bus, "kbd_a");
    assert!(
        got.contains(&MAX) && got.contains(&0),
        "it blinked: {got:?}"
    );
    assert_eq!(*got.last().unwrap(), CAPTURED);
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED));
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA60 (L11, candid review of Part 5): `flash_one` restores over a fresh connection, as the
/// service does (C22), never over the listing connection the probe opened before the blink: a
/// listing connection closed by the bus before the restore still gives a verified restore.
#[test]
fn test_ita60_l11_flash_one_restores_over_a_fresh_connection() {
    // Every connection is closed at its fifth call: the listing connection made four (Hello,
    // the enumeration, the two reads), so a restore on it would fail.
    let (_b, bus) = bus_with(one_backlight(), |u| u.close_after = Some(5));
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Off);
    let log = Arc::new(RecLog::default());
    let stop = AtomicBool::new(false);
    let mut listing = client(&bus);
    let report = flash_one(
        &mut listing,
        &options,
        &SystemClock::new(),
        log.as_ref(),
        0,
        Some(Pattern::Steady),
        300,
        &stop,
    )
    .unwrap();
    assert_eq!(report.restored, 1, "{:?}", log.all());
    assert!(report.record_deleted);
    assert_eq!(bus.level("kbd_a"), Some(CAPTURED));
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA60 (L11): an index past the listing → `BadIndex`, nothing written, no record.
#[test]
fn test_ita60_l11_flash_one_bad_index_writes_nothing() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Off);
    let log = Arc::new(RecLog::default());
    let got = flash_one(
        &mut client(&bus),
        &options,
        &SystemClock::new(),
        log.as_ref(),
        1,
        None,
        500,
        &AtomicBool::new(false),
    );
    assert_eq!(got, Err(FlashError::BadIndex));
    assert!(sets(&bus, "kbd_a").is_empty());
    assert!(record_entries(&state(&dir)).is_none());
}

/// ITA60 (L11): an existing record → `RecordPresent`, nothing read or written.
#[test]
fn test_ita60_l11_flash_one_record_present_refused() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    plant_kbd_record(&state(&dir), now_unix_ms(), &[("kbd_a", 2, MAX)]);
    let options = kbd_options(&dir, Some(bus.socket()), KbdMode::Off);
    let log = Arc::new(RecLog::default());
    let got = flash_one(
        &mut client(&bus),
        &options,
        &SystemClock::new(),
        log.as_ref(),
        0,
        None,
        500,
        &AtomicBool::new(false),
    );
    assert_eq!(got, Err(FlashError::RecordPresent));
    let members: Vec<String> = bus.calls().into_iter().map(|c| c.member).collect();
    assert_eq!(
        members,
        vec!["Hello".to_owned()],
        "nothing after the connect"
    );
    assert_eq!(
        record_entries(&state(&dir)).unwrap(),
        vec![(path_of("kbd_a"), 2, i64::from(MAX))]
    );
}

fn kbd_flash(e: &Env, extra: &[&str]) -> Output {
    let mut a = vec!["probe", "kbd-flash"];
    a.extend_from_slice(extra);
    output_within(binary(e, &a), Duration::from_secs(10)).expect("kbd-flash exits")
}

/// ITA60 (L11, F11): `kbd-flash` without `--kbd`, with `--seconds 0` or `601` → 78 before
/// any bus connection.
#[test]
fn test_ita60_l11_kbd_flash_argument_errors_exit_78() {
    let e = env();
    for extra in [
        &[][..],
        &["--seconds", "5"],
        &["--kbd", "0", "--seconds", "0"],
        &["--kbd", "0", "--seconds", "601"],
        &["--kbd", "x"],
        &["--kbd", "0", "--pattern", "blink"],
    ] {
        let out = kbd_flash(&e, extra);
        assert_eq!(out.status.code(), Some(EXIT_CONFIG), "{extra:?}");
    }
}

/// ITA60 (L11, F11): `kbd-flash` with a `lights-kbd.json` present → 78 with the fixed WARN,
/// checked before any bus connection.
#[test]
fn test_ita60_l11_kbd_flash_record_present_exits_78() {
    let e = env();
    plant_kbd_record(
        &e.state.path().join("soos"),
        now_unix_ms(),
        &[("kbd_a", 2, MAX)],
    );
    let out = kbd_flash(&e, &["--kbd", "0", "--seconds", "1"]);
    assert_eq!(out.status.code(), Some(EXIT_CONFIG));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains(WARN_KBD_RECORD_PRESENT), "{stderr}");
}

// ---------------------------------------------------------------------------------------
// L12 — signal
// ---------------------------------------------------------------------------------------

/// ITA59 (L12): a heartbeat never restarts the keyboard blink: no new connection, no new
/// record write (same inode), no extra start.
#[test]
fn test_ita59_l12_heartbeat_never_restarts_the_blink() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    write_live_signal(&dir);
    let log = Arc::new(RecLog::default());
    let lp = Loop::start(kbd_options(&dir, Some(bus.socket()), KbdMode::Auto), &log);
    assert!(wait_for(Duration::from_secs(4), || sets(&bus, "kbd_a")
        .len()
        >= 2));
    let record_file = state(&dir).join(KBD_RECORD_FILE_NAME);
    let inode = fs::metadata(&record_file).unwrap().ino();
    let connections = bus.connections();
    let enumerations = calls_of(&bus, "EnumerateKbdBacklights").len();
    for _ in 0..4 {
        thread::sleep(Duration::from_millis(300));
        write_live_signal(&dir);
    }
    thread::sleep(Duration::from_millis(400));
    assert_eq!(
        fs::metadata(&record_file).unwrap().ino(),
        inode,
        "no new record write"
    );
    assert_eq!(bus.connections(), connections, "no new connection");
    assert_eq!(calls_of(&bus, "EnumerateKbdBacklights").len(), enumerations);
    assert_eq!(lp.stop(), 0);
}

/// ITA59 (L12): a forged long `until` stops within 35 s of `refreshed` (here: refreshed 33 s
/// ago, until in an hour → stale in about 2 s), and the keyboard is restored.
#[test]
fn test_ita59_l12_forged_until_stops_at_staleness() {
    let (_b, bus) = bus_with(one_backlight(), |_| {});
    let dir = common::runtime_dir();
    let now = now_unix_ms();
    let mut signal = AlarmSignal::flashing(now - 33_000, now - 33_000);
    signal.until_unix_ms = now + 3_600_000;
    write_signal(&dir, &signal);
    let log = Arc::new(RecLog::default());
    let lp = Loop::start(kbd_options(&dir, Some(bus.socket()), KbdMode::Auto), &log);
    assert!(wait_for(Duration::from_secs(2), || !sets(&bus, "kbd_a").is_empty()));
    assert!(
        wait_for(
            Duration::from_millis(2000 + DRIVER_JOIN_MS + KBD_RESTORE_DEADLINE_MS + 1000),
            || { bus.level("kbd_a") == Some(CAPTURED) && record_entries(&state(&dir)).is_none() }
        ),
        "restored after the staleness bound"
    );
    let writes = sets(&bus, "kbd_a").len();
    thread::sleep(Duration::from_millis(600));
    assert_eq!(
        sets(&bus, "kbd_a").len(),
        writes,
        "no blink after the bound"
    );
    assert_eq!(lp.stop(), 0);
}

// ---------------------------------------------------------------------------------------
// Part 6 — K8: the keyboard record replay beside an OpenRGB activation (GitHub #743 §6.5,
// R6-2, matrix ITA63)
// ---------------------------------------------------------------------------------------

/// A loop with a keyboard record (`kbd_a` level 2) whose backlight reads 0 and UPower absent
/// at start (the startup replay is kept), a live signal, and `served` on the OpenRGB fake;
/// UPower comes back once OpenRGB flashes device 0.
fn k8_loop(
    served: soos_lights::sdk::codec::Controller,
    mode: KbdMode,
) -> (
    FakeServer,
    FakeBus,
    tempfile::TempDir,
    tempfile::TempDir,
    Arc<RecLog>,
    Loop,
    Instant,
) {
    let server = FakeServer::start(vec![served]);
    let (b, bus) = bus_with(vec![FakeBacklight::new("kbd_a", MAX, 0)], |u| {
        u.present = false;
    });
    let dir = common::runtime_dir();
    plant_kbd_record(&state(&dir), now_unix_ms(), &[("kbd_a", 2, MAX)]);
    write_live_signal(&dir);
    let log = Arc::new(RecLog::default());
    let started = Instant::now();
    let lp = Loop::start(loop_options(&server, &dir, &bus, mode), &log);
    assert!(
        wait_for(Duration::from_secs(4), || !driver_frames(
            &server.packets(),
            0
        )
        .is_empty()),
        "OpenRGB flashes"
    );
    bus.script(|u| u.present = true);
    (server, bus, dir, b, log, lp, started)
}

/// ITA63 (R6-T13, R6-2, real time): while an OpenRGB activation drives a laptop (type 19)
/// device, the keyboard record replay waits (no `SetBrightness` for 8 s although its 5 s
/// retry is due); it runs at the first idle tick after the activation ends.
#[test]
fn test_ita63_k8_keyboard_replay_waits_for_the_openrgb_laptop_activation() {
    let (_server, bus, dir, _b, log, lp, started) = k8_loop(laptop_device(), KbdMode::Auto);
    let until = started + Duration::from_secs(8);
    while Instant::now() < until {
        assert!(
            sets(&bus, "kbd_a").is_empty(),
            "no keyboard write during the laptop alarm: {:?}",
            log.all()
        );
        thread::sleep(Duration::from_millis(20));
    }
    common::write_idle_signal(&dir);
    assert!(
        wait_for(Duration::from_secs(6), || !sets(&bus, "kbd_a").is_empty()
            && record_entries(&state(&dir)).is_none()),
        "replayed after the alarm: {:?}",
        log.all()
    );
    assert_eq!(sets(&bus, "kbd_a"), vec![2]);
    assert_eq!(count(&log, &format!("{INFO_KBD_REPLAYED} 0")), 1);
    assert!(record_entries(&state(&dir)).is_none());
    assert_eq!(lp.stop(), 0);
}

/// ITA63 (R6-T14, real time): beside a non-laptop activation (the G502, `off`: no blink) the
/// keyboard record replay runs as before, while the signal is still live.
#[test]
fn test_ita63_k8_keyboard_replay_beside_a_non_laptop_activation_runs() {
    let (_server, bus, dir, _b, log, lp, _) = k8_loop(fixtures::g502(), KbdMode::Off);
    assert!(
        wait_for(Duration::from_secs(8), || !sets(&bus, "kbd_a").is_empty()),
        "replayed during the alarm: {:?}",
        log.all()
    );
    assert!(
        dir.path()
            .join(soos_intruder::alarm_signal::ALARM_SIGNAL_FILE_NAME)
            .exists(),
        "the signal is still live"
    );
    assert_eq!(sets(&bus, "kbd_a"), vec![2]);
    assert_eq!(count(&log, &format!("{INFO_KBD_REPLAYED} 0")), 1);
    assert_eq!(lp.stop(), 0);
}
