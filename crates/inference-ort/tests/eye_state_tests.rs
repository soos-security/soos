//! Contract tests of the eye-state backend seam of the presence intent gesture (GitHub #680,
//! ADR 2026-12-12 "Deliberate Eye Gesture as the Presence Intent Signal", amendment of
//! 2026-12-12 "Double Blink Wired Behind an Eye-State Trait"; matrix DBI17, DBI18).
//!
//! - the input is exactly the 112x112 RGB24 aligned face crop (bounded, checked before any
//!   backend work);
//! - `EyeOpenness` never prints its values in `Debug`;
//! - the mock backend: constant, timeline (phases since the first call, the last one holds) on
//!   the wall clock or on a manual clock, injected failure, call counter, restart.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::float_cmp,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Contract tests use assertions and unwrap"
)]

use std::time::Duration;

use soos_inference_ort::{
    check_eye_state_input, EyeOpenness, EyeStateEstimator, InferenceError, MockEyeStateEstimator,
    EYE_STATE_INPUT_EDGE,
};

fn crop() -> Vec<u8> {
    let edge = EYE_STATE_INPUT_EDGE as usize;
    vec![128u8; edge * edge * 3]
}

const OPEN: EyeOpenness = EyeOpenness {
    left: 0.9,
    right: 0.9,
};
const CLOSED: EyeOpenness = EyeOpenness {
    left: 0.05,
    right: 0.05,
};

/// DBI17: the input contract accepts exactly the aligned crop.
#[test]
fn test_dbi17_input_is_the_aligned_face_crop() {
    assert_eq!(EYE_STATE_INPUT_EDGE, 112);
    let edge = EYE_STATE_INPUT_EDGE;
    assert!(check_eye_state_input(crop().len(), edge, edge).is_ok());
    for (len, width, height) in [
        (crop().len() - 1, edge, edge),
        (crop().len() + 1, edge, edge),
        (0, edge, edge),
        (crop().len(), edge + 1, edge),
        (crop().len(), edge, edge - 1),
        (crop().len(), 0, 0),
        (usize::MAX, u32::MAX, u32::MAX),
    ] {
        assert!(
            check_eye_state_input(len, width, height).is_err(),
            "({len}, {width}, {height}) must be refused"
        );
    }
}

/// DBI17: `Debug` of an eye-openness value never prints the scores.
#[test]
fn test_dbi17_eye_openness_debug_is_redacted() {
    let value = EyeOpenness {
        left: 0.123_456,
        right: 0.654_321,
    };
    let text = format!("{value:?}");
    assert!(!text.contains("0.12"), "{text}");
    assert!(!text.contains("0.65"), "{text}");
    assert!(text.contains("redacted"), "{text}");
}

/// DBI18: the constant mock returns its value for a valid crop and refuses a wrong input.
#[test]
fn test_dbi18_constant_mock() {
    let mock = MockEyeStateEstimator::new_constant(OPEN);
    let edge = EYE_STATE_INPUT_EDGE;
    let value = mock.eye_openness(&crop(), edge, edge).unwrap();
    assert_eq!(value, OPEN);
    assert!(matches!(
        mock.eye_openness(&crop()[..10], edge, edge),
        Err(InferenceError::InvalidBufferSize { .. } | InferenceError::InvalidInput(_))
    ));
    assert_eq!(mock.calls(), 2, "every call is counted");
    // A non-finite value is passed through unchanged: the caller fails closed on it.
    let nan = MockEyeStateEstimator::new_constant(EyeOpenness {
        left: f32::NAN,
        right: 0.9,
    });
    assert!(nan.eye_openness(&crop(), edge, edge).unwrap().left.is_nan());
}

/// DBI18: an injected failure is one `EyeStateFailed` error, then the mock answers again.
#[test]
fn test_dbi18_mock_failure_injection() {
    let mock = MockEyeStateEstimator::new_constant(OPEN);
    mock.set_fail_next(true);
    let edge = EYE_STATE_INPUT_EDGE;
    assert!(matches!(
        mock.eye_openness(&crop(), edge, edge),
        Err(InferenceError::EyeStateFailed(_))
    ));
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), OPEN);
}

/// DBI18: the timeline mock follows its phases from the first call; the last phase holds;
/// `restart` starts the timeline again at the next call. The mock runs on its manual clock, so the
/// phase boundaries do not depend on the scheduler of the runner.
#[test]
fn test_dbi18_timeline_mock() {
    let mock =
        MockEyeStateEstimator::new_manual_timeline(vec![(150, OPEN), (150, CLOSED), (1, OPEN)]);
    let edge = EYE_STATE_INPUT_EDGE;
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), OPEN);
    mock.advance(Duration::from_millis(200));
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), CLOSED);
    mock.advance(Duration::from_millis(150));
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), OPEN);
    mock.advance(Duration::from_millis(50));
    assert_eq!(
        mock.eye_openness(&crop(), edge, edge).unwrap(),
        OPEN,
        "the last phase holds"
    );
    mock.restart();
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), OPEN);
    mock.advance(Duration::from_millis(200));
    assert_eq!(
        mock.eye_openness(&crop(), edge, edge).unwrap(),
        CLOSED,
        "restart starts the timeline again"
    );
}

/// DBI18: the manual clock of a timeline starts at the first call: time advanced before it does
/// not count.
#[test]
fn test_dbi18_manual_timeline_starts_at_the_first_call() {
    let mock =
        MockEyeStateEstimator::new_manual_timeline(vec![(150, OPEN), (150, CLOSED), (1, OPEN)]);
    let edge = EYE_STATE_INPUT_EDGE;
    mock.advance(Duration::from_millis(200));
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), OPEN);
    mock.advance(Duration::from_millis(149));
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), OPEN);
    mock.advance(Duration::from_millis(1));
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), CLOSED);
    mock.advance(Duration::from_millis(150));
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), OPEN);
}

/// DBI18: the default timeline follows wall time (lower bound only, so it cannot flake).
#[test]
fn test_dbi18_wall_timeline_follows_wall_time() {
    let mock = MockEyeStateEstimator::new_timeline(vec![(1, OPEN), (3_600_000, CLOSED)]);
    let edge = EYE_STATE_INPUT_EDGE;
    let _ = mock.eye_openness(&crop(), edge, edge).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(mock.eye_openness(&crop(), edge, edge).unwrap(), CLOSED);
    mock.advance(Duration::from_secs(7_200));
    assert_eq!(
        mock.eye_openness(&crop(), edge, edge).unwrap(),
        CLOSED,
        "advance never moves a wall-clock timeline"
    );
}

/// DBI18: the backend is usable as a shared trait object (the daemon holds an
/// `Arc<dyn EyeStateEstimator>`).
#[test]
fn test_dbi18_trait_object() {
    let backend: std::sync::Arc<dyn EyeStateEstimator> =
        std::sync::Arc::new(MockEyeStateEstimator::new_constant(CLOSED));
    let edge = EYE_STATE_INPUT_EDGE;
    assert_eq!(backend.eye_openness(&crop(), edge, edge).unwrap(), CLOSED);
}
