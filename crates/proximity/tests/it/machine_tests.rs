//! PXY6–PXY9: `Near` / `Uncertain` / `Away` state machine with hysteresis, dwell and timeout.

use proptest::prelude::*;
use soos_proximity::{ProximityConfig, ProximityMachine, ProximityState, TransitionCause};

fn config() -> ProximityConfig {
    ProximityConfig {
        near_dbm: -65,
        away_dbm: -80,
        window: 1,
        near_dwell_ms: 2_000,
        away_dwell_ms: 10_000,
        sample_timeout_ms: 15_000,
    }
}

fn machine() -> ProximityMachine {
    ProximityMachine::new(config(), 1_000).unwrap()
}

/// PXY6: a fresh machine is `Uncertain` and grants nothing; an invalid config is refused.
#[test]
fn test_pxy6_starts_uncertain_and_refuses_invalid_config() {
    let m = machine();
    assert_eq!(m.state(), ProximityState::Uncertain);
    assert!(!m.is_near());
    let bad = ProximityConfig {
        window: 0,
        ..config()
    };
    assert!(ProximityMachine::new(bad, 0).is_err());
    let text = format!("{m:?}");
    assert!(text.contains("Uncertain"), "{text}");
}

/// PXY6: `Near` only after a strong signal held for the near dwell time.
#[test]
fn test_pxy6_near_requires_the_dwell_time() {
    let mut m = machine();
    assert_eq!(m.observe(1_000, -50), None);
    assert_eq!(m.observe(2_000, -50), None);
    assert_eq!(m.observe(2_999, -50), None);
    let t = m.observe(3_000, -50).expect("Near after 2 s");
    assert_eq!(t.from, ProximityState::Uncertain);
    assert_eq!(t.to, ProximityState::Near);
    assert_eq!(t.at_ms, 3_000);
    assert_eq!(t.cause, TransitionCause::StrongSignal);
    assert!(m.is_near());
    // A sample inside the band breaks a pending dwell.
    let mut m = machine();
    m.observe(1_000, -50);
    m.observe(2_000, -70);
    assert_eq!(m.observe(3_000, -50), None, "dwell restarted at 3 s");
    assert!(m.observe(5_000, -50).is_some());
}

/// PXY7: hysteresis: from `Near`, samples inside the band keep `Near`; `Away` needs a weak signal
/// held for the away dwell time.
#[test]
fn test_pxy7_hysteresis_and_away_dwell() {
    let mut m = machine();
    m.observe(1_000, -50);
    m.observe(3_000, -50);
    assert!(m.is_near());
    for t in (4_000..30_000).step_by(1_000) {
        assert_eq!(m.observe(t, -72), None, "band keeps Near at {t}");
    }
    assert_eq!(m.observe(30_000, -90), None);
    assert_eq!(m.observe(39_999, -90), None);
    let t = m.observe(40_000, -90).expect("Away after 10 s");
    assert_eq!(t.to, ProximityState::Away);
    assert_eq!(t.cause, TransitionCause::WeakSignal);
    // From Away, the band keeps Away.
    assert_eq!(m.observe(41_000, -72), None);
    assert_eq!(m.state(), ProximityState::Away);
}

/// PXY8: no sample for the timeout gives `Away`, once, and clears the filter.
#[test]
fn test_pxy8_no_samples_for_the_timeout_gives_away() {
    let mut m = machine();
    m.observe(1_000, -50);
    m.observe(3_000, -50);
    assert!(m.is_near());
    assert_eq!(m.tick(17_999), None);
    let t = m.tick(18_000).expect("timeout 15 s after the last sample");
    assert_eq!(t.from, ProximityState::Near);
    assert_eq!(t.to, ProximityState::Away);
    assert_eq!(t.cause, TransitionCause::NoSamples);
    assert_eq!(m.tick(60_000), None, "one transition only");
    // A fresh machine with no sample at all reaches Away after the timeout too.
    let mut fresh = machine();
    assert_eq!(fresh.tick(15_999), None);
    assert_eq!(fresh.tick(16_000).map(|t| t.to), Some(ProximityState::Away));
    // Invalid samples are not evidence of presence.
    let mut m = machine();
    assert_eq!(m.observe(10_000, 500), None);
    assert_eq!(
        m.observe(16_000, i16::MIN).map(|t| t.to),
        Some(ProximityState::Away)
    );
}

