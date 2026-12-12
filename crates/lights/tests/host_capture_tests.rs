//! Contract of the host-tuned light behaviour of `soos-lights` against the fake OpenRGB
//! server serving the four redacted host captures (GitHub #743 Part 3b, architect spec
//! `AI/architect_spec_intruder_alarm.md` §3b.3, §3b.4, §3b.5; test contract §3b.7 tests 5, 5c,
//! 6 and 7; matrix ITA50, ITA51): the Legion's auto-saving `Static` base gets one base-off
//! (black `UPDATELEDS` + `UPDATEMODE(Static)`) after the record, a confirm round trip and a
//! `BASE_OFF_SETTLE_MS` settle before any driver frame; every device strobes on the lights
//! grid; the G502 and the Wooting (unreadable) end white in `Direct`, never black and never
//! in a saving mode; the Legion and the receiver are restored exactly; crash replay and a
//! second alarm keep these results.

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

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::fake_server::{
    FakeServer, Packet, ID_PROTOCOL, ID_SETCUSTOMMODE, ID_UPDATELEDS, ID_UPDATEMODE,
};
use common::fixtures::{
    self, capture_legion, capture_wooting, CAPTURE_DIRECT, CAPTURE_LEGION_DIRECT,
    CAPTURE_LEGION_STATIC,
};
use common::{driver_frames, now_unix_ms, of, options, runtime_dir, visible_state, RecLog};
use soos_lights::base::BASE_OFF_SETTLE_MS;
use soos_lights::driver::pattern_steps;
use soos_lights::lifecycle::{activate, recover_once, RecoveryOutcome};
use soos_lights::record::{identity_hash, read_record, snapshot, RECORD_FILE_NAME};
use soos_lights::sdk::codec::{Controller, MODE_FLAG_AUTOMATIC_SAVE};
use soos_lights::{Clock, Log, Pattern, SystemClock};

const WHITE: u32 = 0x00FF_FFFF;
const INFO_WHITE: &str = "light lighting unreadable: white after the alarm";
const PRIVATE: [&str; 7] = [
    "Legion", "Lenovo", "G502", "Logitech", "Wooting", "Candy", "hidraw",
];

fn clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock::new())
}

fn is_change(p: &Packet) -> bool {
    matches!(p.id, ID_UPDATEMODE | ID_UPDATELEDS | ID_SETCUSTOMMODE)
}

fn all(c: &[u32], v: u32) -> bool {
    !c.is_empty() && c.iter().all(|x| *x == v)
}

fn assert_private(log: &RecLog) {
    for (_, line) in log.all() {
        for word in PRIVATE {
            assert!(!line.contains(word), "log line leaks {word}: {line}");
        }
    }
}

/// The change packets of a device before its first `UPDATEMODE` to `direct`.
fn before_direct(packets: &[Packet], device: u32, direct: usize) -> Vec<Packet> {
    let mut out = Vec::new();
    for p in packets
        .iter()
        .filter(|p| p.device == device && is_change(p))
    {
        if p.update_mode(4).is_some_and(|(i, _)| i == direct as i32) {
            return out;
        }
        out.push(p.clone());
    }
    panic!("device {device} never switched to mode {direct}");
}

/// Asserts the Legion's base-off: exactly one black `UPDATELEDS` of every LED, then exactly
/// one `UPDATEMODE` of its saving `Static` as captured, before its `UPDATEMODE(Direct)`.
fn assert_one_base_off(packets: &[Packet], device: u32, legion: &Controller) {
    let before = before_direct(packets, device, CAPTURE_LEGION_DIRECT);
    assert_eq!(before.len(), 2, "one base-off: {before:?}");
    let leds = before[0].leds().expect("black UPDATELEDS first");
    assert_eq!(leds, vec![0; legion.leds.len()]);
    let (index, mode) = before[1].update_mode(4).expect("then UPDATEMODE(Static)");
    assert_eq!(index, CAPTURE_LEGION_STATIC as i32);
    assert_eq!(mode, legion.modes[CAPTURE_LEGION_STATIC]);
}

