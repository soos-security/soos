//! Contract tests of the presence attention window calibration (GitHub #686, matrix
//! PACAL1–PACAL7).
//!
//! `suggest_attention_window` centres the window on the median head pose, adds a margin of
//! the base plus twice the median absolute deviation, clamps it to the daemon bounds and
//! refuses too few or too many samples, a non-finite angle, too much spread and a head that
//! was not facing the screen.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "Contractual test suite uses direct assertions, unwrap, indexing and proptest"
)]

use proptest::prelude::*;
use soos_policy::{
    suggest_attention_window, AttentionCalibrationError, AttentionConfig, AttentionPose,
    AttentionSample, AttentionState, AttentionTracker, ATTENTION_CALIBRATION_BASE_MARGIN_DEG,
    ATTENTION_CALIBRATION_SPREAD_FACTOR, ATTENTION_PITCH_LIMIT_DEG, DEFAULT_ATTENTION_DWELL_MS,
    MAX_ATTENTION_CALIBRATION_SAMPLES, MAX_ATTENTION_CALIBRATION_SPREAD_DEG, MAX_ATTENTION_YAW_DEG,
    MIN_ATTENTION_CALIBRATION_SAMPLES, MIN_ATTENTION_YAW_DEG,
};

fn pose(yaw_deg: f32, pitch_deg: f32) -> AttentionPose {
    AttentionPose { yaw_deg, pitch_deg }
}

fn still(yaw: f32, pitch: f32, n: usize) -> Vec<AttentionPose> {
    vec![pose(yaw, pitch); n]
}

// PACAL1: the constants are sane and bounded.
#[test]
fn test_pacal1_constants_are_bounded() {
    const {
        assert!(MIN_ATTENTION_CALIBRATION_SAMPLES >= 3);
        assert!(MIN_ATTENTION_CALIBRATION_SAMPLES <= MAX_ATTENTION_CALIBRATION_SAMPLES);
        assert!(MAX_ATTENTION_CALIBRATION_SAMPLES <= 1024);
        assert!(ATTENTION_CALIBRATION_BASE_MARGIN_DEG > 0.0);
        assert!(ATTENTION_CALIBRATION_SPREAD_FACTOR >= 1.0);
        assert!(MAX_ATTENTION_CALIBRATION_SPREAD_DEG > 0.0);
        // The widest possible margin still leaves room inside the yaw bound.
        assert!(
            ATTENTION_CALIBRATION_BASE_MARGIN_DEG
                + ATTENTION_CALIBRATION_SPREAD_FACTOR * MAX_ATTENTION_CALIBRATION_SPREAD_DEG
                <= MAX_ATTENTION_YAW_DEG as f32
        );
    }
}

// PACAL2: a still owner gets a window centred on the median plus the base margin, with the
// default dwell.
#[test]
fn test_pacal2_still_owner_gets_the_median_plus_the_base_margin() {
    let cal = suggest_attention_window(&still(0.0, 8.0, 10)).unwrap();
    assert_eq!(cal.samples, 10);
    assert_eq!(cal.window.dwell_ms(), DEFAULT_ATTENTION_DWELL_MS);
    assert_eq!(cal.window.max_abs_yaw_deg(), 10);
    assert_eq!(cal.window.min_pitch_deg(), -2);
    assert_eq!(cal.window.max_pitch_deg(), 18);

    // An off-axis seat widens the symmetric yaw bound; fractional ends round outward.
    let cal = suggest_attention_window(&still(-6.5, 12.5, 10)).unwrap();
    assert_eq!(cal.window.max_abs_yaw_deg(), 17);
    assert_eq!(cal.window.min_pitch_deg(), 2);
    assert_eq!(cal.window.max_pitch_deg(), 23);

    // The spread widens the margin by twice the median absolute deviation.
    let mut samples = Vec::new();
    for _ in 0..5 {
        samples.push(pose(-2.0, 10.0));
        samples.push(pose(2.0, 10.0));
    }
    samples.push(pose(0.0, 10.0));
    let cal = suggest_attention_window(&samples).unwrap();
    // Lower median yaw is 0.0, MAD 2.0: margin 10 + 4 = 14.
    assert_eq!(cal.window.max_abs_yaw_deg(), 14);
    assert_eq!(cal.window.min_pitch_deg(), 0);
    assert_eq!(cal.window.max_pitch_deg(), 20);
}

