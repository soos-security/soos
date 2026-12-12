//! Contract of the main loop of `soos-lights` against the fake OpenRGB server (GitHub #743
//! part 3, architect spec `AI/architect_spec_intruder_alarm.md` §3.2, §3.4, §3.5, Revision 9
//! and 10; test contract §3.11 tests 8 (lifecycle half), 9, 10 (replay half) and 11; matrix
//! ITA38 to ITA41): activation only by a live v2 signal, the record written before the first
//! change, restore on expiry, on an injected stop flag and after a driver panic, the server
//! guard (a failing device is dropped and still restored), the overrides by `id_stable`
//! (re-plug and ambiguous pair), the crash replay, and logs without names, serials or
//! locations.
//!
//! Part 3b (§3b.8, owner-authorized migrations of 2026-12-12): the lights strobe with
//! `LIGHTS_STROBE_STEPS` (150/150 ×3 then 750 ms) and the synthetic Legion's auto-saving
//! `Static` now gets one base-off (a black `UPDATELEDS` and an `UPDATEMODE(Static)`) before
//! `Direct`, so the Legion's frames are read with `driver_frames` and `flashing` waits for a
//! red frame.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::cell::Cell;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use common::fake_server::{
    Behaviour, FakeServer, Packet, ID_COUNT, ID_DATA, ID_NAME, ID_PROTOCOL, ID_SETCUSTOMMODE,
    ID_UPDATELEDS, ID_UPDATEMODE,
};
use common::fixtures;
use common::{
    driver_frames, frames, min_gap_ms, now_unix_ms, of, options, runtime_dir, strobe_frames,
    visible_state, write_idle_signal, write_live_signal, write_signal, write_signal_bytes, RecLog,
};
use soos_intruder::alarm_signal::AlarmSignal;
use soos_lights::lifecycle::{
    activate, recover_once, run, ActivationError, RecoveryOutcome, DRIVER_JOIN_MS,
    LOG_DEVICE_SKIPPED, RESTORE_DEADLINE_MS, SIGNAL_POLL_MS, WARN_SERVER_NOT_OWNED,
};
use soos_lights::overrides::WARN_OVERRIDE_AMBIGUOUS;
use soos_lights::record::{
    read_record, snapshot, stable_hash, write_record, RestoreRecord, RECORD_FILE_NAME,
    RECORD_VERSION,
};
use soos_lights::sdk::codec::{Controller, RED};
use soos_lights::{Clock, Log, Options, Pattern, SystemClock};

const MAIN_THREAD: &str = "lights-main";

/// Words that must never appear in a log line (names, serials, locations of the fixtures).
const PRIVATE: [&str; 9] = [
    "Legion", "Lenovo", "G502", "Logitech", "Wooting", "ABCD1234", "WOOT", "hidraw", "Receiver",
];

struct Running {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<i32>,
    log: Arc<RecLog>,
}

fn start_with_clock(opts: Options, clock: Arc<dyn Clock>) -> Running {
    let stop = Arc::new(AtomicBool::new(false));
    let log = Arc::new(RecLog::default());
    let (s, l) = (Arc::clone(&stop), Arc::clone(&log));
    let handle = thread::Builder::new()
        .name(MAIN_THREAD.to_owned())
        .spawn(move || {
            let log: Arc<dyn Log> = l;
            run(&opts, clock, s, log)
        })
        .unwrap();
    Running { stop, handle, log }
}

fn start(opts: Options) -> Running {
    start_with_clock(opts, Arc::new(SystemClock::new()))
}

impl Running {
    /// Raises the stop flag and waits (bounded) for the exit code.
    fn stop(self) -> (i32, Arc<RecLog>) {
        self.stop.store(true, Ordering::SeqCst);
        let bound = Duration::from_millis(DRIVER_JOIN_MS + RESTORE_DEADLINE_MS + 2000);
        let started = Instant::now();
        while !self.handle.is_finished() {
            assert!(
                started.elapsed() < bound,
                "run did not return after the stop"
            );
            thread::sleep(Duration::from_millis(20));
        }
        (self.handle.join().unwrap(), self.log)
    }
}

fn devices() -> Vec<Controller> {
    vec![
        fixtures::legion(4),
        fixtures::g502(),
        fixtures::wooting(),
        fixtures::receiver(),
    ]
}

/// Waits for a red frame of the device: an all-`RED` `UPDATELEDS`, or an `UPDATEMODE` whose
/// mode colours are all `RED` (mode-colour devices); the base-off black frame never counts
/// (Part 3b §3b.8).
fn flashing(server: &FakeServer, device: u32) -> bool {
    let all_red = |c: &[u32]| !c.is_empty() && c.iter().all(|x| *x == RED);
    server.wait_until(Duration::from_secs(4), |s| {
        s.packets.iter().any(|p| {
            p.device == device
                && (p.leds().is_some_and(|c| all_red(&c))
                    || p.update_mode(4).is_some_and(|(_, m)| all_red(&m.colors)))
        })
    })
}

