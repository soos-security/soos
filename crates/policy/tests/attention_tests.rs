//! Contract tests of GitHub #686 for the presence attention tracker (matrix PATN1–PATN4).
//!
//! The tracker returns `Attending` only after the dwell time with every sample matched to the
//! same identity and inside the head-pose window; any sample outside, a non-finite pose, an
//! identity change, a clock regression or a gap in the samples resets it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Contractual test suite uses direct assertions, unwrap, indexing and proptest"
)]

use proptest::prelude::*;
use soos_policy::{
    AttentionConfig, AttentionPose, AttentionRefusal, AttentionSample, AttentionState,
    AttentionTracker, PolicyError, ATTENTION_PITCH_LIMIT_DEG, DEFAULT_ATTENTION_DWELL_MS,
    DEFAULT_ATTENTION_MAX_PITCH_DEG, DEFAULT_ATTENTION_MAX_YAW_DEG,
    DEFAULT_ATTENTION_MIN_PITCH_DEG, MAX_ATTENTION_DWELL_MS, MAX_ATTENTION_SAMPLE_GAP_MS,
    MAX_ATTENTION_YAW_DEG, MIN_ATTENTION_DWELL_MS, MIN_ATTENTION_YAW_DEG,
};

const MS: u64 = 1_000_000;
const UID: u32 = 1000;
/// Sample period of the tests: well under `MAX_ATTENTION_SAMPLE_GAP_MS`.
const STEP_MS: u64 = 100;

fn tracker() -> AttentionTracker {
    AttentionTracker::new(AttentionConfig::default())
}

fn pose(yaw_deg: f32, pitch_deg: f32) -> Option<AttentionPose> {
    Some(AttentionPose { yaw_deg, pitch_deg })
}

fn sample(at_ms: u64, subject: Option<u32>, pose: Option<AttentionPose>) -> AttentionSample {
    AttentionSample {
        timestamp_ns: at_ms * MS,
        subject,
        pose,
    }
}

fn facing(at_ms: u64) -> AttentionSample {
    sample(at_ms, Some(UID), pose(0.0, 5.0))
}

/// Feeds facing samples every `STEP_MS` from `start_ms` to `end_ms` included, returning the
/// last state.
fn feed_facing(t: &mut AttentionTracker, start_ms: u64, end_ms: u64) -> AttentionState {
    let mut state = AttentionState::Dwelling;
    let mut at = start_ms;
    while at <= end_ms {
        state = t.observe(facing(at));
        at += STEP_MS;
    }
    state
}

// ---------------------------------------------------------------------------------------
// PATN1 — configuration bounds
// ---------------------------------------------------------------------------------------

/// PATN1: the defaults and the bounds of the configuration.
#[test]
fn test_patn_config_defaults_and_bounds() {
    assert_eq!(DEFAULT_ATTENTION_DWELL_MS, 1000);
    assert_eq!(MIN_ATTENTION_DWELL_MS, 300);
    assert_eq!(MAX_ATTENTION_DWELL_MS, 3000);
    assert_eq!(DEFAULT_ATTENTION_MAX_YAW_DEG, 20);
    assert_eq!(MIN_ATTENTION_YAW_DEG, 5);
    assert_eq!(MAX_ATTENTION_YAW_DEG, 45);
    assert_eq!(ATTENTION_PITCH_LIMIT_DEG, 60);
    assert_eq!(DEFAULT_ATTENTION_MIN_PITCH_DEG, -15);
    assert_eq!(DEFAULT_ATTENTION_MAX_PITCH_DEG, 30);
    assert_eq!(MAX_ATTENTION_SAMPLE_GAP_MS, 1000);

    let config = AttentionConfig::default();
    assert_eq!(config.dwell_ms(), DEFAULT_ATTENTION_DWELL_MS);
    assert_eq!(config.max_abs_yaw_deg(), DEFAULT_ATTENTION_MAX_YAW_DEG);
    assert_eq!(config.min_pitch_deg(), DEFAULT_ATTENTION_MIN_PITCH_DEG);
    assert_eq!(config.max_pitch_deg(), DEFAULT_ATTENTION_MAX_PITCH_DEG);
    assert_eq!(
        AttentionConfig::new(1000, 20, -15, 30).unwrap(),
        config,
        "new with the default values is the default"
    );
}