/// PXY9: an unavailable adapter (BlueZ deadline, Bluetooth off) gives `Uncertain` at once, and
/// the absence of samples while it is unavailable never becomes `Away`.
#[test]
fn test_pxy9_adapter_failure_gives_uncertain() {
    let mut m = machine();
    m.observe(1_000, -50);
    m.observe(3_000, -50);
    let t = m.adapter_unavailable(4_000).expect("Near -> Uncertain");
    assert_eq!(t.to, ProximityState::Uncertain);
    assert_eq!(t.cause, TransitionCause::AdapterUnavailable);
    assert!(!m.is_near());
    assert_eq!(m.adapter_unavailable(4_500), None);
    assert_eq!(m.tick(1_000_000), None, "no Away while the adapter is down");
    // Recovery restarts the absence clock.
    m.adapter_ready(1_000_000);
    assert_eq!(m.tick(1_014_999), None);
    assert_eq!(m.tick(1_015_000).map(|t| t.to), Some(ProximityState::Away));
    // From Away, a failure also reads Uncertain.
    assert_eq!(
        m.adapter_unavailable(1_020_000).map(|t| t.to),
        Some(ProximityState::Uncertain)
    );
    // Near needs a full dwell again after a failure.
    let mut m = machine();
    m.observe(1_000, -50);
    m.adapter_unavailable(2_000);
    assert_eq!(m.observe(3_000, -50), None);
    assert!(m.observe(5_000, -50).is_some());
}

/// PXY9: time that goes backwards is clamped: it never shortens a dwell or a timeout.
#[test]
fn test_pxy9_clock_going_backwards_is_clamped() {
    let mut m = machine();
    m.observe(10_000, -50);
    assert_eq!(m.observe(5_000, -50), None);
    assert_eq!(m.observe(11_999, -50), None);
    assert!(m.observe(12_000, -50).is_some());
    assert_eq!(m.tick(0), None);
}

#[derive(Debug, Clone)]
enum Event {
    Sample { dt: u64, rssi: i16 },
    Tick { dt: u64 },
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        (0_u64..3_000, -95_i16..-50).prop_map(|(dt, rssi)| Event::Sample { dt, rssi }),
        (0_u64..20_000).prop_map(|dt| Event::Tick { dt }),
    ]
}

proptest! {
    /// PXY6/PXY7: noisy samples around the thresholds never flap faster than the dwell time:
    /// two transitions into `Near` or `Away` are at least the smaller dwell apart.
    #[test]
    fn prop_pxy7_never_flaps_faster_than_the_dwell(
        window in 1_usize..=7,
        events in proptest::collection::vec(event(), 1..400),
    ) {
        let cfg = ProximityConfig { window, ..config() };
        let min_dwell = cfg.near_dwell_ms.min(cfg.away_dwell_ms);
        let mut m = ProximityMachine::new(cfg, 0).unwrap();
        let mut now = 0_u64;
        let mut last: Option<u64> = None;
        for e in events {
            let t = match e {
                Event::Sample { dt, rssi } => { now += dt; m.observe(now, rssi) }
                Event::Tick { dt } => { now += dt; m.tick(now) }
            };
            if let Some(t) = t {
                prop_assert_ne!(t.from, t.to);
                prop_assert_eq!(m.state(), t.to);
                if let Some(prev) = last {
                    prop_assert!(t.at_ms >= prev + min_dwell,
                        "transition at {} only {} ms after {}", t.at_ms, t.at_ms - prev, prev);
                }
                last = Some(t.at_ms);
            }
        }
    }

    /// PXY8: whatever happened before, no sample for the timeout always gives `Away`.
    #[test]
    fn prop_pxy8_silence_always_ends_away(
        events in proptest::collection::vec(event(), 0..200),
    ) {
        let cfg = config();
        let mut m = ProximityMachine::new(cfg, 0).unwrap();
        let mut now = 0_u64;
        for e in events {
            match e {
                Event::Sample { dt, rssi } => { now += dt; m.observe(now, rssi); }
                Event::Tick { dt } => { now += dt; m.tick(now); }
            }
        }
        m.tick(now + cfg.sample_timeout_ms);
        prop_assert_eq!(m.state(), ProximityState::Away);
    }
}