/// Waits until every device shows its original visible state again.
fn restored(server: &FakeServer, originals: &[Controller], within: Duration) -> bool {
    let want: Vec<_> = originals.iter().map(visible_state).collect();
    server.wait_until(within, |s| {
        s.devices.iter().map(visible_state).collect::<Vec<_>>() == want
    })
}

/// A device as it looks during a flash: Direct (per-LED devices) and all red.
fn alarmed(c: &Controller, direct: usize) -> Controller {
    let mut a = c.clone();
    a.active_mode = direct;
    a.colors = vec![RED; c.colors.len()];
    a
}

fn change_packets(packets: &[Packet]) -> Vec<Packet> {
    packets
        .iter()
        .filter(|p| matches!(p.id, ID_UPDATEMODE | ID_UPDATELEDS | ID_SETCUSTOMMODE))
        .cloned()
        .collect()
}

fn assert_private(log: &RecLog) {
    for (_, line) in log.all() {
        for word in PRIVATE {
            assert!(!line.contains(word), "log line leaks {word}: {line}");
        }
    }
}

fn record_of(cs: &[Controller], written: u64, protocol: u32, port: u16) -> RestoreRecord {
    RestoreRecord {
        v: RECORD_VERSION,
        written_unix_ms: written,
        port,
        protocol,
        devices: cs.iter().map(|c| snapshot(c, protocol).unwrap()).collect(),
    }
}

// ---------------------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------------------

/// ITA40/ITA41: the loop constants of §3.2 and the fixed log texts.
#[test]
fn test_ita40_loop_constants() {
    assert_eq!(SIGNAL_POLL_MS, 250);
    assert_eq!(DRIVER_JOIN_MS, 1000);
    assert_eq!(RESTORE_DEADLINE_MS, 5000);
    assert_eq!(LOG_DEVICE_SKIPPED, "light device skipped");
    assert_eq!(
        WARN_SERVER_NOT_OWNED,
        "openrgb server not owned by the expected user"
    );
}

// ---------------------------------------------------------------------------------------
// Test 9 — lifecycle
// ---------------------------------------------------------------------------------------

/// ITA40 (test 9): live → activation: the control connection negotiates, names itself,
/// counts and reads every controller; the record (with the usable devices only) exists
/// before the first `UPDATEMODE`, `UPDATELEDS` or `SETCUSTOMMODE`.
#[test]
fn test_ita40_activation_writes_record_before_first_change() {
    let server = FakeServer::start(devices());
    let dir = runtime_dir();
    server.watch(dir.path().join(RECORD_FILE_NAME));
    write_live_signal(&dir);
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 0), "the Legion strobes");
    assert!(flashing(&server, 2), "the Wooting strobes");

    let packets = server.packets();
    let control: Vec<u32> = packets
        .iter()
        .filter(|p| p.conn == 0)
        .map(|p| p.id)
        .take(7)
        .collect();
    assert_eq!(
        control,
        [
            ID_PROTOCOL,
            ID_NAME,
            ID_COUNT,
            ID_DATA,
            ID_DATA,
            ID_DATA,
            ID_DATA
        ]
    );
    let changes = change_packets(&packets);
    assert!(!changes.is_empty());
    assert!(
        changes.iter().all(|p| p.watched_exists),
        "every change comes after the record write"
    );

    let rec = read_record(dir.path(), common::uid()).unwrap().unwrap();
    assert_eq!(rec.port, server.port);
    assert_eq!(rec.protocol, 4);
    let mut ids: Vec<String> = rec.devices.iter().map(|d| d.id.clone()).collect();
    ids.sort();
    let mut want: Vec<String> = [fixtures::legion(4), fixtures::g502(), fixtures::wooting()]
        .iter()
        .map(soos_lights::record::identity_hash)
        .collect();
    want.sort();
    assert_eq!(ids, want, "usable devices only (the receiver has no LED)");
    let (code, log) = running.stop();
    assert_eq!(code, 0);
    assert_private(&log);
}