/// PATN1: every value outside its range is refused with `InvalidAttention`.
#[test]
fn test_patn_config_refuses_out_of_range_values() {
    let refused = [
        (MIN_ATTENTION_DWELL_MS - 1, 20, -15, 30),
        (0, 20, -15, 30),
        (MAX_ATTENTION_DWELL_MS + 1, 20, -15, 30),
        (1000, MIN_ATTENTION_YAW_DEG - 1, -15, 30),
        (1000, MAX_ATTENTION_YAW_DEG + 1, -15, 30),
        (1000, 20, -ATTENTION_PITCH_LIMIT_DEG - 1, 30),
        (1000, 20, -15, ATTENTION_PITCH_LIMIT_DEG + 1),
        (1000, 20, 10, 10),
        (1000, 20, 20, 10),
    ];
    for (dwell, yaw, min_pitch, max_pitch) in refused {
        assert!(
            matches!(
                AttentionConfig::new(dwell, yaw, min_pitch, max_pitch),
                Err(PolicyError::InvalidAttention { .. })
            ),
            "({dwell}, {yaw}, {min_pitch}, {max_pitch}) must be refused"
        );
    }
    let accepted = [
        (MIN_ATTENTION_DWELL_MS, MIN_ATTENTION_YAW_DEG, -60, 60),
        (MAX_ATTENTION_DWELL_MS, MAX_ATTENTION_YAW_DEG, 0, 1),
    ];
    for (dwell, yaw, min_pitch, max_pitch) in accepted {
        assert!(
            AttentionConfig::new(dwell, yaw, min_pitch, max_pitch).is_ok(),
            "({dwell}, {yaw}, {min_pitch}, {max_pitch}) must be accepted"
        );
    }
}

// ---------------------------------------------------------------------------------------
// PATN2 — dwell
// ---------------------------------------------------------------------------------------

/// PATN2: a matched face inside the window becomes `Attending` exactly at the dwell time,
/// never before.
#[test]
fn test_patn_attending_only_after_the_dwell() {
    let mut t = tracker();
    assert_eq!(t.observe(facing(10_000)), AttentionState::Dwelling);
    assert!(!t.is_attending());
    assert_eq!(
        feed_facing(&mut t, 10_100, 10_900),
        AttentionState::Dwelling,
        "900 ms is shorter than the 1000 ms dwell"
    );
    assert!(!t.is_attending());
    assert_eq!(t.observe(facing(11_000)), AttentionState::Attending);
    assert!(t.is_attending());
    assert_eq!(
        t.observe(facing(11_100)),
        AttentionState::Attending,
        "stays attending while every sample stays inside"
    );
}

/// PATN2: a single sample is never `Attending`, whatever the configuration.
#[test]
fn test_patn_single_sample_is_never_attending() {
    for dwell in [
        MIN_ATTENTION_DWELL_MS,
        DEFAULT_ATTENTION_DWELL_MS,
        MAX_ATTENTION_DWELL_MS,
    ] {
        let mut t = AttentionTracker::new(AttentionConfig::new(dwell, 20, -15, 30).unwrap());
        assert_eq!(t.observe(facing(5_000)), AttentionState::Dwelling);
        assert!(!t.is_attending());
    }
}

/// PATN2: one sample outside the window resets the dwell; it restarts from the next inside
/// sample.
#[test]
fn test_patn_sample_outside_the_window_resets() {
    let outside = [
        pose(40.0, 5.0),
        pose(-40.0, 5.0),
        pose(21.0, 5.0),
        pose(0.0, 31.0),
        pose(0.0, -16.0),
    ];
    for out in outside {
        let mut t = tracker();
        feed_facing(&mut t, 1, 801);
        assert_eq!(
            t.observe(sample(901, Some(UID), out)),
            AttentionState::Refused(AttentionRefusal::OutsideWindow),
            "{out:?}"
        );
        assert!(!t.is_attending());
        // 1001 would have been attending without the reset.
        assert_eq!(t.observe(facing(1001)), AttentionState::Dwelling, "{out:?}");
        assert_eq!(
            feed_facing(&mut t, 1101, 1901),
            AttentionState::Dwelling,
            "{out:?}: the dwell restarted at 1001"
        );
        assert_eq!(
            t.observe(facing(2001)),
            AttentionState::Attending,
            "{out:?}"
        );
    }
}

