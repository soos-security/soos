//! ABL1 (GitHub #811): the pure absence watch and the `[presence] absence_lock*` values of the
//! maximum security mode.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::time::Duration;

use proptest::prelude::*;
use soos_presence_core::absence_lock::{
    AbsenceLockConfig, AbsenceLockMode, AbsenceWatch, MissCause, WatchDecision, WatchSample,
    ABSENCE_LOCK_ACTION_TIMEOUT_MS, DEFAULT_ABSENCE_LOCK_DELAY_S, MAX_ABSENCE_LOCK_DELAY_S,
    MIN_ABSENCE_LOCK_DELAY_S,
};
use soos_presence_core::session_state::SessionId;

const S: u64 = 1_000_000_000;
const UID: u32 = 1000;

fn sid(raw: &str) -> SessionId {
    SessionId::parse(raw).unwrap()
}

fn watch_8s() -> AbsenceWatch {
    AbsenceWatch::new(Duration::from_secs(8))
}

const MISS: WatchSample = WatchSample::Missed(MissCause::Absent);

#[test]
fn test_abl1_mode_parses_exactly_off_and_on() {
    assert_eq!(AbsenceLockMode::parse("off"), Some(AbsenceLockMode::Off));
    assert_eq!(AbsenceLockMode::parse("on"), Some(AbsenceLockMode::On));
    for refused in [
        "", "On", "OFF", "true", "false", "yes", " on", "on ", "maximum",
    ] {
        assert_eq!(AbsenceLockMode::parse(refused), None, "{refused:?}");
    }
    assert_eq!(AbsenceLockMode::default(), AbsenceLockMode::Off);
    assert_eq!(AbsenceLockMode::On.as_str(), "on");
    assert_eq!(AbsenceLockMode::Off.as_str(), "off");
}

#[test]
fn test_abl1_config_defaults_and_delay_range() {
    let config = AbsenceLockConfig::default();
    assert_eq!(config.mode, AbsenceLockMode::Off, "off by default");
    assert_eq!(config.delay_s, DEFAULT_ABSENCE_LOCK_DELAY_S);
    assert_eq!(DEFAULT_ABSENCE_LOCK_DELAY_S, 8);
    assert_eq!(
        (MIN_ABSENCE_LOCK_DELAY_S, MAX_ABSENCE_LOCK_DELAY_S),
        (3, 120)
    );
    assert_eq!(ABSENCE_LOCK_ACTION_TIMEOUT_MS, 3000);
    assert!(config.watch().is_none(), "off runs no watch");
    for delay_s in [3, 8, 60, 120] {
        for mode in [AbsenceLockMode::Off, AbsenceLockMode::On] {
            assert!(AbsenceLockConfig { mode, delay_s }.validate().is_ok());
        }
    }
    for delay_s in [0, 1, 2, 121, 3600, u64::MAX] {
        for mode in [AbsenceLockMode::Off, AbsenceLockMode::On] {
            let err = AbsenceLockConfig { mode, delay_s }
                .validate()
                .unwrap_err()
                .to_string();
            assert!(err.contains("absence_lock_delay_s"), "{err}");
            if delay_s >= 121 {
                assert!(
                    !err.contains(&delay_s.to_string()),
                    "never the value: {err}"
                );
            }
        }
    }
    let on = AbsenceLockConfig {
        mode: AbsenceLockMode::On,
        delay_s: 12,
    };
    assert_eq!(on.watch().unwrap().delay(), Duration::from_secs(12));
}

#[test]
fn test_abl1_absence_longer_than_the_delay_locks_exactly_once() {
    let mut watch = watch_8s();
    assert!(watch.follow(&sid("2"), UID, 0));
    assert_eq!(watch.record(0, WatchSample::Seen), WatchDecision::Keep);
    let mut locks = 0;
    for t in 1..=40 {
        if let WatchDecision::Lock(cause) = watch.record(t * S, MISS) {
            assert_eq!(cause, MissCause::Absent);
            assert!(t >= 8, "never before the delay");
            locks += 1;
        }
    }
    assert_eq!(locks, 1, "one lock per absence");
    assert!(watch.has_fired());
}

#[test]
fn test_abl1_short_misses_under_the_delay_never_lock() {
    let mut watch = watch_8s();
    watch.follow(&sid("2"), UID, 0);
    // A miss of 7.9 s, then the owner, repeated for ten minutes.
    let mut t = 0;
    for _ in 0..75 {
        for step in 1..=79 {
            assert_eq!(watch.record(t + step * S / 10, MISS), WatchDecision::Keep);
        }
        t += 8 * S - S / 10;
        assert_eq!(watch.record(t, WatchSample::Seen), WatchDecision::Keep);
    }
    assert!(!watch.has_fired());
}