/// ITA40 (test 9): expiry → restore: `UPDATEMODE` to the previous mode with its exact
/// record, `UPDATELEDS` with the previous colours (per-LED previous mode), a re-read, and the
/// record deleted.
#[test]
fn test_ita40_expiry_restores_and_deletes_record() {
    let originals = devices();
    let server = FakeServer::start(originals.clone());
    let dir = runtime_dir();
    let now = now_unix_ms();
    write_signal(&dir, &AlarmSignal::flashing(now, now - 33_500));
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 0));
    assert!(
        restored(&server, &originals, Duration::from_secs(8)),
        "every device back to its previous lighting after the expiry"
    );
    assert!(
        server.wait_until(Duration::from_secs(2), |_| !dir
            .path()
            .join(RECORD_FILE_NAME)
            .exists()),
        "record deleted"
    );

    let packets = server.packets();
    let legion = of(&packets, 0, ID_UPDATEMODE);
    let last_mode = legion.last().unwrap();
    let (index, mode) = last_mode.update_mode(4).unwrap();
    assert_eq!(index, fixtures::LEGION_STATIC as i32);
    assert_eq!(mode, originals[0].modes[fixtures::LEGION_STATIC]);
    let restore_at = last_mode.at;
    assert!(
        of(&packets, 0, ID_UPDATELEDS)
            .iter()
            .any(|p| p.at >= restore_at && p.leds().unwrap() == originals[0].colors),
        "previous colours sent after the previous mode"
    );
    assert!(
        of(&packets, 0, ID_DATA).iter().any(|p| p.at >= restore_at),
        "the controller is re-read after the restore"
    );
    let g502 = of(&packets, 1, ID_UPDATEMODE);
    let (index, mode) = g502.last().unwrap().update_mode(4).unwrap();
    assert_eq!(index, fixtures::G502_STATIC as i32);
    assert_eq!(mode, originals[1].modes[fixtures::G502_STATIC]);
    let (code, _) = running.stop();
    assert_eq!(code, 0);
}

/// ITA40 (test 9): an injected stop flag raised during the flash → restore, then a clean
/// return with 0 and the record deleted.
#[test]
fn test_ita40_stop_flag_restores_then_returns_zero() {
    let originals = devices();
    let server = FakeServer::start(originals.clone());
    let dir = runtime_dir();
    write_live_signal(&dir);
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 0));
    thread::sleep(Duration::from_millis(500));
    let (code, log) = running.stop();
    assert_eq!(code, 0);
    assert!(
        restored(&server, &originals, Duration::from_millis(100)),
        "restored before the return"
    );
    assert!(!dir.path().join(RECORD_FILE_NAME).exists());
    assert_private(&log);
}

thread_local! {
    static CLOCK_CALLS: Cell<u32> = const { Cell::new(0) };
}

/// A system clock that panics once, on the third call from a thread other than the main
/// loop's (a driver).
struct PanicClock {
    inner: SystemClock,
    fired: AtomicBool,
}

impl PanicClock {
    fn tick(&self) {
        if thread::current().name() == Some(MAIN_THREAD) {
            return;
        }
        let n = CLOCK_CALLS.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        if n >= 3 && !self.fired.swap(true, Ordering::SeqCst) {
            panic!("injected driver panic");
        }
    }
}

impl Clock for PanicClock {
    fn now_ms(&self) -> u64 {
        self.tick();
        self.inner.now_ms()
    }

    fn sleep_until_ms(&self, deadline_ms: u64) {
        self.tick();
        self.inner.sleep_until_ms(deadline_ms);
    }
}

/// ITA40 (test 9): a panic in a driver → every device is restored (the panicked one
/// included) and the loop still stops cleanly.
#[test]
fn test_ita40_driver_panic_restores_all_devices() {
    let originals = devices();
    let server = FakeServer::start(originals.clone());
    let dir = runtime_dir();
    write_live_signal(&dir);
    let clock = Arc::new(PanicClock {
        inner: SystemClock::new(),
        fired: AtomicBool::new(false),
    });
    let running = start_with_clock(options(&server, &dir), Arc::clone(&clock) as Arc<dyn Clock>);
    assert!(server.wait_until(Duration::from_secs(4), |s| s
        .packets
        .iter()
        .filter(|p| p.id == ID_UPDATELEDS)
        .count()
        > 6));
    thread::sleep(Duration::from_millis(800));
    assert!(clock.fired.load(Ordering::SeqCst), "the panic was injected");
    let _ = running.stop();
    assert!(
        restored(&server, &originals, Duration::from_millis(500)),
        "all devices restored after a driver panic"
    );
    assert!(!dir.path().join(RECORD_FILE_NAME).exists());
}

// ---------------------------------------------------------------------------------------
// Test 8 — server guard and overrides (lifecycle half)
// ---------------------------------------------------------------------------------------

/// ITA39 (test 8): a device whose connection keeps closing is dropped after one retry, the
/// others keep strobing, and the dropped device is still restored at the end.
#[test]
fn test_ita39_failing_device_dropped_others_continue_and_still_restored() {
    let originals = devices();
    let mut b = Behaviour::default();
    b.close_on_red_frame.insert(0, usize::MAX);
    let server = FakeServer::with(originals.clone(), b);
    let dir = runtime_dir();
    write_live_signal(&dir);
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 2));
    thread::sleep(Duration::from_millis(1500));
    let wooting = strobe_frames(&server.packets(), 2).len();
    assert!(
        wooting >= 5,
        "the healthy device strobes ({wooting} frames)"
    );
    let (code, log) = running.stop();
    assert_eq!(code, 0);
    assert!(
        restored(&server, &originals, Duration::from_millis(500)),
        "the dropped device is restored too"
    );
    assert_private(&log);
}