/// PATN2: the window bounds are inclusive.
#[test]
fn test_patn_window_bounds_are_inclusive() {
    for inside in [
        pose(20.0, 5.0),
        pose(-20.0, 5.0),
        pose(0.0, 30.0),
        pose(0.0, -15.0),
    ] {
        let mut t = tracker();
        assert_eq!(
            t.observe(sample(1, Some(UID), inside)),
            AttentionState::Dwelling,
            "{inside:?}"
        );
        assert_eq!(
            t.observe(sample(1001, Some(UID), inside)),
            AttentionState::Attending,
            "{inside:?}"
        );
    }
}

/// PATN2: attending is lost at once on a sample outside the window.
#[test]
fn test_patn_attending_is_lost_on_a_turned_head() {
    let mut t = tracker();
    assert_eq!(feed_facing(&mut t, 1, 1001), AttentionState::Attending);
    assert_eq!(
        t.observe(sample(1101, Some(UID), pose(45.0, 0.0))),
        AttentionState::Refused(AttentionRefusal::OutsideWindow)
    );
    assert!(!t.is_attending());
}

// ---------------------------------------------------------------------------------------
// PATN3 — identity, pose validity, clock
// ---------------------------------------------------------------------------------------

/// PATN3: a sample without a match, or matched to another identity mid-dwell, resets.
#[test]
fn test_patn_identity_change_or_no_match_resets() {
    let mut t = tracker();
    feed_facing(&mut t, 1, 801);
    assert_eq!(
        t.observe(sample(901, Some(UID + 1), pose(0.0, 0.0))),
        AttentionState::Refused(AttentionRefusal::IdentityChanged)
    );
    assert_eq!(t.observe(facing(1001)), AttentionState::Dwelling);

    let mut t = tracker();
    feed_facing(&mut t, 1, 801);
    assert_eq!(
        t.observe(sample(901, None, pose(0.0, 0.0))),
        AttentionState::Refused(AttentionRefusal::NotMatched)
    );
    assert_eq!(t.observe(facing(1001)), AttentionState::Dwelling);
}

/// PATN3: a missing or non-finite pose is refused and resets.
#[test]
fn test_patn_missing_or_non_finite_pose_is_refused() {
    let mut t = tracker();
    feed_facing(&mut t, 1, 801);
    assert_eq!(
        t.observe(sample(901, Some(UID), None)),
        AttentionState::Refused(AttentionRefusal::NoPose)
    );
    assert_eq!(t.observe(facing(1001)), AttentionState::Dwelling);

    for (yaw, pitch) in [
        (f32::NAN, 0.0),
        (0.0, f32::NAN),
        (f32::INFINITY, 0.0),
        (0.0, f32::NEG_INFINITY),
    ] {
        let mut t = tracker();
        feed_facing(&mut t, 1, 801);
        assert_eq!(
            t.observe(sample(901, Some(UID), pose(yaw, pitch))),
            AttentionState::Refused(AttentionRefusal::NonFinitePose),
            "({yaw}, {pitch})"
        );
        assert_eq!(t.observe(facing(1001)), AttentionState::Dwelling);
    }
}

