//! Contract of the device drivers and the strobe of `soos-lights` (GitHub #743 part 3,
//! architect spec `AI/architect_spec_intruder_alarm.md` §3.4; test contract §3.11 tests 6, 7
//! and the driver half of test 8; matrix ITA38, ITA39): the per-device mode choice (Direct
//! preferred, Static pulses at 1 Hz per owner QL1, 0 LEDs skipped, `SETCUSTOMMODE` only when
//! no mode qualifies and LEDs exist, brightness at the maximum), frames that follow
//! `soos_intruder::strobe::steps` at absolute deadlines (an injected clock), no catch-up burst
//! after a late wake, the server guard (one reconnect and retry, then dropped), and one
//! stalled device never delaying another.
//!
//! Part 3b (revision 6, §3b.7 tests 1 and 5b, §3b.8 migrations; matrix ITA49, ITA50): the
//! lights strobe with their own table `LIGHTS_STROBE_STEPS` (150/150 ×3 then 750 ms) while
//! the vignette table `soos_intruder::strobe::steps(false)` stays unchanged, and the driver
//! sends transitions only (one frame per step boundary, no resend) even with spurious wakes.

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

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::fake_server::{Behaviour, FakeServer, ID_UPDATELEDS, ID_UPDATEMODE};
use common::fixtures::{self, mode};
use common::{frames, of, strobe_frames};
use soos_intruder::strobe::steps;
use soos_lights::driver::{
    choose_plan, effective_pattern, pattern_steps, plan_after_custom_mode, run_driver,
    step_position, DriverOutcome, DriverSpec, Plan, StepPosition, LIGHTS_FLASH_OFF_MS,
    LIGHTS_FLASH_ON_MS, LIGHTS_LAST_OFF_MS, LIGHTS_STROBE_PERIOD_MS, LIGHTS_STROBE_STEPS,
    STOP_POLL_MS,
};
use soos_lights::sdk::codec::{
    BLACK, MODE_COLORS_MODE_SPECIFIC, MODE_COLORS_PER_LED, MODE_FLAG_HAS_MODE_SPECIFIC_COLOR,
    MODE_FLAG_HAS_PER_LED_COLOR, RED,
};
use soos_lights::{Clock, Pattern, SystemClock};

// ---------------------------------------------------------------------------------------
// Injected clock
// ---------------------------------------------------------------------------------------

/// A virtual clock: `sleep_until_ms` jumps to the deadline (or to a scripted late wake) and
/// raises the stop flag once the time reaches `stop_at`.
struct FakeClock {
    now: Mutex<u64>,
    deadlines: Mutex<Vec<u64>>,
    late: Mutex<HashMap<u64, u64>>,
    /// Part 3b test 5b: `Some(n)` makes every sleep return after at most `n` ms (a spurious
    /// early wake), before its deadline.
    early_wake_ms: Option<u64>,
    stop_at: u64,
    stop: Arc<AtomicBool>,
}

impl FakeClock {
    fn new(stop_at: u64, stop: &Arc<AtomicBool>) -> Self {
        Self {
            now: Mutex::new(0),
            deadlines: Mutex::new(Vec::new()),
            late: Mutex::new(HashMap::new()),
            early_wake_ms: None,
            stop_at,
            stop: Arc::clone(stop),
        }
    }

    fn deadlines(&self) -> Vec<u64> {
        self.deadlines.lock().unwrap().clone()
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        *self.now.lock().unwrap()
    }