/// ITA39 (test 8): a device whose description is garbled is skipped; the others strobe and
/// it is never changed.
#[test]
fn test_ita39_garbled_device_skipped_others_continue() {
    let mut b = Behaviour::default();
    b.garble_controller.insert(0);
    let server = FakeServer::with(devices(), b);
    let dir = runtime_dir();
    write_live_signal(&dir);
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 2));
    thread::sleep(Duration::from_millis(500));
    let _ = running.stop();
    assert!(change_packets(&server.packets())
        .iter()
        .all(|p| p.device != 0));
}

/// ITA38/ITA39 (tests 6 and 8): the receiver (0 LEDs) is skipped and logged once per
/// activation with the fixed text and its index only; a device without a qualifying mode
/// gets one `SETCUSTOMMODE` (after the record), one re-read, and is skipped when its active
/// mode still does not qualify; no other device gets `SETCUSTOMMODE`.
#[test]
fn test_ita38_skip_and_custom_mode_paths() {
    let server = FakeServer::start(vec![
        fixtures::wooting(),
        fixtures::receiver(),
        fixtures::no_qualifying_mode(),
    ]);
    let dir = runtime_dir();
    server.watch(dir.path().join(RECORD_FILE_NAME));
    write_live_signal(&dir);
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 0));
    thread::sleep(Duration::from_millis(500));
    let (_, log) = running.stop();
    let packets = server.packets();
    let custom: Vec<Packet> = packets
        .iter()
        .filter(|p| p.id == ID_SETCUSTOMMODE)
        .cloned()
        .collect();
    assert_eq!(custom.len(), 1);
    assert_eq!(custom[0].device, 2);
    assert!(
        custom[0].watched_exists,
        "SETCUSTOMMODE comes after the record"
    );
    assert!(
        of(&packets, 2, ID_DATA)
            .iter()
            .any(|p| p.at >= custom[0].at),
        "re-read after SETCUSTOMMODE"
    );
    assert!(
        frames(&packets, 2).is_empty(),
        "still not qualifying: skipped"
    );
    assert!(frames(&packets, 1).is_empty());
    assert!(of(&packets, 1, ID_UPDATEMODE).is_empty());
    let skipped: Vec<(String, String)> = log
        .all()
        .into_iter()
        .filter(|(_, t)| t.contains(LOG_DEVICE_SKIPPED))
        .collect();
    assert_eq!(
        skipped.len(),
        2,
        "receiver and the custom-mode device: {skipped:?}"
    );
    assert!(skipped.iter().any(|(_, t)| t.contains('1')));
    assert_private(&log);
}

/// ITA39 (test 8): a `pulse` override makes that device follow `steps(true)` while the
/// others strobe; a `steady` override sends one red frame and nothing until the end.
#[test]
fn test_ita39_overrides_pulse_and_steady() {
    let server = FakeServer::start(devices());
    let dir = runtime_dir();
    let mut opts = options(&server, &dir);
    opts.overrides
        .devices
        .insert(stable_hash(&fixtures::g502()), Pattern::Pulse);
    opts.overrides
        .devices
        .insert(stable_hash(&fixtures::wooting()), Pattern::Steady);
    write_live_signal(&dir);
    let running = start(opts);
    assert!(flashing(&server, 0));
    thread::sleep(Duration::from_millis(2300));
    let packets = server.packets();
    let _ = running.stop();

    let legion: Vec<Instant> = driver_frames(&packets, 0).iter().map(|f| f.0).collect();
    assert!(min_gap_ms(&legion) < 400, "the Legion strobes");
    let g502: Vec<Instant> = strobe_frames(&packets, 1).iter().map(|f| f.0).collect();
    assert!(
        (3..=6).contains(&g502.len()),
        "the G502 pulses at 1 Hz ({} frames)",
        g502.len()
    );
    assert!(min_gap_ms(&g502) >= 400, "pulse gaps");
    let wooting = strobe_frames(&packets, 2);
    assert_eq!(wooting.len(), 1, "steady: one frame");
    assert!(wooting[0].1, "steady: red");
}

/// ITA39 (test 8): a `strobe` override on a mode-colour device is treated as `pulse`.
#[test]
fn test_ita39_strobe_override_on_mode_color_device_is_pulse() {
    let server = FakeServer::start(vec![fixtures::static_only()]);
    let dir = runtime_dir();
    let mut opts = options(&server, &dir);
    opts.overrides
        .devices
        .insert(stable_hash(&fixtures::static_only()), Pattern::Strobe);
    write_live_signal(&dir);
    let running = start(opts);
    thread::sleep(Duration::from_millis(2300));
    let packets = server.packets();
    let _ = running.stop();
    let pulses: Vec<Instant> = of(&packets, 0, ID_UPDATEMODE)
        .iter()
        .filter(|p| {
            let (_, m) = p.update_mode(4).unwrap();
            !m.colors.is_empty() && m.colors.iter().all(|c| *c == RED || *c == 0)
        })
        .map(|p| p.at)
        .collect();
    assert!(pulses.len() >= 3, "{} pulses", pulses.len());
    let mut distinct = pulses.clone();
    distinct.dedup_by(|a, b| a.duration_since(*b) < Duration::from_millis(50));
    assert!(min_gap_ms(&distinct) >= 400);
}