// PACAL3: outliers do not move the median.
#[test]
fn test_pacal3_outliers_do_not_move_the_window() {
    let mut samples = still(0.0, 8.0, 8);
    samples.extend([pose(40.0, 50.0), pose(-40.0, -50.0), pose(35.0, 8.0)]);
    let cal = suggest_attention_window(&samples).unwrap();
    assert_eq!(cal.window.max_abs_yaw_deg(), 10);
    assert_eq!(cal.window.min_pitch_deg(), -2);
    assert_eq!(cal.window.max_pitch_deg(), 18);
}

// PACAL4: too few or too many samples and non-finite angles are refused.
#[test]
fn test_pacal4_sample_count_and_non_finite_angles_are_refused() {
    assert_eq!(
        suggest_attention_window(&[]),
        Err(AttentionCalibrationError::TooFewSamples { samples: 0 })
    );
    assert_eq!(
        suggest_attention_window(&still(0.0, 5.0, MIN_ATTENTION_CALIBRATION_SAMPLES - 1)),
        Err(AttentionCalibrationError::TooFewSamples {
            samples: MIN_ATTENTION_CALIBRATION_SAMPLES - 1
        })
    );
    assert!(suggest_attention_window(&still(0.0, 5.0, MIN_ATTENTION_CALIBRATION_SAMPLES)).is_ok());
    assert!(suggest_attention_window(&still(0.0, 5.0, MAX_ATTENTION_CALIBRATION_SAMPLES)).is_ok());
    assert_eq!(
        suggest_attention_window(&still(0.0, 5.0, MAX_ATTENTION_CALIBRATION_SAMPLES + 1)),
        Err(AttentionCalibrationError::TooManySamples)
    );
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut samples = still(0.0, 5.0, 10);
        samples[3] = pose(bad, 5.0);
        assert_eq!(
            suggest_attention_window(&samples),
            Err(AttentionCalibrationError::NonFinitePose)
        );
        let mut samples = still(0.0, 5.0, 10);
        samples[7] = pose(0.0, bad);
        assert_eq!(
            suggest_attention_window(&samples),
            Err(AttentionCalibrationError::NonFinitePose)
        );
    }
}

// PACAL5: too much spread is refused, never widened into a loose window.
#[test]
fn test_pacal5_too_much_spread_is_refused() {
    // Evenly spread over 40 degrees: median absolute deviation of 10 degrees.
    let spread: Vec<f32> = (-4_i8..=4).map(|i| f32::from(i) * 5.0).collect();
    let yaw_spread: Vec<AttentionPose> = spread.iter().map(|y| pose(*y, 5.0)).collect();
    assert_eq!(
        suggest_attention_window(&yaw_spread),
        Err(AttentionCalibrationError::TooMuchSpread)
    );
    let pitch_spread: Vec<AttentionPose> = spread.iter().map(|p| pose(0.0, 10.0 + p)).collect();
    assert_eq!(
        suggest_attention_window(&pitch_spread),
        Err(AttentionCalibrationError::TooMuchSpread)
    );
}