/// The `UPDATEMODE` packets of a device naming its saving mode `index`.
fn saving_writes(packets: &[Packet], device: u32, index: usize) -> usize {
    of(packets, device, ID_UPDATEMODE)
        .iter()
        .filter(|p| p.update_mode(4).unwrap().0 == index as i32)
        .count()
}

/// The step boundaries of a table, from 0, strictly below `until`.
fn boundaries(table: &[(bool, u64)], until: u64) -> Vec<u64> {
    let mut out = Vec::new();
    let mut t = 0;
    'outer: loop {
        for &(_, len) in table {
            if t >= until {
                break 'outer;
            }
            out.push(t);
            t += len;
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Test 5 — service activation on the four captures
// ---------------------------------------------------------------------------------------

/// ITA50/ITA51 (§3b.7 test 5): an activation on the four captures, about 4 s:
/// (i) the record exists before the first change and holds the Legion's real base;
/// (ii) the Legion gets one base-off before `Direct` and one restore after, so two writes of
/// its saving mode in the whole activation; (iii) every driver frame sits on a distinct
/// boundary of the lights grid anchored at the first driver frame, consecutive frames of one
/// device at least 100 ms apart; (iv) the G502 and the Wooting end in `Direct` all white,
/// with no black frame once their restore starts and no saving mode ever; (v) the Legion and
/// the receiver end exactly as captured.
#[test]
fn test_ita50_activation_on_the_host_captures() {
    let originals = fixtures::captures();
    let server = FakeServer::start(originals.clone());
    let dir = runtime_dir();
    server.watch(dir.path().join(RECORD_FILE_NAME));
    let log = Arc::new(RecLog::default());
    let a = activate(
        &options(&server, &dir),
        clock(),
        Arc::clone(&log) as Arc<dyn Log>,
    )
    .unwrap();
    assert_eq!(a.device_count(), 4, "every device strobes");
    thread::sleep(Duration::from_millis(3300));

    // (i) the record holds the Legion's real base, never black.
    let rec = read_record(dir.path(), common::uid()).unwrap().unwrap();
    let legion_entry = rec
        .devices
        .iter()
        .find(|d| d.id == identity_hash(&originals[0]))
        .unwrap();
    assert_eq!(*legion_entry, snapshot(&originals[0], 4).unwrap());
    assert!(legion_entry.colors.iter().all(|c| *c == WHITE));

    let restore_from = Instant::now();
    let report = a.deactivate();
    assert_eq!(report.failed, 0, "{report:?}");
    assert!(report.record_deleted);
    let packets = server.packets();
    let changes: Vec<&Packet> = packets.iter().filter(|p| is_change(p)).collect();
    assert!(!changes.is_empty());
    assert!(
        changes.iter().all(|p| p.watched_exists),
        "every change comes after the record write"
    );

    // (ii) one base-off, one restore: two writes of the saving mode.
    assert_one_base_off(&packets, 0, &originals[0]);
    assert_eq!(saving_writes(&packets, 0, CAPTURE_LEGION_STATIC), 2);
    let restore: Vec<Packet> = packets
        .iter()
        .filter(|p| p.device == 0 && p.at >= restore_from && is_change(p))
        .cloned()
        .collect();
    let restore_modes: Vec<(i32, _)> = restore.iter().filter_map(|p| p.update_mode(4)).collect();
    assert_eq!(
        restore_modes,
        [(
            CAPTURE_LEGION_STATIC as i32,
            originals[0].modes[CAPTURE_LEGION_STATIC].clone()
        )],
        "exactly one UPDATEMODE(Static as captured) at the restore"
    );
    assert_eq!(
        restore
            .iter()
            .filter(|p| p.leds().is_some_and(|c| c == originals[0].colors))
            .count(),
        1,
        "the saved colours once at the restore"
    );

    // (iii) the grid, anchored at the first driver frame.
    let during: Vec<Packet> = packets
        .iter()
        .filter(|p| p.at < restore_from)
        .cloned()
        .collect();
    let per_device: Vec<Vec<Instant>> = (0..4u32)
        .map(|d| driver_frames(&during, d).iter().map(|f| f.0).collect())
        .collect();
    for (d, f) in per_device.iter().enumerate() {
        assert!(f.len() >= 6, "device {d} strobes: {} frames", f.len());
    }
    let t_first = per_device.iter().map(|f| f[0]).min().unwrap();
    let grid = boundaries(pattern_steps(Pattern::Strobe, false), 3600);
    for (d, f) in per_device.iter().enumerate() {
        let rel: Vec<u128> = f
            .iter()
            .map(|t| t.duration_since(t_first).as_millis())
            .collect();
        let mut used = Vec::new();
        for t in &rel {
            let k = grid
                .iter()
                .position(|b| *t + 5 >= u128::from(*b) && *t <= u128::from(*b) + 45)
                .unwrap_or_else(|| panic!("device {d}: frame at {t} ms off the grid: {rel:?}"));
            assert!(
                !used.contains(&k),
                "device {d}: two frames for one step: {rel:?}"
            );
            used.push(k);
        }
        for w in rel.windows(2) {
            assert!(w[1] - w[0] >= 100, "device {d}: frames too close: {rel:?}");
        }
    }

    // (iv) the unreadable devices end white in Direct, never black, never a saving mode.
    let after = server.devices();
    for d in [2u32, 3] {
        let device = &after[d as usize];
        assert_eq!(
            device.active_mode, CAPTURE_DIRECT,
            "device {d} ends in Direct"
        );
        assert!(all(&device.colors, WHITE), "device {d} ends white");
        let leds = of(&packets, d, ID_UPDATELEDS);
        assert!(all(&leds.last().unwrap().leds().unwrap(), WHITE));
        let restore_start = packets
            .iter()
            .position(|p| p.device == d && p.id == ID_UPDATEMODE && p.at >= restore_from)
            .unwrap_or_else(|| panic!("device {d} restored with an UPDATEMODE"));
        assert!(
            packets[restore_start..]
                .iter()
                .filter(|p| p.device == d)
                .filter_map(Packet::leds)
                .all(|c| !all(&c, 0)),
            "device {d}: no black frame once the restore starts"
        );
        for p in of(&packets, d, ID_UPDATEMODE) {
            let (i, m) = p.update_mode(4).unwrap();
            assert_eq!(m.flags & MODE_FLAG_AUTOMATIC_SAVE, 0, "device {d}");
            assert_eq!(
                originals[d as usize].modes[usize::try_from(i).unwrap()].flags
                    & MODE_FLAG_AUTOMATIC_SAVE,
                0
            );
        }
    }
    assert_eq!(log.count_containing(INFO_WHITE), 2, "{:?}", log.all());

    // (v) the readable devices end exactly as captured.
    assert_eq!(visible_state(&after[0]), visible_state(&originals[0]));
    assert_eq!(visible_state(&after[1]), visible_state(&originals[1]));
    assert_private(&log);
}

// ---------------------------------------------------------------------------------------
// Test 5c — the settle
// ---------------------------------------------------------------------------------------

/// A system clock that records the sleeps requested outside the driver threads (the
/// activation's settle): `(now when called, deadline)`.
struct RecordingClock {
    inner: SystemClock,
    calls: Mutex<Vec<(u64, u64)>>,
}

impl RecordingClock {
    fn new() -> Self {
        Self {
            inner: SystemClock::new(),
            calls: Mutex::new(Vec::new()),
        }
    }
}

impl Clock for RecordingClock {
    fn now_ms(&self) -> u64 {
        self.inner.now_ms()
    }

    fn sleep_until_ms(&self, deadline_ms: u64) {
        let driver = thread::current()
            .name()
            .is_some_and(|n| n.starts_with("lights-driver"));
        if !driver {
            self.calls
                .lock()
                .unwrap()
                .push((self.inner.now_ms(), deadline_ms));
        }
        self.inner.sleep_until_ms(deadline_ms);
    }
}

/// ITA50 (§3b.7 test 5c): after the base-off `UPDATEMODE(Static)` the activation sends a
/// `REQUEST_PROTOCOL_VERSION` round trip on its own connection and requests the
/// `BASE_OFF_SETTLE_MS` deadline on the injected clock; no driver change packet of any device
/// is earlier than `BASE_OFF_SETTLE_MS - 10` ms after that `UPDATEMODE`. Without a base-off
/// (a Wooting-only server) no settle is requested.
#[test]
fn test_ita50_base_off_confirm_and_settle_before_the_drivers() {
    let legion = capture_legion();
    let server = FakeServer::start(vec![legion.clone(), capture_wooting()]);
    let dir = runtime_dir();
    let rec_clock = Arc::new(RecordingClock::new());
    let a = activate(
        &options(&server, &dir),
        Arc::clone(&rec_clock) as Arc<dyn Clock>,
        Arc::new(RecLog::default()) as Arc<dyn Log>,
    )
    .unwrap();
    thread::sleep(Duration::from_millis(800));
    let calls = rec_clock.calls.lock().unwrap().clone();
    let report = a.deactivate();
    assert_eq!(report.failed, 0);
    let packets = server.packets();

    let base_off = packets
        .iter()
        .position(|p| {
            p.conn == 0
                && p.device == 0
                && p.update_mode(4)
                    .is_some_and(|(i, _)| i == CAPTURE_LEGION_STATIC as i32)
        })
        .expect("the base-off UPDATEMODE(Static) on the activation connection");
    let t_base_off = packets[base_off].at;
    assert!(
        packets[base_off + 1..]
            .iter()
            .any(|p| p.conn == 0 && p.id == ID_PROTOCOL),
        "a confirm round trip on the activation connection after the base-off"
    );
    let drivers: Vec<&Packet> = packets
        .iter()
        .filter(|p| p.conn != 0 && is_change(p))
        .collect();
    assert!(!drivers.is_empty());
    for p in drivers {
        let after = p.at.duration_since(t_base_off).as_millis();
        assert!(
            after >= u128::from(BASE_OFF_SETTLE_MS - 10),
            "driver change packet {after} ms after the base-off"
        );
    }
    assert_eq!(calls.len(), 1, "one settle: {calls:?}");
    let (now, deadline) = calls[0];
    assert!(
        (BASE_OFF_SETTLE_MS - 10..=BASE_OFF_SETTLE_MS).contains(&(deadline - now)),
        "settle deadline {deadline} requested at {now}"
    );

    // No base-off: no settle.
    let server = FakeServer::start(vec![capture_wooting()]);
    let dir = runtime_dir();
    let rec_clock = Arc::new(RecordingClock::new());
    let a = activate(
        &options(&server, &dir),
        Arc::clone(&rec_clock) as Arc<dyn Clock>,
        Arc::new(RecLog::default()) as Arc<dyn Log>,
    )
    .unwrap();
    thread::sleep(Duration::from_millis(400));
    let calls = rec_clock.calls.lock().unwrap().clone();
    let _ = a.deactivate();
    assert!(calls.is_empty(), "no settle without a base-off: {calls:?}");
}

// ---------------------------------------------------------------------------------------
// Tests 6 and 7 — crash replay and a second alarm
// ---------------------------------------------------------------------------------------

/// ITA50/ITA51 (§3b.7 test 6): the record left during the alarm (a crash) replays the
/// Legion's real base (`Static` white) and white for the G502 and the Wooting.
#[test]
fn test_ita50_crash_replay_restores_real_base_and_white() {
    let originals = fixtures::captures();
    let server = FakeServer::start(originals.clone());
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    let a = activate(&opts, clock(), Arc::new(RecLog::default()) as Arc<dyn Log>).unwrap();
    thread::sleep(Duration::from_millis(1200));
    // The crash: the record and the devices as they are during the alarm.
    let record_path = dir.path().join(RECORD_FILE_NAME);
    let record_bytes = fs::read(&record_path).unwrap();
    let during = server.devices();
    let _ = a.deactivate();

    server.set_devices(during);
    server.clear_packets();
    fs::write(&record_path, &record_bytes).unwrap();
    fs::set_permissions(&record_path, fs::Permissions::from_mode(0o600)).unwrap();
    let log = RecLog::default();
    assert_eq!(
        recover_once(&opts, now_unix_ms(), &log),
        RecoveryOutcome::Restored
    );
    let after = server.devices();
    assert_eq!(visible_state(&after[0]), visible_state(&originals[0]));
    assert_eq!(after[0].active_mode, CAPTURE_LEGION_STATIC);
    assert!(all(&after[0].colors, WHITE));
    assert_eq!(visible_state(&after[1]), visible_state(&originals[1]));
    for d in [2usize, 3] {
        assert_eq!(after[d].active_mode, CAPTURE_DIRECT, "device {d}");
        assert!(
            all(&after[d].colors, WHITE),
            "device {d} white, never black"
        );
    }
}

/// ITA50/ITA51 (§3b.7 test 7): a second alarm after a full restore: one base-off again (two
/// saving writes per alarm), the G502 and the Wooting are now readable (`Direct` white), are
/// snapshotted white and restored white.
#[test]
fn test_ita50_second_alarm_after_a_full_restore() {
    let originals = fixtures::captures();
    let server = FakeServer::start(originals.clone());
    let dir = runtime_dir();
    let opts = options(&server, &dir);
    let a = activate(&opts, clock(), Arc::new(RecLog::default()) as Arc<dyn Log>).unwrap();
    thread::sleep(Duration::from_millis(900));
    let report = a.deactivate();
    assert_eq!(report.failed, 0);
    let first = server.packets();
    assert_eq!(saving_writes(&first, 0, CAPTURE_LEGION_STATIC), 2);
    let between = server.devices();
    for d in [2usize, 3] {
        assert_eq!(between[d].active_mode, CAPTURE_DIRECT);
        assert!(
            all(&between[d].colors, WHITE),
            "device {d} white after alarm 1"
        );
    }

    server.clear_packets();
    let log = Arc::new(RecLog::default());
    let a = activate(&opts, clock(), Arc::clone(&log) as Arc<dyn Log>).unwrap();
    thread::sleep(Duration::from_millis(900));
    let rec = read_record(dir.path(), common::uid()).unwrap().unwrap();
    for d in [2usize, 3] {
        let entry = rec
            .devices
            .iter()
            .find(|e| e.id == identity_hash(&between[d]))
            .unwrap();
        assert_eq!(*entry, snapshot(&between[d], 4).unwrap(), "device {d}");
        assert!(entry.colors.iter().all(|c| *c == WHITE));
    }
    let report = a.deactivate();
    assert_eq!(report.failed, 0);
    let second = server.packets();
    assert_one_base_off(&second, 0, &originals[0]);
    assert_eq!(saving_writes(&second, 0, CAPTURE_LEGION_STATIC), 2);
    let after = server.devices();
    assert_eq!(visible_state(&after[0]), visible_state(&originals[0]));
    for d in [2usize, 3] {
        assert_eq!(after[d].active_mode, CAPTURE_DIRECT);
        assert!(
            all(&after[d].colors, WHITE),
            "device {d} white after alarm 2"
        );
    }
    assert_eq!(
        log.count_containing(INFO_WHITE),
        0,
        "readable now: restored as read"
    );
}