/// ITA39 (test 8, Revision 10): an override keyed by `id_stable` survives a location change:
/// the same device served at `HID: /dev/hidraw3`, then at `HID: /dev/hidraw7` after a
/// simulated re-plug, pulses both times.
#[test]
fn test_ita39_override_survives_location_change() {
    let server = FakeServer::start(vec![fixtures::legion(4)]);
    let dir = runtime_dir();
    let mut opts = options(&server, &dir);
    opts.overrides
        .devices
        .insert(stable_hash(&fixtures::legion(4)), Pattern::Pulse);
    let log = Arc::new(RecLog::default());
    for location in ["HID: /dev/hidraw3", "HID: /dev/hidraw7"] {
        let mut c = fixtures::legion(4);
        c.location = location.as_bytes().to_vec();
        server.set_devices(vec![c]);
        server.clear_packets();
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let a = activate(&opts, clock, Arc::clone(&log) as Arc<dyn Log>).unwrap();
        assert_eq!(a.device_count(), 1);
        thread::sleep(Duration::from_millis(1800));
        let report = a.deactivate();
        assert_eq!(report.failed, 0);
        let f: Vec<Instant> = driver_frames(&server.packets(), 0)
            .iter()
            .map(|f| f.0)
            .collect();
        assert!(f.len() >= 2, "{location}: {} frames", f.len());
        assert!(min_gap_ms(&f) >= 400, "{location}: the override applies");
    }
    assert_eq!(log.count_containing(WARN_OVERRIDE_AMBIGUOUS), 0);
}

/// ITA39 (test 8, Revision 10): two connected devices sharing the hash: the override applies
/// to neither (both strobe) and one WARN is written.
#[test]
fn test_ita39_ambiguous_override_applies_to_neither() {
    let mut a = fixtures::wooting();
    a.location = b"HID: /dev/hidraw20".to_vec();
    let mut b = fixtures::wooting();
    b.location = b"HID: /dev/hidraw21".to_vec();
    assert_eq!(stable_hash(&a), stable_hash(&b));
    let server = FakeServer::start(vec![a.clone(), b]);
    let dir = runtime_dir();
    let mut opts = options(&server, &dir);
    opts.overrides
        .devices
        .insert(stable_hash(&a), Pattern::Pulse);
    let log = Arc::new(RecLog::default());
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let act = activate(&opts, clock, Arc::clone(&log) as Arc<dyn Log>).unwrap();
    thread::sleep(Duration::from_millis(1200));
    let _ = act.deactivate();
    let packets = server.packets();
    for d in [0u32, 1] {
        let f: Vec<Instant> = strobe_frames(&packets, d).iter().map(|f| f.0).collect();
        assert!(
            min_gap_ms(&f) < 400,
            "device {d} strobes (override ignored)"
        );
    }
    assert_eq!(log.count_containing(WARN_OVERRIDE_AMBIGUOUS), 1);
    assert_eq!(
        log.warns()
            .iter()
            .filter(|w| w.contains(WARN_OVERRIDE_AMBIGUOUS))
            .count(),
        1
    );
}

/// ITA39 (test 8): there is no round-trip-based downgrade: the controller count is read once
/// per activation, never from a driver connection.
#[test]
fn test_ita39_no_count_request_inside_drivers() {
    let server = FakeServer::start(devices());
    let dir = runtime_dir();
    write_live_signal(&dir);
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 0));
    thread::sleep(Duration::from_millis(1500));
    let _ = running.stop();
    let counts: Vec<Packet> = server
        .packets()
        .into_iter()
        .filter(|p| p.id == ID_COUNT)
        .collect();
    assert_eq!(counts.len(), 1);
    assert_eq!(counts[0].conn, 0);
}

// ---------------------------------------------------------------------------------------
// Activation refusals (fail-off)
// ---------------------------------------------------------------------------------------

/// ITA40 (test 10): a record write failure aborts the activation: no device is touched and a
/// WARN is written.
#[test]
fn test_ita40_record_write_failure_touches_no_device() {
    let server = FakeServer::start(devices());
    let dir = runtime_dir();
    fs::create_dir(dir.path().join(RECORD_FILE_NAME)).unwrap();
    let log = Arc::new(RecLog::default());
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let r = activate(
        &options(&server, &dir),
        clock,
        Arc::clone(&log) as Arc<dyn Log>,
    );
    assert_eq!(r.err(), Some(ActivationError::RecordWrite));
    thread::sleep(Duration::from_millis(200));
    assert!(change_packets(&server.packets()).is_empty());
    assert_eq!(log.warns().len(), 1);
    assert_private(&log);
}

