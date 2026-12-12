//! Contract tests of GitHub #685 for the presence face distance gate (matrix PFD7-PFD12).
//!
//! `[presence] min_face_ratio` (smaller face-box side divided by the frame width) keeps
//! presence auto-unlock from firing for an owner seen far from the screen. The gate runs in
//! the presence scan after detection and before PAD and the embedding; a far face ends the
//! scan like any other refusal (`NoMatch`, the lock screen's `NotRecognized`), costs no
//! embedding and logs only a value-free refusal once per lock period. The PAM path is
//! unchanged.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::float_cmp,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common;

use std::sync::atomic::{AtomicU64, Ordering};

use common::{
    build_worker, fast_presence_config, locked_session, sid, PipelineOptions, ScriptedAccountGuard,
    WorkerFixture, MS_NS,
};
use soos_daemon::config::DaemonConfig;
use soos_daemon::error::DaemonError;
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::config::{
    PresenceFaceDistanceConfig, DEFAULT_PRESENCE_MIN_FACE_RATIO, MAX_PRESENCE_MIN_FACE_RATIO,
    MIN_PRESENCE_MIN_FACE_RATIO, PRESENCE_MIN_FACE_RATIO_OFF,
};
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome, SkipReason};
use soos_inference_ort::{BoundingBox, FaceDetection, MockFaceDetector};

const UID: u32 = 1000;

fn advance(offset: &AtomicU64, ms: u64) {
    offset.fetch_add(ms * MS_NS, Ordering::SeqCst);
}

fn accepted(toml: &str) -> DaemonConfig {
    DaemonConfig::from_toml_str(toml)
        .unwrap_or_else(|e| panic!("`{toml}` must be accepted, got {e:?}"))
}

fn assert_refused_naming_the_key(toml: &str) {
    match DaemonConfig::from_toml_str(toml) {
        Err(DaemonError::Config(msg)) => assert!(
            msg.contains("min_face_ratio"),
            "error for `{toml}` must name min_face_ratio: {msg}"
        ),
        Err(other) => panic!("`{toml}` must yield DaemonError::Config, got {other:?}"),
        Ok(_) => panic!("`{toml}` must be refused, but was accepted"),
    }
}

// ---------------------------------------------------------------------------------------
// PFD7 - configuration
// ---------------------------------------------------------------------------------------

/// PFD7: the gate is on by default at 0.10; the off value is 0.0; the range is 0.05..=0.6.
#[test]
fn test_pfd7_defaults_and_bounds() {
    assert_eq!(DEFAULT_PRESENCE_MIN_FACE_RATIO, 0.10);
    assert_eq!(PRESENCE_MIN_FACE_RATIO_OFF, 0.0);
    assert_eq!(MIN_PRESENCE_MIN_FACE_RATIO, 0.05);
    assert_eq!(MAX_PRESENCE_MIN_FACE_RATIO, 0.6);
    assert_eq!(
        PresenceFaceDistanceConfig::default().min_face_ratio,
        DEFAULT_PRESENCE_MIN_FACE_RATIO
    );
    for toml in ["", "[presence]\n", "[presence]\nenabled = true\n"] {
        assert_eq!(
            accepted(toml).presence_face_distance.min_face_ratio,
            DEFAULT_PRESENCE_MIN_FACE_RATIO,
            "`{toml}` keeps the default"
        );
    }
}

/// PFD7: in-range values, the bounds and the off value are accepted without a warning.
#[test]
fn test_pfd7_valid_values_are_accepted() {
    for value in ["0.0", "0.05", "0.18", "0.6"] {
        let config = accepted(&format!("[presence]\nmin_face_ratio = {value}\n"));
        let expected: f32 = value.parse().unwrap();
        assert_eq!(config.presence_face_distance.min_face_ratio, expected);
        assert!(
            !config.warnings.iter().any(|w| w.contains("min_face_ratio")),
            "a known key never warns: {:?}",
            config.warnings
        );
    }
}

/// PFD7: out-of-range and non-finite values are startup errors naming the key, even when
/// presence is disabled; a wrong type is refused.
#[test]
fn test_pfd7_invalid_values_are_startup_errors() {
    for value in ["0.01", "0.049", "0.61", "1.0", "-0.1", "nan", "inf", "-inf"] {
        assert_refused_naming_the_key(&format!("[presence]\nmin_face_ratio = {value}\n"));
        assert_refused_naming_the_key(&format!(
            "[presence]\nenabled = false\nmin_face_ratio = {value}\n"
        ));
    }
    for toml in [
        "[presence]\nmin_face_ratio = \"0.2\"\n",
        "[presence]\nmin_face_ratio = true\n",
    ] {
        assert!(
            matches!(
                DaemonConfig::from_toml_str(toml),
                Err(DaemonError::Config(_))
            ),
            "`{toml}` must be refused"
        );
    }
}