#[test]
fn test_abl1_a_new_period_counts_the_owner_as_seen_at_its_start() {
    let mut watch = watch_8s();
    assert!(watch.follow(&sid("2"), UID, 100 * S));
    assert!(!watch.follow(&sid("2"), UID, 101 * S), "same period");
    assert_eq!(watch.record(107 * S, MISS), WatchDecision::Keep);
    assert_eq!(
        watch.record(108 * S, MISS),
        WatchDecision::Lock(MissCause::Absent)
    );
}

#[test]
fn test_abl1_owner_seen_again_rearms() {
    let mut watch = watch_8s();
    watch.follow(&sid("2"), UID, 0);
    assert_eq!(
        watch.record(9 * S, WatchSample::Missed(MissCause::CameraUnavailable)),
        WatchDecision::Lock(MissCause::CameraUnavailable)
    );
    for t in 10..30 {
        assert_eq!(watch.record(t * S, MISS), WatchDecision::Keep, "fired once");
    }
    assert_eq!(
        watch.record(30 * S, WatchSample::Seen),
        WatchDecision::Rearmed
    );
    assert!(!watch.has_fired());
    assert_eq!(watch.record(37 * S, MISS), WatchDecision::Keep);
    assert_eq!(
        watch.record(38 * S, WatchSample::Missed(MissCause::PresentationAttack)),
        WatchDecision::Lock(MissCause::PresentationAttack)
    );
}

#[test]
fn test_abl1_new_session_or_owner_and_reset_start_a_new_period() {
    let mut watch = watch_8s();
    watch.follow(&sid("2"), UID, 0);
    assert_eq!(
        watch.record(9 * S, MISS),
        WatchDecision::Lock(MissCause::Absent)
    );
    // The session locked (reset) and was unlocked again: a new period, armed.
    watch.reset();
    assert!(!watch.is_following());
    assert_eq!(watch.record(10 * S, MISS), WatchDecision::Keep, "no period");
    assert!(watch.follow(&sid("2"), UID, 20 * S));
    assert_eq!(
        watch.record(28 * S, MISS),
        WatchDecision::Lock(MissCause::Absent)
    );
    assert!(watch.follow(&sid("3"), UID, 30 * S), "another session");
    assert!(!watch.has_fired());
    assert!(watch.follow(&sid("3"), 1001, 31 * S), "another owner");
}

#[test]
fn test_abl1_every_cause_counts_as_absence() {
    for cause in [
        MissCause::Absent,
        MissCause::PresentationAttack,
        MissCause::CameraUnavailable,
        MissCause::CameraUntrusted,
        MissCause::LidClosed,
        MissCause::Error,
    ] {
        let mut watch = watch_8s();
        watch.follow(&sid("2"), UID, 0);
        assert_eq!(
            watch.record(8 * S, WatchSample::Missed(cause)),
            WatchDecision::Lock(cause)
        );
        assert!(!cause.as_str().is_empty());
        assert!(cause
            .as_str()
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == '_'));
    }
}

#[test]
fn test_abl1_sample_cadence_and_clock_step_back() {
    let mut watch = watch_8s();
    assert!(!watch.sample_due(0, Duration::from_secs(2)), "no period");
    watch.follow(&sid("2"), UID, 50 * S);
    assert!(
        watch.sample_due(50 * S, Duration::from_secs(2)),
        "first sample"
    );
    watch.record(50 * S, MISS);
    assert!(!watch.sample_due(51 * S, Duration::from_secs(2)));
    assert!(watch.sample_due(52 * S, Duration::from_secs(2)));
    // A clock read older than the last seen instant never locks.
    assert_eq!(watch.record(10 * S, MISS), WatchDecision::Keep);
    assert_eq!(watch.record(0, MISS), WatchDecision::Keep);
}

proptest! {
    /// Over arbitrary sample sequences: a lock decision needs at least the delay since the
    /// owner was last seen (or the period start), and there is at most one lock between two
    /// sightings.
    #[test]
    fn prop_abl1_lock_rules(
        delay_s in MIN_ABSENCE_LOCK_DELAY_S..=MAX_ABSENCE_LOCK_DELAY_S,
        steps in proptest::collection::vec((0u64..5_000, any::<bool>()), 1..300),
    ) {
        let mut watch = AbsenceWatch::new(Duration::from_secs(delay_s));
        watch.follow(&sid("2"), UID, 0);
        let mut now = 0u64;
        let mut last_seen = 0u64;
        let mut locks_since_seen = 0;
        for (step_ms, seen) in steps {
            now += step_ms * 1_000_000;
            let sample = if seen { WatchSample::Seen } else { MISS };
            match watch.record(now, sample) {
                WatchDecision::Lock(_) => {
                    prop_assert!(now - last_seen >= delay_s * S);
                    locks_since_seen += 1;
                    prop_assert!(locks_since_seen <= 1);
                }
                WatchDecision::Rearmed | WatchDecision::Keep => {}
            }
            if seen {
                last_seen = now;
                locks_since_seen = 0;
            }
        }
    }
}