/// ITA37 (test 5): a listener owned by another uid than the expected one refuses the
/// server before any request, with the one fixed WARN.
#[test]
fn test_ita37_listener_owner_refusal_before_any_request() {
    let server = FakeServer::start(devices());
    let dir = runtime_dir();
    let mut opts = options(&server, &dir);
    opts.expected_server_uid = common::uid().wrapping_add(1);
    let log = Arc::new(RecLog::default());
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let r = activate(&opts, clock, Arc::clone(&log) as Arc<dyn Log>);
    assert_eq!(r.err(), Some(ActivationError::ServerRefused));
    thread::sleep(Duration::from_millis(100));
    assert!(server.packets().is_empty(), "no request sent");
    assert_eq!(log.warns(), [WARN_SERVER_NOT_OWNED]);
}

/// ITA37 (§3.3 "Version"): a negotiated version below 3 is refused with one WARN and no
/// change.
#[test]
fn test_ita37_old_protocol_refused_without_change() {
    let b = Behaviour {
        server_protocol: 2,
        ..Behaviour::default()
    };
    let server = FakeServer::with(devices(), b);
    let dir = runtime_dir();
    let log = Arc::new(RecLog::default());
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let r = activate(
        &options(&server, &dir),
        clock,
        Arc::clone(&log) as Arc<dyn Log>,
    );
    assert_eq!(r.err(), Some(ActivationError::UnsupportedProtocol));
    assert!(change_packets(&server.packets()).is_empty());
    assert_eq!(log.warns().len(), 1);
}

// ---------------------------------------------------------------------------------------
// Test 11 — the signal
// ---------------------------------------------------------------------------------------

/// ITA41 (test 11): no file, an idle file, a v1 file, an expired file and garbage never
/// activate: no connection at all (none is held while idle).
#[test]
fn test_ita41_not_live_signals_never_activate() {
    let now = now_unix_ms();
    let v1 = format!(
        "{{\"v\":1,\"flash\":true,\"since_unix_ms\":{now},\"refreshed_unix_ms\":{now},\"until_unix_ms\":{}}}",
        now + 30_000
    );
    let cases: Vec<(&str, Option<Vec<u8>>)> = vec![
        ("missing", None),
        (
            "idle",
            Some(serde_json::to_vec(&AlarmSignal::idle()).unwrap()),
        ),
        ("v1", Some(v1.into_bytes())),
        (
            "expired",
            Some(serde_json::to_vec(&AlarmSignal::flashing(now - 60_000, now - 36_000)).unwrap()),
        ),
        ("garbage", Some(b"{\"v\":2,\"flash\":tru".to_vec())),
    ];
    for (name, bytes) in cases {
        let server = FakeServer::start(devices());
        let dir = runtime_dir();
        if let Some(b) = bytes {
            write_signal_bytes(&dir, &b);
        }
        let running = start(options(&server, &dir));
        thread::sleep(Duration::from_millis(1200));
        let (code, _) = running.stop();
        assert_eq!(code, 0, "{name}");
        assert_eq!(server.connections(), 0, "{name}: no connection while idle");
    }
}

/// ITA41 (test 11): a forged-long file (`until` far in the future) deactivates within 35 s
/// of `refreshed`; here refreshed 34 s ago, so the flash ends within about a second and every
/// device is restored.
#[test]
fn test_ita41_forged_long_signal_capped_at_refreshed_plus_35s() {
    let originals = devices();
    let server = FakeServer::start(originals.clone());
    let dir = runtime_dir();
    let now = now_unix_ms();
    let forged = AlarmSignal {
        until_unix_ms: now + 10 * 24 * 3600 * 1000,
        ..AlarmSignal::flashing(now - 34_000, now - 34_000)
    };
    write_signal(&dir, &forged);
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 0), "live for its last second");
    let started = Instant::now();
    assert!(restored(&server, &originals, Duration::from_secs(6)));
    assert!(started.elapsed() < Duration::from_secs(6));
    let _ = running.stop();
}

/// ITA41 (test 11): an idle write ends the flash like an expiry.
#[test]
fn test_ita41_idle_write_deactivates() {
    let originals = devices();
    let server = FakeServer::start(originals.clone());
    let dir = runtime_dir();
    write_live_signal(&dir);
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 0));
    write_idle_signal(&dir);
    assert!(restored(&server, &originals, Duration::from_secs(6)));
    let _ = running.stop();
}

/// ITA41 (test 11): the heartbeat keeps the activation without restarting the burst: one
/// controller listing, one `UPDATEMODE` to Direct, and no gap in the strobe.
#[test]
fn test_ita41_heartbeat_keeps_activation_without_restart() {
    let server = FakeServer::start(devices());
    let dir = runtime_dir();
    let since = now_unix_ms();
    write_signal(&dir, &AlarmSignal::flashing(since, since));
    let running = start(options(&server, &dir));
    assert!(flashing(&server, 0));
    for _ in 0..2 {
        thread::sleep(Duration::from_millis(800));
        write_signal(&dir, &AlarmSignal::flashing(since, now_unix_ms()));
    }
    thread::sleep(Duration::from_millis(800));
    let packets = server.packets();
    let _ = running.stop();
    assert_eq!(packets.iter().filter(|p| p.id == ID_COUNT).count(), 1);
    let direct = of(&packets, 0, ID_UPDATEMODE)
        .iter()
        .filter(|p| p.update_mode(4).unwrap().0 == fixtures::LEGION_DIRECT as i32)
        .count();
    assert_eq!(direct, 1, "one switch to Direct");
    let legion: Vec<Instant> = driver_frames(&packets, 0).iter().map(|f| f.0).collect();
    let max_gap = legion
        .windows(2)
        .map(|w| w[1].duration_since(w[0]).as_millis())
        .max()
        .unwrap();
    assert!(max_gap < 900, "no restart gap in the strobe ({max_gap} ms)");
}