// ---------------------------------------------------------------------------------------
// PFD8-PFD11 - presence worker with the mock camera (320x240 frames)
// ---------------------------------------------------------------------------------------

/// A centred `side` x `side` face box on the 320x240 mock frame, with consistent keypoints.
fn face_of_side(side: f32) -> FaceDetection {
    let (cx, cy) = (160.0, 120.0);
    let box_ = BoundingBox::new(
        cx - side / 2.0,
        cy - side / 2.0,
        cx + side / 2.0,
        cy + side / 2.0,
    );
    let landmarks = MockFaceDetector::canonical_landmarks_for_box(&box_);
    FaceDetection::with_landmarks(box_, 0.95, landmarks)
}

/// An eligible locked session "2" of UID 1000, a 60 px face (ratio 60 / 320 = 0.1875, above
/// the 48 px quality floor) and the given presence minimum face ratio.
async fn far_face_fixture(
    clock: fn() -> Result<u64, DaemonError>,
    min_face_ratio: f32,
) -> WorkerFixture<ScriptedAccountGuard> {
    let mut fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.worker = fx.worker.with_min_face_ratio(min_face_ratio);
    fx.parts.detector.set_detections(vec![face_of_side(60.0)]);
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    fx
}

async fn tick_past_grace(
    fx: &mut WorkerFixture<ScriptedAccountGuard>,
    offset: &AtomicU64,
) -> PresenceTick {
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    advance(offset, 1000);
    fx.worker.tick().await
}

/// PFD8: the worker applies the configured default unless told otherwise.
#[tokio::test]
async fn test_pfd8_worker_defaults_to_the_configured_default_ratio() {
    test_clock!(OFFSET, clock);
    let fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    assert_eq!(fx.worker.min_face_ratio(), DEFAULT_PRESENCE_MIN_FACE_RATIO);
}

/// PFD9: a matched face below the ratio never unlocks and triggers no embedding.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pfd9_far_face_never_unlocks_and_costs_no_embedding() {
    test_clock!(OFFSET, clock);
    let mut fx = far_face_fixture(clock, 0.30).await;
    // The fixture scored one frame to build the template.
    let pad_calls_before = fx.parts.pad.call_count();
    let tick = tick_past_grace(&mut fx, &OFFSET).await;
    assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::NoMatch));
    assert_eq!(fx.logind.unlock_calls(), 0, "a far face never unlocks");
    assert_eq!(fx.parts.inferences(), 0, "a far face costs no embedding");
    assert_eq!(
        fx.parts.pad.call_count(),
        pad_calls_before,
        "a far face costs no PAD"
    );
}

/// PFD10: a face at or above the ratio still unlocks with the gate on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pfd10_near_face_unlocks_with_the_gate_on() {
    test_clock!(OFFSET, clock);
    let mut fx = far_face_fixture(clock, 0.15).await;
    let tick = tick_past_grace(&mut fx, &OFFSET).await;
    assert_eq!(
        tick,
        PresenceTick::Scanned(ScanOutcome::Unlocked {
            session: sid("2"),
            uid: UID
        })
    );
    assert_eq!(fx.logind.unlock_calls(), 1);
}

/// PFD11: with the option at its off value, presence is unchanged: the same far face unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_pfd11_off_value_leaves_presence_unchanged() {
    test_clock!(OFFSET, clock);
    let mut fx = far_face_fixture(clock, PRESENCE_MIN_FACE_RATIO_OFF).await;
    let tick = tick_past_grace(&mut fx, &OFFSET).await;
    assert_eq!(
        tick,
        PresenceTick::Scanned(ScanOutcome::Unlocked {
            session: sid("2"),
            uid: UID
        })
    );
    assert_eq!(fx.logind.unlock_calls(), 1);
    assert_eq!(
        fx.parts.inferences(),
        3,
        "k = 3 consecutive passing captures"
    );
}

// PFD12 (value-free refusal log, once per lock period) lives in
// `presence_logging_tests.rs`: its thread-local log capture needs a test binary whose every
// test installs a subscriber, so callsite interest is never cached as disabled.