    fn sleep_until_ms(&self, deadline_ms: u64) {
        self.deadlines.lock().unwrap().push(deadline_ms);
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

/// The step boundaries of a table, from 0, strictly below `until`.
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

fn spec(
    server: &FakeServer,
    device: u32,
    plan: Plan,
    pattern: Pattern,
    reduced: bool,
) -> DriverSpec {
    DriverSpec {
        endpoint: server.endpoint(),
        device_index: device,
        protocol: 4,
        plan,
        pattern,
        reduced,
        origin_ms: 0,
    }
}

fn wait_packets(server: &FakeServer, device: u32, id: u32, n: usize) -> bool {
    server.wait_until(Duration::from_secs(3), |s| {
        s.packets
            .iter()
            .filter(|p| p.device == device && p.id == id)
            .count()
            >= n
    })
}

/// Collapses consecutive duplicates.
fn dedup<T: PartialEq + Clone>(v: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for x in v {
        if out.last() != Some(x) {
            out.push(x.clone());
        }
    }
    out
}

// ---------------------------------------------------------------------------------------
// Test 6 — mode choice
// ---------------------------------------------------------------------------------------

/// ITA38 (test 6): on the Legion, Direct is preferred over Static (both per-LED), with the
/// brightness set to its maximum.
#[test]
fn test_ita38_plan_direct_preferred_with_max_brightness() {
    let c = fixtures::legion(4);
    match choose_plan(&c) {
        Plan::PerLed {
            mode_index,
            mode,
            led_count,
        } => {
            assert_eq!(mode_index, fixtures::LEGION_DIRECT);
            assert_eq!(mode.name, b"Direct");
            assert_eq!(mode.brightness, 9, "brightness set to brightness_max");
            assert_eq!(led_count, 105);
            let mut expected = c.modes[fixtures::LEGION_DIRECT].clone();
            expected.brightness = 9;
            assert_eq!(mode, expected, "only the brightness changes");
        }
        other => panic!("{other:?}"),
    }
}

/// ITA38 (test 6): `Direct` is matched ASCII case-insensitively, before any other per-LED
/// mode; without one, the first per-LED mode is used.
#[test]
fn test_ita38_plan_direct_case_insensitive_then_first_per_led() {
    match choose_plan(&fixtures::two_per_led_modes()) {
        Plan::PerLed { mode_index, .. } => assert_eq!(mode_index, 1),
        other => panic!("{other:?}"),
    }
    let mut c = fixtures::two_per_led_modes();
    c.modes[1].name = b"Spectrum".to_vec();
    match choose_plan(&c) {
        Plan::PerLed { mode_index, .. } => assert_eq!(mode_index, 0),
        other => panic!("{other:?}"),
    }
}

/// ITA38 (test 6): a mode qualifies as per-LED only with the flag **and** the per-LED colour
/// mode; a mode without brightness keeps its brightness.
#[test]
fn test_ita38_plan_per_led_needs_flag_and_color_mode() {
    let mut c = fixtures::g502();
    match choose_plan(&c) {
        Plan::PerLed {
            mode_index, mode, ..
        } => {
            assert_eq!(mode_index, fixtures::G502_DIRECT);
            assert_eq!(mode, c.modes[fixtures::G502_DIRECT], "no brightness flag");
        }
        other => panic!("{other:?}"),
    }
    c.modes[fixtures::G502_DIRECT].color_mode = MODE_COLORS_MODE_SPECIFIC;
    assert!(
        matches!(choose_plan(&c), Plan::ModeColor { .. }),
        "flag without the per-LED colour mode does not qualify"
    );
    let mut c = fixtures::g502();
    c.modes[fixtures::G502_DIRECT].flags = 0;
    assert!(matches!(choose_plan(&c), Plan::ModeColor { .. }));
}

/// ITA38 (test 6, owner QL1): a Static-only device gets the mode-colour plan (1 Hz pulse);
/// `Static` is preferred over another mode-specific mode.
#[test]
fn test_ita38_plan_static_fallback() {
    match choose_plan(&fixtures::static_only()) {
        Plan::ModeColor { mode_index, mode } => {
            assert_eq!(mode_index, fixtures::STATIC_ONLY_STATIC);
            assert_eq!(mode.name, b"Static");
        }
        other => panic!("{other:?}"),
    }
    let mut c = fixtures::g502();
    c.modes.remove(fixtures::G502_DIRECT);
    // Now: Off, Static, Cycle, Breathing; move Breathing first.
    let breathing = c.modes.pop().unwrap();
    c.modes.insert(0, breathing);
    c.active_mode = 0;
    match choose_plan(&c) {
        Plan::ModeColor { mode_index, .. } => assert_eq!(c.modes[mode_index].name, b"Static"),
        other => panic!("{other:?}"),
    }
}

/// ITA38 (test 6): a device with 0 LEDs (the receiver) is skipped, even with a Direct mode.
#[test]
fn test_ita38_plan_zero_leds_skipped() {
    assert_eq!(choose_plan(&fixtures::receiver()), Plan::Skip);
    let mut c = fixtures::no_qualifying_mode();
    c.leds.clear();
    c.colors.clear();
    assert_eq!(choose_plan(&c), Plan::Skip);
}

/// ITA38 (test 6): `SETCUSTOMMODE` is planned only when no mode qualifies and LEDs exist;
/// after the re-read, an active mode that still does not qualify is skipped.
#[test]
fn test_ita38_plan_custom_mode_only_without_qualifying_mode() {
    assert_eq!(
        choose_plan(&fixtures::no_qualifying_mode()),
        Plan::CustomMode
    );
    for c in [
        fixtures::legion(4),
        fixtures::g502(),
        fixtures::static_only(),
    ] {
        assert_ne!(choose_plan(&c), Plan::CustomMode);
    }
    assert_eq!(
        plan_after_custom_mode(&fixtures::no_qualifying_mode()),
        Plan::Skip
    );
    let mut c = fixtures::no_qualifying_mode();
    c.modes.push(mode(
        "Custom",
        MODE_FLAG_HAS_PER_LED_COLOR,
        MODE_COLORS_PER_LED,
    ));
    c.active_mode = 1;
    match plan_after_custom_mode(&c) {
        Plan::PerLed {
            mode_index,
            led_count,
            ..
        } => assert_eq!((mode_index, led_count), (1, 4)),
        other => panic!("{other:?}"),
    }
    let mut c = fixtures::no_qualifying_mode();
    c.modes.push(mode(
        "Static",
        MODE_FLAG_HAS_MODE_SPECIFIC_COLOR,
        MODE_COLORS_MODE_SPECIFIC,
    ));
    c.active_mode = 1;
    assert!(matches!(
        plan_after_custom_mode(&c),
        Plan::ModeColor { mode_index: 1, .. }
    ));
}

/// ITA38/ITA39 (tests 6 and 8): the pattern of a device: strobe by default for per-LED,
/// pulse for mode-colour (a `strobe` override there is a pulse), overrides otherwise win,
/// nothing for a skipped device.
#[test]
fn test_ita38_effective_pattern() {
    let per_led = choose_plan(&fixtures::legion(4));
    let mode_color = choose_plan(&fixtures::static_only());
    assert_eq!(effective_pattern(&per_led, None), Some(Pattern::Strobe));
    assert_eq!(
        effective_pattern(&per_led, Some(Pattern::Pulse)),
        Some(Pattern::Pulse)
    );
    assert_eq!(
        effective_pattern(&per_led, Some(Pattern::Steady)),
        Some(Pattern::Steady)
    );
    assert_eq!(effective_pattern(&mode_color, None), Some(Pattern::Pulse));
    assert_eq!(
        effective_pattern(&mode_color, Some(Pattern::Strobe)),
        Some(Pattern::Pulse)
    );
    assert_eq!(
        effective_pattern(&mode_color, Some(Pattern::Steady)),
        Some(Pattern::Steady)
    );
    assert_eq!(effective_pattern(&Plan::Skip, Some(Pattern::Strobe)), None);
    assert_eq!(effective_pattern(&Plan::CustomMode, None), None);
}

// ---------------------------------------------------------------------------------------
// Test 7 — the schedule
// ---------------------------------------------------------------------------------------

/// ITA38 (test 7): the reduced and pulse tables come from
/// `soos_intruder::strobe::steps(true)`; `Strobe` uses the lights table `LIGHTS_STROBE_STEPS`
/// (Part 3b).
#[test]
fn test_ita38_pattern_steps_from_intruder() {
    assert!(!steps(false).is_empty());
    assert_eq!(
        pattern_steps(Pattern::Strobe, false),
        &LIGHTS_STROBE_STEPS[..]
    );
    assert_eq!(pattern_steps(Pattern::Strobe, true), steps(true));
    assert_eq!(pattern_steps(Pattern::Pulse, false), steps(true));
    assert_eq!(pattern_steps(Pattern::Pulse, true), steps(true));
    assert!(pattern_steps(Pattern::Steady, false).is_empty());
    const { assert!(STOP_POLL_MS <= 250) };
}

/// ITA38 (test 7): the step containing a time, from an origin; before the origin is step 0.
#[test]
fn test_ita38_step_position() {
    let t = pattern_steps(Pattern::Strobe, false);
    let at = |now| step_position(t, 1000, now);
    assert_eq!(
        at(1000),
        StepPosition {
            index: 0,
            on: true,
            ends_at_ms: 1150
        }
    );
    assert_eq!(
        at(1149),
        StepPosition {
            index: 0,
            on: true,
            ends_at_ms: 1150
        }
    );
    assert_eq!(
        at(1150),
        StepPosition {
            index: 1,
            on: false,
            ends_at_ms: 1300
        }
    );
    assert_eq!(
        at(1650),
        StepPosition {
            index: 4,
            on: true,
            ends_at_ms: 1750
        }
    );
    assert_eq!(
        at(1750),
        StepPosition {
            index: 5,
            on: false,
            ends_at_ms: 2500
        }
    );
    assert_eq!(
        at(2500),
        StepPosition {
            index: 6,
            on: true,
            ends_at_ms: 2650
        }
    );
    assert_eq!(
        at(999),
        StepPosition {
            index: 0,
            on: true,
            ends_at_ms: 1150
        }
    );
    let r = steps(true);
    assert_eq!(
        step_position(r, 0, 1500),
        StepPosition {
            index: 3,
            on: false,
            ends_at_ms: 2000
        }
    );
    let far = step_position(t, 0, u64::MAX);
    assert!(far.ends_at_ms >= far.index.min(1));
}

/// ITA38 (test 7): with an injected clock, the frames follow the lights table
/// `LIGHTS_STROBE_STEPS` (Part 3b): red on even steps, black on odd, one frame per step, and
/// the driver wakes at every boundary 150/300/450/600/750/1500/…; `UPDATEMODE` to Direct
/// (brightness 9) comes first.
#[test]
fn test_ita38_strobe_frames_follow_steps_with_injected_clock() {
    let server = FakeServer::start(vec![fixtures::legion(4)]);
    let stop = Arc::new(AtomicBool::new(false));
    let clock = FakeClock::new(3000, &stop);
    let plan = choose_plan(&fixtures::legion(4));
    let out = run_driver(
        &spec(&server, 0, plan, Pattern::Strobe, false),
        &clock,
        &stop,
    );
    assert_eq!(out, DriverOutcome::Stopped);
    let expected = boundaries(pattern_steps(Pattern::Strobe, false), 3000);
    assert_eq!(expected.len(), 12);
    assert!(wait_packets(&server, 0, ID_UPDATELEDS, 12));
    let packets = server.packets();
    let got: Vec<bool> = strobe_frames(&packets, 0).iter().map(|f| f.1).collect();
    assert_eq!(got, expected.iter().map(|b| b.1).collect::<Vec<_>>());
    assert_eq!(
        frames(&packets, 0).len(),
        12,
        "no frame other than the strobe frames"
    );
    assert!(frames(&packets, 0).iter().all(|f| f.1.len() == 105));

    let deadlines = clock.deadlines();
    assert!(deadlines.windows(2).all(|w| w[0] <= w[1]), "{deadlines:?}");
    for (b, _) in expected.iter().skip(1) {
        assert!(
            deadlines.contains(b),
            "wakes at boundary {b}: {deadlines:?}"
        );
    }
    assert!(deadlines.contains(&3000));
    let intervals: Vec<u64> = expected.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert_eq!(intervals[..6], [150, 150, 150, 150, 150, 750]);

    let first_mode = packets
        .iter()
        .position(|p| p.device == 0 && p.id == ID_UPDATEMODE)
        .unwrap();
    let first_frame = packets
        .iter()
        .position(|p| p.device == 0 && p.id == ID_UPDATELEDS)
        .unwrap();
    assert!(
        first_mode < first_frame,
        "UPDATEMODE before the first frame"
    );
    let (index, m) = packets[first_mode].update_mode(4).unwrap();
    assert_eq!(index, fixtures::LEGION_DIRECT as i32);
    assert_eq!(m.brightness, 9);
}

/// ITA38 (test 7): with reduced motion the strobe follows `steps(true)`: 500/500.
#[test]
fn test_ita38_reduced_strobe_follows_one_hertz() {
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let stop = Arc::new(AtomicBool::new(false));
    let clock = FakeClock::new(2000, &stop);
    let plan = choose_plan(&fixtures::wooting());
    assert_eq!(
        run_driver(
            &spec(&server, 0, plan, Pattern::Strobe, true),
            &clock,
            &stop
        ),
        DriverOutcome::Stopped
    );
    assert!(wait_packets(&server, 0, ID_UPDATELEDS, 4));
    let got: Vec<bool> = strobe_frames(&server.packets(), 0)
        .iter()
        .map(|f| f.1)
        .collect();
    assert_eq!(got, [true, false, true, false]);
    let deadlines = clock.deadlines();
    for b in [500, 1000, 1500, 2000] {
        assert!(deadlines.contains(&b), "{deadlines:?}");
    }
    assert!(
        !deadlines.contains(&150),
        "no strobe boundary: {deadlines:?}"
    );
}

/// ITA38 (test 7, QL1): a mode-colour device pulses at 1 Hz through `UPDATEMODE` with its
/// colours red, then black.
#[test]
fn test_ita38_mode_color_device_pulses_through_update_mode() {
    let server = FakeServer::start(vec![fixtures::static_only()]);
    let stop = Arc::new(AtomicBool::new(false));
    let clock = FakeClock::new(2000, &stop);
    let plan = choose_plan(&fixtures::static_only());
    assert_eq!(
        run_driver(
            &spec(&server, 0, plan, Pattern::Pulse, false),
            &clock,
            &stop
        ),
        DriverOutcome::Stopped
    );
    assert!(wait_packets(&server, 0, ID_UPDATEMODE, 4));
    let packets = server.packets();
    let updates: Vec<(i32, Vec<u32>)> = of(&packets, 0, ID_UPDATEMODE)
        .iter()
        .map(|p| {
            let (i, m) = p.update_mode(4).unwrap();
            (i, m.colors)
        })
        .collect();
    assert!(updates
        .iter()
        .all(|u| u.0 == fixtures::STATIC_ONLY_STATIC as i32));
    let pulses: Vec<bool> = updates
        .iter()
        .filter(|u| {
            !u.1.is_empty() && (u.1.iter().all(|c| *c == RED) || u.1.iter().all(|c| *c == BLACK))
        })
        .map(|u| u.1[0] == RED)
        .collect();
    assert_eq!(dedup(&pulses), [true, false, true, false]);
    assert!(
        frames(&packets, 0).is_empty(),
        "no UPDATELEDS on a mode-colour device"
    );
    assert!(clock.deadlines().contains(&500));
    assert!(!clock.deadlines().contains(&150));
}

/// ITA39 (test 8): `steady` sends one red frame and nothing until the end.
#[test]
fn test_ita39_steady_sends_one_red_frame() {
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let stop = Arc::new(AtomicBool::new(false));
    let clock = FakeClock::new(3000, &stop);
    let plan = choose_plan(&fixtures::wooting());
    assert_eq!(
        run_driver(
            &spec(&server, 0, plan, Pattern::Steady, false),
            &clock,
            &stop
        ),
        DriverOutcome::Stopped
    );
    assert!(wait_packets(&server, 0, ID_UPDATELEDS, 1));
    thread::sleep(Duration::from_millis(100));
    let f = frames(&server.packets(), 0);
    assert_eq!(f.len(), 1, "one frame only");
    assert!(f[0].1.iter().all(|c| *c == RED));
}

/// ITA38 (test 7): a late wake (the 300 ms deadline returns at 650 ms, inside step 4
/// `[600, 750)`) skips to the current step: no frame for steps 2 and 3, no catch-up burst.
#[test]
fn test_ita38_late_wake_skips_to_current_step() {
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let stop = Arc::new(AtomicBool::new(false));
    let clock = FakeClock::new(1600, &stop);
    clock.late.lock().unwrap().insert(300, 650);
    let plan = choose_plan(&fixtures::wooting());
    assert_eq!(
        run_driver(
            &spec(&server, 0, plan, Pattern::Strobe, false),
            &clock,
            &stop
        ),
        DriverOutcome::Stopped
    );
    assert!(wait_packets(&server, 0, ID_UPDATELEDS, 5));
    thread::sleep(Duration::from_millis(100));
    let got: Vec<bool> = strobe_frames(&server.packets(), 0)
        .iter()
        .map(|f| f.1)
        .collect();
    // Steps 0 (on), 1 (off), then 4 (on, current at 650), 5 (off), 6 (on at 1500).
    assert_eq!(got, [true, false, true, false, true]);
    let deadlines = clock.deadlines();
    assert!(
        deadlines.contains(&750),
        "next deadline is the end of step 4: {deadlines:?}"
    );
    assert!(
        !deadlines.contains(&450) && !deadlines.contains(&600),
        "{deadlines:?}"
    );
}

// ---------------------------------------------------------------------------------------
// Test 8 — server guard (driver half)
// ---------------------------------------------------------------------------------------

/// ITA39 (test 8): a server-closed connection (as after a size refusal) gives one reconnect
/// and retry; the driver then keeps strobing.
#[test]
fn test_ita39_closed_connection_reconnects_once_then_continues() {
    let mut b = Behaviour::default();
    b.close_on_red_frame.insert(0, 1);
    let server = FakeServer::with(vec![fixtures::wooting()], b);
    let stop = Arc::new(AtomicBool::new(false));
    let clock = FakeClock::new(3020, &stop);
    let plan = choose_plan(&fixtures::wooting());
    assert_eq!(
        run_driver(
            &spec(&server, 0, plan, Pattern::Strobe, false),
            &clock,
            &stop
        ),
        DriverOutcome::Stopped
    );
    assert!(wait_packets(&server, 0, ID_UPDATELEDS, 6));
    assert_eq!(server.connections(), 2, "exactly one reconnect");
    let reds = strobe_frames(&server.packets(), 0)
        .iter()
        .filter(|f| f.1)
        .count();
    assert!(
        reds >= 6,
        "the strobe continues after the reconnect ({reds})"
    );
}

/// ITA39 (test 8): a second failure after the reconnect drops the device.
#[test]
fn test_ita39_second_failure_drops_the_device() {
    let mut b = Behaviour::default();
    b.close_on_red_frame.insert(0, usize::MAX);
    let server = FakeServer::with(vec![fixtures::wooting()], b);
    let stop = Arc::new(AtomicBool::new(false));
    let clock = FakeClock::new(60_000, &stop);
    let plan = choose_plan(&fixtures::wooting());
    let started = Instant::now();
    assert_eq!(
        run_driver(
            &spec(&server, 0, plan, Pattern::Strobe, false),
            &clock,
            &stop
        ),
        DriverOutcome::Dropped
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(!stop.load(Ordering::SeqCst), "dropped before any stop");
    thread::sleep(Duration::from_millis(100));
    assert_eq!(server.connections(), 2, "one reconnect, then dropped");
}

/// ITA39 (test 8): an unreachable server drops the device without hanging.
#[test]
fn test_ita39_unreachable_server_drops_quickly() {
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let mut s = spec(
        &server,
        0,
        choose_plan(&fixtures::wooting()),
        Pattern::Strobe,
        false,
    );
    drop(server);
    s.endpoint.port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let stop = Arc::new(AtomicBool::new(false));
    let clock = FakeClock::new(60_000, &stop);
    let started = Instant::now();
    assert_eq!(run_driver(&s, &clock, &stop), DriverOutcome::Dropped);
    assert!(started.elapsed() < Duration::from_secs(2));
}

/// ITA39 (test 8): one stalled device connection (its negotiation answered 1.6 s late) does
/// not delay another device's frames; the stalled one then joins at the current step
/// without a catch-up burst.
#[test]
fn test_ita39_stalled_device_does_not_delay_another() {
    let mut b = Behaviour::default();
    b.delay_protocol_reply_ms.insert(0, 1600);
    let server = Arc::new(FakeServer::with(
        vec![fixtures::wooting(), fixtures::legion(4)],
        b,
    ));
    let clock: Arc<SystemClock> = Arc::new(SystemClock::new());
    let origin = clock.now_ms();
    let t0 = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::new();
    for (device, c) in [(0u32, fixtures::wooting()), (1u32, fixtures::legion(4))] {
        let mut s = spec(&server, device, choose_plan(&c), Pattern::Strobe, false);
        s.origin_ms = origin;
        let (clock, stop) = (Arc::clone(&clock), Arc::clone(&stop));
        handles.push(thread::spawn(move || run_driver(&s, clock.as_ref(), &stop)));
        // Spawn order fixes the accept order: device 0 gets connection 0 (stalled).
        thread::sleep(Duration::from_millis(50));
    }
    thread::sleep(Duration::from_millis(3300));
    stop.store(true, Ordering::SeqCst);
    for h in handles {
        assert_eq!(h.join().unwrap(), DriverOutcome::Stopped);
    }
    let packets = server.packets();
    let rel = |d: u32| -> Vec<u128> {
        strobe_frames(&packets, d)
            .iter()
            .map(|f| f.0.duration_since(t0).as_millis())
            .collect()
    };
    let fast = rel(1);
    let slow = rel(0);
    assert!(
        fast.iter().filter(|t| **t < 1500).count() >= 5,
        "the healthy device strobes during the stall: {fast:?}"
    );
    assert!(slow.iter().all(|t| *t >= 1500), "stalled device: {slow:?}");
    assert!(!slow.is_empty(), "the stalled device joins after the stall");
    // After its first (joining) frame, every frame of the stalled device sits on a distinct
    // step boundary of the shared grid: no catch-up burst.
    // The grid includes the boundary at 3300 ms: a frame sent there races the stop raised
    // after the 3300 ms sleep.
    let grid: Vec<u128> = boundaries(pattern_steps(Pattern::Strobe, false), 3301)
        .iter()
        .map(|b| u128::from(b.0))
        .collect();
    let mut used = Vec::new();
    for t in &slow[1..] {
        let k = grid
            .iter()
            .position(|b| *t + 5 >= *b && *t <= *b + 45)
            .unwrap_or_else(|| panic!("frame at {t} ms is off the grid: {slow:?}"));
        assert!(!used.contains(&k), "two frames for one step: {slow:?}");
        used.push(k);
    }
}

/// ITA38 (test 7): two devices driven from one origin stay in step: both send each step's
/// frame within a few tens of ms of the same boundary.
#[test]
fn test_ita38_two_devices_stay_in_step() {
    let server = Arc::new(FakeServer::start(vec![
        fixtures::wooting(),
        fixtures::legion(4),
    ]));
    let clock: Arc<SystemClock> = Arc::new(SystemClock::new());
    let origin = clock.now_ms();
    let t0 = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::new();
    for (device, c) in [(0u32, fixtures::wooting()), (1u32, fixtures::legion(4))] {
        let mut s = spec(&server, device, choose_plan(&c), Pattern::Strobe, false);
        s.origin_ms = origin;
        let (clock, stop) = (Arc::clone(&clock), Arc::clone(&stop));
        handles.push(thread::spawn(move || run_driver(&s, clock.as_ref(), &stop)));
    }
    thread::sleep(Duration::from_millis(3200));
    stop.store(true, Ordering::SeqCst);
    for h in handles {
        assert_eq!(h.join().unwrap(), DriverOutcome::Stopped);
    }
    let packets = server.packets();
    for (b, on) in boundaries(pattern_steps(Pattern::Strobe, false), 3000)
        .into_iter()
        .filter(|b| b.0 >= 150)
    {
        let target = u128::from(b);
        for d in [0u32, 1] {
            let hit = strobe_frames(&packets, d).iter().any(|f| {
                let t = f.0.duration_since(t0).as_millis();
                f.1 == on && t + 5 >= target && t <= target + 45
            });
            assert!(hit, "device {d} has no {on} frame at boundary {b}");
        }
    }
}

// ---------------------------------------------------------------------------------------
// Part 3b — test 1 (lights rhythm) and test 5b (transitions only)
// ---------------------------------------------------------------------------------------

/// ITA49 (Part 3b test 1): the lights strobe table is `[150,150,150,150,150,750]` (on/off
/// alternating, on first) summing to `LIGHTS_STROBE_PERIOD_MS` = 1500; `pattern_steps`
/// returns it for the full-motion strobe, and the shared 1 Hz pulse for reduced motion and
/// `Pulse`; the vignette table `soos_intruder::strobe::steps(false)` is untouched.
#[test]
fn test_ita49_lights_strobe_table() {
    assert_eq!(LIGHTS_FLASH_ON_MS, 150);
    assert_eq!(LIGHTS_FLASH_OFF_MS, 150);
    assert_eq!(LIGHTS_LAST_OFF_MS, 750);
    assert_eq!(LIGHTS_STROBE_PERIOD_MS, 1500);
    assert_eq!(
        LIGHTS_STROBE_STEPS,
        [
            (true, 150),
            (false, 150),
            (true, 150),
            (false, 150),
            (true, 150),
            (false, 750)
        ]
    );
    let sum: u64 = LIGHTS_STROBE_STEPS.iter().map(|s| s.1).sum();
    assert_eq!(sum, LIGHTS_STROBE_PERIOD_MS);

    assert_eq!(
        pattern_steps(Pattern::Strobe, false),
        &LIGHTS_STROBE_STEPS[..]
    );
    assert_eq!(pattern_steps(Pattern::Strobe, true), steps(true));
    assert_eq!(pattern_steps(Pattern::Pulse, false), steps(true));
    assert_eq!(pattern_steps(Pattern::Pulse, true), steps(true));
    assert!(pattern_steps(Pattern::Steady, false).is_empty());

    // The vignette keeps its own table (60 ms on/off ×3 + 400 ms pause, 760 ms period).
    let vignette: Vec<u64> = steps(false).iter().map(|s| s.1).collect();
    assert_eq!(vignette, [60, 60, 60, 60, 60, 460]);
    let vignette_on: Vec<bool> = steps(false).iter().map(|s| s.0).collect();
    assert_eq!(vignette_on, [true, false, true, false, true, false]);
}

/// ITA49 (Part 3b test 1): at most three rising edges (off → on) in every 1000 ms window of
/// the lights strobe, checked exhaustively at 1 ms resolution over two periods through
/// `step_position`.
#[test]
fn test_ita49_lights_strobe_at_most_three_flashes_per_second() {
    let table = pattern_steps(Pattern::Strobe, false);
    let period: u64 = table.iter().map(|s| s.1).sum();
    let horizon = 2 * period + 1000;
    let on: Vec<bool> = (0..horizon)
        .map(|t| step_position(table, 0, t).on)
        .collect();
    let rising: Vec<bool> = (0..horizon)
        .map(|t| on[t as usize] && (t == 0 || !on[t as usize - 1]))
        .collect();
    for start in 0..2 * period {
        let count = rising[start as usize..(start + 1000) as usize]
            .iter()
            .filter(|r| **r)
            .count();
        assert!(
            count <= 3,
            "{count} flashes in the window starting at {start} ms"
        );
    }
    // A full burst of three flashes does fit in one second (the limit is reached, not
    // undershot by a slower table).
    assert_eq!(rising[..1000].iter().filter(|r| **r).count(), 3);
}

/// ITA50 (Part 3b test 5b): transitions only, on the injected clock. With spurious early
/// wakes every 10 ms, the driver on the Legion plan sends exactly one `UPDATELEDS` per
/// boundary of the lights strobe table and no other change packet after its
/// `UPDATEMODE(Direct)`; the same for the 1 Hz pulse table.
#[test]
fn test_ita50_transitions_only_with_spurious_wakes() {
    for (pattern, expected_frames) in [(Pattern::Strobe, 12usize), (Pattern::Pulse, 6)] {
        let server = FakeServer::start(vec![fixtures::legion(4)]);
        let stop = Arc::new(AtomicBool::new(false));
        let mut clock = FakeClock::new(3000, &stop);
        clock.early_wake_ms = Some(10);
        let plan = choose_plan(&fixtures::legion(4));
        assert_eq!(
            run_driver(&spec(&server, 0, plan, pattern, false), &clock, &stop),
            DriverOutcome::Stopped
        );
        let expected = boundaries(pattern_steps(pattern, false), 3000);
        assert_eq!(expected.len(), expected_frames, "{pattern:?}");
        assert!(wait_packets(&server, 0, ID_UPDATELEDS, expected.len()));
        thread::sleep(Duration::from_millis(100));
        let packets = server.packets();
        let got: Vec<bool> = frames(&packets, 0)
            .iter()
            .map(|(_, c)| {
                assert!(c.iter().all(|x| *x == RED) || c.iter().all(|x| *x == BLACK));
                c[0] == RED
            })
            .collect();
        assert_eq!(
            got,
            expected.iter().map(|b| b.1).collect::<Vec<_>>(),
            "{pattern:?}: one frame per boundary, nothing else"
        );
        let modes = of(&packets, 0, ID_UPDATEMODE);
        assert_eq!(modes.len(), 1, "{pattern:?}: one UPDATEMODE(Direct) only");
        assert_eq!(
            modes[0].update_mode(4).unwrap().0,
            fixtures::LEGION_DIRECT as i32
        );
        let direct_at = packets
            .iter()
            .position(|p| p.device == 0 && p.id == ID_UPDATEMODE)
            .unwrap();
        let after: Vec<u32> = packets[direct_at + 1..]
            .iter()
            .filter(|p| p.device == 0 && p.id != common::fake_server::ID_PROTOCOL)
            .filter(|p| p.id != common::fake_server::ID_DATA)
            .map(|p| p.id)
            .collect();
        assert!(
            after.iter().all(|id| *id == ID_UPDATELEDS),
            "{pattern:?}: no other change packet: {after:?}"
        );
        // The spurious wakes really happened: many more sleeps than boundaries.
        assert!(clock.deadlines().len() > 2 * expected.len());
    }
}