// ---------------------------------------------------------------------------------------
// Test 10 — crash replay
// ---------------------------------------------------------------------------------------

/// ITA40 (test 10): no record → nothing to do, no connection.
#[test]
fn test_ita40_recover_without_record() {
    let server = FakeServer::start(devices());
    let dir = runtime_dir();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&options(&server, &dir), now_unix_ms(), &log),
        RecoveryOutcome::NoRecord
    );
    assert_eq!(server.connections(), 0);
}

/// ITA40 (test 10): replay after a crash restores every device by identity across an index
/// shuffle, skips a vanished device and a device already in its snapshot state, and deletes
/// the record.
#[test]
fn test_ita40_replay_by_identity_across_shuffle() {
    let originals = [
        fixtures::legion(4),
        fixtures::g502(),
        fixtures::static_only(),
    ];
    let dir = runtime_dir();
    let now = now_unix_ms();
    // The record knows Legion, G502 and the strip; the strip has vanished since.
    let server = FakeServer::start(vec![
        fixtures::wooting(),
        alarmed(&originals[1], fixtures::G502_DIRECT),
        alarmed(&originals[0], fixtures::LEGION_DIRECT),
    ]);
    // The Wooting was not in the record; the record's port is the server's.
    write_record(
        dir.path(),
        common::uid(),
        &record_of(&originals, now, 4, server.port),
    )
    .unwrap();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&options(&server, &dir), now + 1000, &log),
        RecoveryOutcome::Restored
    );
    let after = server.devices();
    assert_eq!(visible_state(&after[2]), visible_state(&originals[0]));
    assert_eq!(visible_state(&after[1]), visible_state(&originals[1]));
    assert!(
        change_packets(&server.packets())
            .iter()
            .all(|p| p.device != 0),
        "the Wooting is not in the record"
    );
    assert_eq!(read_record(dir.path(), common::uid()), Ok(None));
    assert_private(&log);
}

/// ITA40 (test 10): a device whose state already equals its snapshot is skipped.
#[test]
fn test_ita40_replay_skips_device_already_restored() {
    let originals = [fixtures::legion(4), fixtures::g502()];
    let server = FakeServer::start(vec![
        originals[0].clone(),
        alarmed(&originals[1], fixtures::G502_DIRECT),
    ]);
    let dir = runtime_dir();
    let now = now_unix_ms();
    write_record(
        dir.path(),
        common::uid(),
        &record_of(&originals, now, 4, server.port),
    )
    .unwrap();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&options(&server, &dir), now, &log),
        RecoveryOutcome::Restored
    );
    let packets = server.packets();
    assert!(change_packets(&packets).iter().all(|p| p.device == 1));
    assert!(!of(&packets, 1, ID_UPDATEMODE).is_empty());
}

/// ITA40 (test 10, Revision 9): a re-plugged device (location changed) is replayed through
/// its unique `id_stable`.
#[test]
fn test_ita40_replay_replugged_device_by_stable_hash() {
    let original = fixtures::legion(4);
    let mut moved = alarmed(&original, fixtures::LEGION_DIRECT);
    moved.location = b"HID: /dev/hidraw7".to_vec();
    let server = FakeServer::start(vec![moved]);
    let dir = runtime_dir();
    let now = now_unix_ms();
    write_record(
        dir.path(),
        common::uid(),
        &record_of(std::slice::from_ref(&original), now, 4, server.port),
    )
    .unwrap();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&options(&server, &dir), now, &log),
        RecoveryOutcome::Restored
    );
    assert_eq!(
        visible_state(&server.devices()[0]),
        visible_state(&original)
    );
}

/// ITA40 (test 10, Revision 9): two current devices sharing `id_stable` after a re-plug are
/// both skipped.
#[test]
fn test_ita40_replay_ambiguous_stable_hash_skipped() {
    let original = fixtures::wooting();
    let mut a = alarmed(&original, 0);
    a.location = b"HID: /dev/hidraw30".to_vec();
    let mut b = alarmed(&original, 0);
    b.location = b"HID: /dev/hidraw31".to_vec();
    let server = FakeServer::start(vec![a, b]);
    let dir = runtime_dir();
    let now = now_unix_ms();
    write_record(
        dir.path(),
        common::uid(),
        &record_of(std::slice::from_ref(&original), now, 4, server.port),
    )
    .unwrap();
    let log = RecLog::default();
    let _ = recover_once(&options(&server, &dir), now, &log);
    assert!(change_packets(&server.packets()).is_empty());
}