// PACAL6: a head that was not facing the screen is refused; a seat near a bound is clamped.
#[test]
fn test_pacal6_not_facing_is_refused_and_bounds_are_clamped() {
    assert_eq!(
        suggest_attention_window(&still(50.0, 5.0, 10)),
        Err(AttentionCalibrationError::NotFacingTheScreen)
    );
    assert_eq!(
        suggest_attention_window(&still(-46.0, 5.0, 10)),
        Err(AttentionCalibrationError::NotFacingTheScreen)
    );
    assert_eq!(
        suggest_attention_window(&still(0.0, 61.0, 10)),
        Err(AttentionCalibrationError::NotFacingTheScreen)
    );
    let cal = suggest_attention_window(&still(40.0, 55.0, 10)).unwrap();
    assert_eq!(cal.window.max_abs_yaw_deg(), MAX_ATTENTION_YAW_DEG);
    assert_eq!(cal.window.max_pitch_deg(), ATTENTION_PITCH_LIMIT_DEG);
    assert_eq!(cal.window.min_pitch_deg(), 45);
    let cal = suggest_attention_window(&still(0.0, -58.0, 10)).unwrap();
    assert_eq!(cal.window.min_pitch_deg(), -ATTENTION_PITCH_LIMIT_DEG);

    // The refusals name no angle.
    for e in [
        AttentionCalibrationError::NotFacingTheScreen,
        AttentionCalibrationError::TooMuchSpread,
        AttentionCalibrationError::NonFinitePose,
    ] {
        let msg = e.to_string();
        assert!(!msg.chars().any(|c| c.is_ascii_digit()), "{msg}");
    }
}

fn attends(window: AttentionConfig, p: AttentionPose) -> bool {
    let mut tracker = AttentionTracker::new(window);
    let mut state = AttentionState::Dwelling;
    let step_ms = 100_u64;
    let mut at = 1_u64;
    while at <= window.dwell_ms() + 2 * step_ms {
        state = tracker.observe(AttentionSample {
            timestamp_ns: at * 1_000_000,
            subject: Some(1000),
            pose: Some(p),
        });
        at += step_ms;
    }
    state == AttentionState::Attending
}

proptest! {
    // PACAL7: every suggestion is a configuration the daemon accepts, contains the owner's
    // median pose (the tracker attends to it), and stays within the clamped bounds.
    #[test]
    fn prop_pacal7_every_suggestion_is_valid_and_attends_to_the_median(
        yaw in -45.0_f32..=45.0,
        pitch in -60.0_f32..=60.0,
        jitter in proptest::collection::vec((-3.0_f32..=3.0, -3.0_f32..=3.0), 5..=40),
    ) {
        let samples: Vec<AttentionPose> = jitter
            .iter()
            .map(|(dy, dp)| pose(yaw + dy, (pitch + dp).clamp(-60.0, 60.0)))
            .collect();
        match suggest_attention_window(&samples) {
            Ok(cal) => {
                let w = cal.window;
                prop_assert!(AttentionConfig::new(
                    w.dwell_ms(),
                    w.max_abs_yaw_deg(),
                    w.min_pitch_deg(),
                    w.max_pitch_deg()
                )
                .is_ok());
                prop_assert!((MIN_ATTENTION_YAW_DEG..=MAX_ATTENTION_YAW_DEG)
                    .contains(&w.max_abs_yaw_deg()));
                let mut yaws: Vec<f32> = samples.iter().map(|p| p.yaw_deg).collect();
                let mut pitches: Vec<f32> = samples.iter().map(|p| p.pitch_deg).collect();
                yaws.sort_by(f32::total_cmp);
                pitches.sort_by(f32::total_cmp);
                let mid = (samples.len() - 1) / 2;
                prop_assert!(attends(w, pose(yaws[mid], pitches[mid])));
            }
            // Only a median pushed past a bound by the jitter may be refused.
            Err(e) => prop_assert_eq!(e, AttentionCalibrationError::NotFacingTheScreen),
        }
    }

    // PACAL7: arbitrary input never panics and only ever yields a valid window or a typed
    // refusal.
    #[test]
    fn prop_pacal7_suggestion_is_total(
        raw in proptest::collection::vec((any::<f32>(), any::<f32>()), 0..=130),
    ) {
        let samples: Vec<AttentionPose> = raw.iter().map(|(y, p)| pose(*y, *p)).collect();
        if let Ok(cal) = suggest_attention_window(&samples) {
            let w = cal.window;
            prop_assert!(AttentionConfig::new(
                w.dwell_ms(),
                w.max_abs_yaw_deg(),
                w.min_pitch_deg(),
                w.max_pitch_deg()
            )
            .is_ok());
        }
    }
}