/// PATN3: an unknown timestamp, a timestamp that does not advance and a gap longer than
/// `MAX_ATTENTION_SAMPLE_GAP_MS` inside a dwell all reset.
#[test]
fn test_patn_clock_problems_reset() {
    let mut t = tracker();
    feed_facing(&mut t, 1, 801);
    assert_eq!(
        t.observe(sample(0, Some(UID), pose(0.0, 0.0))),
        AttentionState::Refused(AttentionRefusal::UnknownTimestamp)
    );
    assert_eq!(t.observe(facing(1001)), AttentionState::Dwelling);

    let mut t = tracker();
    feed_facing(&mut t, 1, 801);
    assert_eq!(
        t.observe(facing(801)),
        AttentionState::Refused(AttentionRefusal::ClockRegression),
        "the same timestamp twice"
    );
    assert_eq!(t.observe(facing(901)), AttentionState::Dwelling);

    let mut t = tracker();
    feed_facing(&mut t, 1, 801);
    assert_eq!(
        t.observe(facing(500)),
        AttentionState::Refused(AttentionRefusal::ClockRegression)
    );

    let mut t = tracker();
    feed_facing(&mut t, 1, 801);
    assert_eq!(
        t.observe(facing(801 + MAX_ATTENTION_SAMPLE_GAP_MS + 1)),
        AttentionState::Refused(AttentionRefusal::SampleGap)
    );
    assert!(!t.is_attending());
    let mut t = tracker();
    feed_facing(&mut t, 1, 801);
    assert_eq!(
        t.observe(facing(801 + MAX_ATTENTION_SAMPLE_GAP_MS)),
        AttentionState::Attending,
        "a gap equal to the bound keeps the dwell"
    );
}

// ---------------------------------------------------------------------------------------
// PATN4 — properties
// ---------------------------------------------------------------------------------------

fn arb_sample() -> impl Strategy<Value = (u64, Option<u32>, Option<(f32, f32)>)> {
    (
        1u64..400,
        prop_oneof![Just(None), Just(Some(UID))],
        prop_oneof![
            Just(None),
            (-90.0f32..90.0, -60.0f32..60.0).prop_map(Some),
            Just(Some((f32::NAN, 0.0))),
        ],
    )
}

proptest! {
    /// PATN4: whatever the sequence, `Attending` implies that every sample of the last
    /// `dwell` (from the dwell start) was matched to the same identity, inside the window,
    /// with a finite pose, and that the span is at least the dwell.
    #[test]
    fn prop_patn_attending_implies_a_full_clean_dwell(
        steps in proptest::collection::vec(arb_sample(), 1..80),
    ) {
        let config = AttentionConfig::default();
        let mut t = AttentionTracker::new(config);
        let mut at_ms = 0u64;
        let mut history: Vec<(u64, bool)> = Vec::new();
        for (delta, subject, raw_pose) in steps {
            at_ms += delta;
            let p = raw_pose.map(|(yaw_deg, pitch_deg)| AttentionPose { yaw_deg, pitch_deg });
            let inside = subject == Some(UID)
                && p.is_some_and(|p| {
                    p.yaw_deg.is_finite()
                        && p.pitch_deg.is_finite()
                        && p.yaw_deg.abs() <= f32::from(config.max_abs_yaw_deg())
                        && p.pitch_deg >= f32::from(config.min_pitch_deg())
                        && p.pitch_deg <= f32::from(config.max_pitch_deg())
                });
            let state = t.observe(sample(at_ms, subject, p));
            history.push((at_ms, inside));
            if state == AttentionState::Attending {
                prop_assert!(inside);
                // Walk back over the contiguous inside run with gaps within the bound.
                let mut start = at_ms;
                let mut prev = at_ms;
                for &(ts, ok) in history.iter().rev().skip(1) {
                    if !ok || prev - ts > MAX_ATTENTION_SAMPLE_GAP_MS {
                        break;
                    }
                    start = ts;
                    prev = ts;
                }
                prop_assert!(at_ms - start >= config.dwell_ms());
            }
            if !inside {
                prop_assert!(!t.is_attending());
                prop_assert!(matches!(state, AttentionState::Refused(_)));
            }
        }
    }

    /// PATN4: a sequence shorter than the dwell is never `Attending`.
    #[test]
    fn prop_patn_shorter_than_the_dwell_is_never_attending(
        deltas in proptest::collection::vec(1u64..50, 1..19),
    ) {
        let mut t = tracker();
        let mut at_ms = 1u64;
        prop_assert_eq!(t.observe(facing(at_ms)), AttentionState::Dwelling);
        for delta in deltas {
            at_ms += delta;
            prop_assert!(at_ms - 1 < DEFAULT_ATTENTION_DWELL_MS);
            prop_assert_eq!(t.observe(facing(at_ms)), AttentionState::Dwelling);
        }
    }
}