/// ITA40 (test 10): a record with another protocol is not replayed and is kept.
#[test]
fn test_ita40_replay_other_protocol_kept() {
    let original = fixtures::wooting();
    let server = FakeServer::start(vec![alarmed(&original, 0)]);
    let dir = runtime_dir();
    let now = now_unix_ms();
    let rec = record_of(std::slice::from_ref(&original), now, 3, server.port);
    write_record(dir.path(), common::uid(), &rec).unwrap();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&options(&server, &dir), now, &log),
        RecoveryOutcome::Kept
    );
    assert!(change_packets(&server.packets()).is_empty());
    assert_eq!(read_record(dir.path(), common::uid()), Ok(Some(rec)));
}

/// ITA40 (test 10): a record older than 1 h is dropped with a WARN, without any change.
#[test]
fn test_ita40_replay_older_than_one_hour_dropped() {
    let original = fixtures::wooting();
    let server = FakeServer::start(vec![alarmed(&original, 0)]);
    let dir = runtime_dir();
    let now = now_unix_ms();
    write_record(
        dir.path(),
        common::uid(),
        &record_of(
            std::slice::from_ref(&original),
            now - 3_600_001,
            4,
            server.port,
        ),
    )
    .unwrap();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&options(&server, &dir), now, &log),
        RecoveryOutcome::Dropped
    );
    assert!(change_packets(&server.packets()).is_empty());
    assert_eq!(read_record(dir.path(), common::uid()), Ok(None));
    assert_eq!(log.warns().len(), 1);
}

/// ITA40 (test 10): a failed restore keeps the record; the next attempt (retry) restores and
/// deletes it.
#[test]
fn test_ita40_failed_restore_keeps_record_and_retries() {
    let original = fixtures::legion(4);
    let mut b = Behaviour::default();
    b.close_on_update_mode.insert(0, usize::MAX);
    let server = FakeServer::with(vec![alarmed(&original, fixtures::LEGION_DIRECT)], b);
    let dir = runtime_dir();
    let now = now_unix_ms();
    write_record(
        dir.path(),
        common::uid(),
        &record_of(std::slice::from_ref(&original), now, 4, server.port),
    )
    .unwrap();
    let log = RecLog::default();
    let opts = options(&server, &dir);
    assert_eq!(recover_once(&opts, now, &log), RecoveryOutcome::Kept);
    assert!(read_record(dir.path(), common::uid()).unwrap().is_some());
    server.behaviour(|b| b.close_on_update_mode.clear());
    assert_eq!(
        recover_once(&opts, now + 5000, &log),
        RecoveryOutcome::Restored
    );
    assert_eq!(
        visible_state(&server.devices()[0]),
        visible_state(&original)
    );
    assert_eq!(read_record(dir.path(), common::uid()), Ok(None));
}

/// ITA40 (§3.5 restore step 3): a re-read that still shows another active mode is retried
/// once, then a WARN and the record is kept.
#[test]
fn test_ita40_restore_verify_mismatch_retries_once_then_keeps() {
    let original = fixtures::legion(4);
    let mut b = Behaviour::default();
    b.ignore_update_mode.insert(0);
    let server = FakeServer::with(vec![alarmed(&original, fixtures::LEGION_DIRECT)], b);
    let dir = runtime_dir();
    let now = now_unix_ms();
    write_record(
        dir.path(),
        common::uid(),
        &record_of(std::slice::from_ref(&original), now, 4, server.port),
    )
    .unwrap();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&options(&server, &dir), now, &log),
        RecoveryOutcome::Kept
    );
    let packets = server.packets();
    assert_eq!(
        of(&packets, 0, ID_UPDATEMODE).len(),
        2,
        "one restore and one retry"
    );
    assert!(!log.warns().is_empty());
    assert!(read_record(dir.path(), common::uid()).unwrap().is_some());
}

/// ITA40 (test 10): at startup, `run` replays a record left by a crash before idling.
#[test]
fn test_ita40_run_replays_record_at_startup() {
    let original = fixtures::legion(4);
    let server = FakeServer::start(vec![alarmed(&original, fixtures::LEGION_DIRECT)]);
    let dir = runtime_dir();
    write_record(
        dir.path(),
        common::uid(),
        &record_of(
            std::slice::from_ref(&original),
            now_unix_ms(),
            4,
            server.port,
        ),
    )
    .unwrap();
    let running = start(options(&server, &dir));
    assert!(restored(&server, &[original], Duration::from_secs(4)));
    assert!(server.wait_until(Duration::from_secs(2), |_| !dir
        .path()
        .join(RECORD_FILE_NAME)
        .exists()));
    let (code, _) = running.stop();
    assert_eq!(code, 0);
}
