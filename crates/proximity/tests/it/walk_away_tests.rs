//! PXY23: the walk-away timer (GitHub #683, ADR 2026-12-12 "Proximity Gate and Walk-Away Lock"):
//! fires once per departure, never within the delay of the last `Near`, never on `Uncertain` or
//! an unavailable adapter, and only after `Near` was seen.

use proptest::prelude::*;
use soos_proximity::{
    AdapterHealth, ProximityState, WalkAwayTimer, DEFAULT_WALK_AWAY_DELAY_S, MAX_WALK_AWAY_DELAY_S,
    MIN_WALK_AWAY_DELAY_S,
};

const NEAR: ProximityState = ProximityState::Near;
const AWAY: ProximityState = ProximityState::Away;
const UNCERTAIN: ProximityState = ProximityState::Uncertain;
const OK: AdapterHealth = AdapterHealth::Working;

fn timer(delay_s: u64) -> WalkAwayTimer {
    WalkAwayTimer::new(delay_s).expect("delay in range")
}

/// PXY23: the delay bounds and default.
#[test]
fn test_pxy23_delay_bounds() {
    assert_eq!(MIN_WALK_AWAY_DELAY_S, 10);
    assert_eq!(MAX_WALK_AWAY_DELAY_S, 600);
    assert_eq!(DEFAULT_WALK_AWAY_DELAY_S, 30);
    for ok in [10, 30, 600] {
        assert_eq!(WalkAwayTimer::new(ok).unwrap().delay_ms(), ok * 1000);
    }
    for bad in [0, 1, 9, 601, u64::MAX] {
        assert!(WalkAwayTimer::new(bad).is_none(), "{bad}");
    }
}

/// PXY23: Near, then Away held for the delay, fires exactly once; never before the delay.
#[test]
fn test_pxy23_fires_once_after_the_delay() {
    let mut t = timer(30);
    assert!(!t.observe(0, NEAR, OK));
    assert!(!t.observe(1_000, AWAY, OK));
    assert!(!t.observe(30_999, AWAY, OK), "before the delay");
    assert!(t.observe(31_000, AWAY, OK), "at the delay");
    for now in [31_001, 40_000, 1_000_000] {
        assert!(!t.observe(now, AWAY, OK), "never twice for one departure");
    }
}

/// PXY23: a return to Near re-arms; the next departure fires again.
#[test]
fn test_pxy23_rearms_on_near() {
    let mut t = timer(10);
    t.observe(0, NEAR, OK);
    t.observe(1_000, AWAY, OK);
    assert!(t.observe(11_000, AWAY, OK));
    assert!(!t.observe(12_000, NEAR, OK));
    assert!(!t.observe(13_000, AWAY, OK));
    assert!(!t.observe(22_999, AWAY, OK));
    assert!(t.observe(23_000, AWAY, OK));
}

/// PXY23: without a `Near` first (daemon start with the phone away), nothing fires.
#[test]
fn test_pxy23_needs_near_first() {
    let mut t = timer(10);
    for now in (0..100_000).step_by(1_000) {
        assert!(!t.observe(now, AWAY, OK));
    }
}

/// PXY23: `Uncertain` is not `Away`: it never fires and it restarts the away clock.
#[test]
fn test_pxy23_uncertain_is_not_away() {
    let mut t = timer(10);
    t.observe(0, NEAR, OK);
    for now in (1_000..100_000).step_by(1_000) {
        assert!(!t.observe(now, UNCERTAIN, OK));
    }
    t.observe(100_000, AWAY, OK);
    assert!(!t.observe(105_000, AWAY, OK));
    assert!(!t.observe(106_000, UNCERTAIN, OK));
    assert!(!t.observe(107_000, AWAY, OK), "the clock restarted");
    assert!(!t.observe(116_999, AWAY, OK));
    assert!(t.observe(117_000, AWAY, OK));
}

/// PXY23: an unavailable adapter never locks, even in `Away`, and restarts the away clock.
#[test]
fn test_pxy23_unavailable_adapter_never_locks() {
    for health in [
        AdapterHealth::Off,
        AdapterHealth::Missing,
        AdapterHealth::Broken,
        AdapterHealth::Unknown,
    ] {
        let mut t = timer(10);
        t.observe(0, NEAR, OK);
        for now in (1_000..100_000).step_by(1_000) {
            assert!(!t.observe(now, AWAY, health), "{health:?}");
        }
        assert!(!t.observe(100_000, AWAY, OK));
        assert!(t.observe(110_000, AWAY, OK), "{health:?}: armed was kept");
    }
}

/// PXY23: a step back in time is clamped and never shortens the delay.
#[test]
fn test_pxy23_time_step_back_is_clamped() {
    let mut t = timer(10);
    t.observe(50_000, NEAR, OK);
    t.observe(60_000, AWAY, OK);
    assert!(!t.observe(1_000, AWAY, OK));
    assert!(!t.observe(69_999, AWAY, OK));
    assert!(t.observe(70_000, AWAY, OK));
}

proptest! {
    /// PXY23 (property): over any sequence, a fire happens only in `Away` with a working
    /// adapter, at least the delay after the last `Near`, and at most once between two `Near`.
    #[test]
    fn prop_pxy23_fire_rules(
        steps in proptest::collection::vec((0u64..5_000, 0u8..3, 0u8..5), 1..200),
        delay_s in 10u64..=60,
    ) {
        let mut t = timer(delay_s);
        let mut now = 0u64;
        let mut last_near: Option<u64> = None;
        let mut fired_since_near = false;
        for (dt, s, h) in steps {
            now += dt;
            let state = [NEAR, UNCERTAIN, AWAY][usize::from(s)];
            let health = [
                AdapterHealth::Working,
                AdapterHealth::Working,
                AdapterHealth::Off,
                AdapterHealth::Broken,
                AdapterHealth::Unknown,
            ][usize::from(h)];
            let fired = t.observe(now, state, health);
            if state == NEAR && health == AdapterHealth::Working {
                last_near = Some(now);
                fired_since_near = false;
            }
            if fired {
                prop_assert_eq!(state, AWAY);
                prop_assert_eq!(health, AdapterHealth::Working);
                let near = last_near.expect("a fire needs a Near first");
                prop_assert!(now - near >= delay_s * 1000);
                prop_assert!(!fired_since_near, "never twice for one departure");
                fired_since_near = true;
            }
        }
    }
}
