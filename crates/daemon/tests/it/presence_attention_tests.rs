//! Contract tests of GitHub #686 for the presence attention gate (matrix PATN5–PATN9):
//! the `[presence] attention*` keys of `daemon.toml`, the gated consensus, the presence worker
//! with a matched face turned away or facing the screen and the reveal floor of a gated scan.
//! The logging rule (PATN10) lives in `presence_logging_tests.rs`, whose tests all capture
//! logs on a `current_thread` runtime (the subscriber is thread-local).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use common::{
    build_pipeline, build_worker, fast_presence_config, locked_session, sid, PipelineOptions,
    PipelineParts, ScriptedAccountGuard, MS_NS,
};
use soos_daemon::config::DaemonConfig;
use soos_daemon::consensus::{run_face_consensus_gated, ConsensusContext, ConsensusRun};
use soos_daemon::error::DaemonError;
use soos_daemon::inference::{
    InferenceGate, InferencePriority, RequestDeadline, RESPONSE_WRITE_MARGIN_MS,
};
use soos_daemon::lock_state::{LockStateBoard, ScanEnd, NOT_RECOGNIZED_REVEAL_FLOOR_MS};
use soos_daemon::pipeline::{current_monotonic_nanos, DECISION_BUDGET_MS};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::config::AttentionMode;
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome, SkipReason};
use soos_inference_ort::{BoundingBox, FaceDetection, MockFaceDetector};
use soos_policy::{
    AttentionConfig, AttentionRefusal, ConsensusDecision, ThresholdConfig,
    DEFAULT_ATTENTION_DWELL_MS, DEFAULT_ATTENTION_MAX_PITCH_DEG, DEFAULT_ATTENTION_MAX_YAW_DEG,
    DEFAULT_ATTENTION_MIN_PITCH_DEG, MIN_ATTENTION_DWELL_MS,
};
use soos_protocol::types::LockWidgetState;

const UID: u32 = 1000;

// ---------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------

fn accepted(toml: &str) -> DaemonConfig {
    DaemonConfig::from_toml_str(toml)
        .unwrap_or_else(|e| panic!("`{toml}` must be accepted, got {e:?}"))
}

fn refused(toml: &str, key: &str, value_text: Option<&str>) {
    match DaemonConfig::from_toml_str(toml) {
        Err(DaemonError::Config(msg)) => {
            assert!(
                msg.contains(key),
                "error for `{toml}` must name `{key}`: {msg}"
            );
            if let Some(value) = value_text {
                assert!(
                    !msg.contains(value),
                    "error for `{toml}` must never echo the value: {msg}"
                );
            }
        }
        Err(other) => panic!("`{toml}` must yield DaemonError::Config, got {other:?}"),
        Ok(_) => panic!("`{toml}` must be refused, but was accepted"),
    }
}

/// The 320x240 mock frame's face box of `build_pipeline` (`new_centered_face(640, 480)`).
fn centered_box() -> BoundingBox {
    BoundingBox::new(160.0, 96.0, 480.0, 384.0)
}

/// One face of the centered box with the nose shifted horizontally by `ratio` half
/// inter-eye distances (yaw = ratio x 45 degrees with the 5-point estimator).
fn face_with_yaw_ratio(ratio: f32) -> FaceDetection {
    let box_ = centered_box();
    let mut landmarks = MockFaceDetector::canonical_landmarks_for_box(&box_);
    let half_eye = (landmarks.right_eye.x - landmarks.left_eye.x) * 0.5;
    landmarks.nose.x += ratio * half_eye;
    FaceDetection::with_landmarks(box_, 0.95, landmarks)
}

/// A matched face turned away by about 40 degrees.
fn turned_away() -> FaceDetection {
    face_with_yaw_ratio(40.0 / 45.0)
}

fn fast_gate() -> AttentionConfig {
    AttentionConfig::new(
        MIN_ATTENTION_DWELL_MS,
        DEFAULT_ATTENTION_MAX_YAW_DEG,
        DEFAULT_ATTENTION_MIN_PITCH_DEG,
        DEFAULT_ATTENTION_MAX_PITCH_DEG,
    )
    .unwrap()
}

fn deadline_with_extra(extra_ms: u64) -> RequestDeadline {
    let now = current_monotonic_nanos().unwrap();
    RequestDeadline::compute(
        now,
        0,
        Instant::now(),
        Duration::from_millis(DECISION_BUDGET_MS + RESPONSE_WRITE_MARGIN_MS + extra_ms),
    )
}

/// Template of the face currently returned by the mock detector.
fn current_template(parts: &PipelineParts) -> Vec<f32> {
    let frame = parts.components.camera.latest_frame().unwrap();
    parts
        .vision
        .process_frame(&frame)
        .unwrap()
        .embedding
        .as_slice()
        .to_vec()
}

async fn gated(
    parts: &PipelineParts,
    template: &[f32],
    attention: Option<AttentionConfig>,
    extra_ms: u64,
) -> (soos_daemon::consensus::GatedConsensusRun, Duration) {
    let gate = InferenceGate::new(1, Duration::from_millis(80));
    let ctx = ConsensusContext {
        camera: &parts.components.camera,
        vision: &parts.components.vision,
        inference: &gate,
        thresholds: ThresholdConfig::default(),
        clock: current_monotonic_nanos,
        boot_clock: soos_daemon::pipeline::current_boot_nanos,
        priority: InferencePriority::Background,
        uid: UID,
        // GitHub #685: the face distance gate is off; this suite tests the attention gate.
        min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF,
    };
    let start = Instant::now();
    let run =
        run_face_consensus_gated(&ctx, template, deadline_with_extra(extra_ms), attention).await;
    (run, start.elapsed())
}

// ---------------------------------------------------------------------------------------
// PATN5 — configuration
// ---------------------------------------------------------------------------------------

/// PATN5: without any key the gate is off with the default window and dwell.
#[test]
fn test_patn_attention_is_off_by_default() {
    let config = accepted("");
    assert_eq!(config.presence_attention.mode, AttentionMode::Off);
    assert_eq!(config.presence_attention.gate(), None, "off has no gate");
    assert_eq!(
        DaemonConfig::default().presence_attention.mode,
        AttentionMode::Off
    );
    let config = accepted("[presence]\nattention = \"off\"\n");
    assert_eq!(config.presence_attention.gate(), None);
}

/// PATN5: `attention = "head"` with every key set gives the configured gate, without an
/// unknown-key warning.
#[test]
fn test_patn_attention_head_with_every_key() {
    let config = accepted(
        "[presence]\nattention = \"head\"\nattention_dwell_ms = 1500\n\
         attention_max_yaw_deg = 25\nattention_min_pitch_deg = -10\n\
         attention_max_pitch_deg = 35\n",
    );
    assert_eq!(config.presence_attention.mode, AttentionMode::Head);
    let gate = config.presence_attention.gate().expect("head has a gate");
    assert_eq!(gate, AttentionConfig::new(1500, 25, -10, 35).unwrap());
    assert!(
        !config.warnings.iter().any(|w| w.contains("attention")),
        "the attention keys are known keys: {:?}",
        config.warnings
    );
    let config = accepted("[presence]\nattention = \"HEAD\"\n");
    assert_eq!(
        config.presence_attention.gate(),
        Some(AttentionConfig::default()),
        "ASCII case-insensitive, default window and dwell"
    );
    assert_eq!(
        AttentionConfig::default().dwell_ms(),
        DEFAULT_ATTENTION_DWELL_MS
    );
}

/// PATN5: `head_and_eyes` (level 2, not delivered) and any unknown value are refused, naming
/// the key and never echoing the value.
#[test]
fn test_patn_attention_unknown_or_unsupported_mode_is_refused() {
    refused(
        "[presence]\nattention = \"head_and_eyes\"\n",
        "attention",
        None,
    );
    refused(
        "[presence]\nattention = \"s3cr3t-mode\"\n",
        "attention",
        Some("s3cr3t-mode"),
    );
    refused("[presence]\nattention = true\n", "", None);
}

/// PATN5: every bound applies, whether the gate is on or off.
#[test]
fn test_patn_attention_bounds_are_enforced_even_when_off() {
    for mode in ["off", "head"] {
        for (key, value) in [
            ("attention_dwell_ms", "299"),
            ("attention_dwell_ms", "3001"),
            ("attention_dwell_ms", "-1"),
            ("attention_max_yaw_deg", "4"),
            ("attention_max_yaw_deg", "46"),
            ("attention_min_pitch_deg", "-61"),
            ("attention_max_pitch_deg", "61"),
        ] {
            refused(
                &format!("[presence]\nattention = \"{mode}\"\n{key} = {value}\n"),
                key,
                None,
            );
        }
        refused(
            &format!(
                "[presence]\nattention = \"{mode}\"\nattention_min_pitch_deg = 20\n\
                 attention_max_pitch_deg = 20\n"
            ),
            "attention_min_pitch_deg",
            None,
        );
    }
}

// ---------------------------------------------------------------------------------------
// PATN6 — gated consensus
// ---------------------------------------------------------------------------------------

/// PATN6: without a gate the consensus is unchanged (Allow after k = 3 captures), also for a
/// face turned away: the turned face matches, so a refusal under the gate is the gate's.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_patn_no_gate_is_the_unchanged_consensus() {
    let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
    let template = current_template(&parts);
    let (run, _) = gated(&parts, &template, None, 0).await;
    assert!(run.attention_refusal.is_none());
    match run.run {
        ConsensusRun::Decided {
            decision: ConsensusDecision::Allow,
            frames_evaluated,
            ..
        } => assert_eq!(frames_evaluated, 3),
        other => panic!("expected Allow, got {other:?}"),
    }

    parts.detector.set_detections(vec![turned_away()]);
    let template = current_template(&parts);
    let (run, _) = gated(&parts, &template, None, 0).await;
    assert!(
        matches!(
            run.run,
            ConsensusRun::Decided {
                decision: ConsensusDecision::Allow,
                ..
            }
        ),
        "a turned face matches without the gate: {:?}",
        run.run
    );
}

/// PATN6: a matched face facing the screen is allowed only after the dwell, with more than
/// k captures.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_patn_facing_face_is_allowed_after_the_dwell() {
    let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
    let template = current_template(&parts);
    let (run, elapsed) = gated(&parts, &template, Some(fast_gate()), MIN_ATTENTION_DWELL_MS).await;
    match run.run {
        ConsensusRun::Decided {
            decision: ConsensusDecision::Allow,
            frames_evaluated,
            ..
        } => assert!(
            frames_evaluated > 3,
            "the dwell needs more than k captures, got {frames_evaluated}"
        ),
        other => panic!("expected Allow after the dwell, got {other:?}"),
    }
    assert!(
        elapsed >= Duration::from_millis(MIN_ATTENTION_DWELL_MS),
        "Allow never before the dwell: {elapsed:?}"
    );
    assert!(run.attention_refusal.is_none());
}

/// PATN6: a matched, live face turned away by about 40 degrees is never allowed; the run
/// ends without Allow and reports the window refusal.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_patn_turned_away_face_is_never_allowed() {
    let parts = build_pipeline(PipelineOptions::new(current_monotonic_nanos)).await;
    parts.detector.set_detections(vec![turned_away()]);
    let template = current_template(&parts);
    let (run, _) = gated(&parts, &template, Some(fast_gate()), MIN_ATTENTION_DWELL_MS).await;
    match run.run {
        ConsensusRun::Decided {
            decision,
            frames_evaluated,
            ..
        } => {
            assert_ne!(decision, ConsensusDecision::Allow);
            assert!(
                matches!(decision, ConsensusDecision::Pending(_)),
                "a refusal is a plain non-match, never a veto: {decision:?}"
            );
            assert!(frames_evaluated >= 3, "the run kept evaluating captures");
        }
        other => panic!("expected a decided run, got {other:?}"),
    }
    assert_eq!(run.attention_refusal, Some(AttentionRefusal::OutsideWindow));
}

// ---------------------------------------------------------------------------------------
// PATN7 / PATN8 — presence worker
// ---------------------------------------------------------------------------------------

async fn gated_worker(
    clock: fn() -> Result<u64, DaemonError>,
    attention: Option<AttentionConfig>,
) -> common::WorkerFixture<ScriptedAccountGuard> {
    let mut fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.worker = fx.worker.with_attention(attention);
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    fx
}

async fn tick_past_grace(
    fx: &mut common::WorkerFixture<ScriptedAccountGuard>,
    offset: &AtomicU64,
) -> PresenceTick {
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    offset.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    fx.worker.tick().await
}

/// PATN7: with the gate on, a matched face turned away never unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_patn_worker_turned_away_never_unlocks() {
    test_clock!(OFFSET, clock);
    let mut fx = gated_worker(clock, Some(fast_gate())).await;
    fx.parts.detector.set_detections(vec![turned_away()]);
    let tick = tick_past_grace(&mut fx, &OFFSET).await;
    assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::NoMatch));
    assert_eq!(fx.logind.unlock_calls(), 0, "never an unlock");
    assert!(fx.parts.inferences() >= 3, "the scan evaluated captures");
}

/// PATN7: the control of the test above: the same turned face without the gate unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_patn_worker_turned_away_unlocks_without_the_gate() {
    test_clock!(OFFSET, clock);
    let mut fx = gated_worker(clock, None).await;
    fx.parts.detector.set_detections(vec![turned_away()]);
    let tick = tick_past_grace(&mut fx, &OFFSET).await;
    assert_eq!(
        tick,
        PresenceTick::Scanned(ScanOutcome::Unlocked {
            session: sid("2"),
            uid: UID,
        })
    );
}

/// PATN7: with the gate on, a matched face facing the screen for the dwell unlocks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_patn_worker_facing_for_the_dwell_unlocks() {
    test_clock!(OFFSET, clock);
    let mut fx = gated_worker(clock, Some(fast_gate())).await;
    let tick = tick_past_grace(&mut fx, &OFFSET).await;
    assert_eq!(
        tick,
        PresenceTick::Scanned(ScanOutcome::Unlocked {
            session: sid("2"),
            uid: UID,
        })
    );
    assert_eq!(fx.logind.unlock_calls(), 1);
    assert!(
        fx.parts.inferences() > 3,
        "the dwell needs more than k captures"
    );
}

/// PATN8: after a gated scan that did not unlock, the worker holds the next scan until the
/// scan start plus the reveal floor plus the dwell, never longer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_patn_worker_hold_covers_the_dwell() {
    test_clock!(OFFSET, clock);
    let mut fx = gated_worker(clock, Some(fast_gate())).await;
    fx.parts.detector.set_detections(vec![turned_away()]);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    let before_scan = Instant::now();
    let tick = fx.worker.tick().await;
    assert_eq!(tick, PresenceTick::Scanned(ScanOutcome::NoMatch));
    let hold = fx.worker.post_scan_hold(&tick);
    let elapsed = before_scan.elapsed();
    let floor_with_dwell =
        Duration::from_millis(NOT_RECOGNIZED_REVEAL_FLOOR_MS + MIN_ATTENTION_DWELL_MS);
    assert!(hold <= floor_with_dwell, "{hold:?}");
    assert!(
        hold + elapsed + Duration::from_millis(5) >= floor_with_dwell,
        "the next scan starts no earlier than floor + dwell after this one: hold {hold:?}, \
         scan {elapsed:?}"
    );
}

// ---------------------------------------------------------------------------------------
// PATN9 — reveal floor of a gated scan
// ---------------------------------------------------------------------------------------

/// PATN9: a scan begun with an extra floor reveals its end no earlier than the regular
/// floor plus the extra; a scan without one keeps the regular floor.
#[test]
fn test_patn_board_extra_floor_delays_the_reveal() {
    const START: u64 = 1_000 * MS_NS;
    let extra_ms = 700;
    let board = LockStateBoard::new();
    let guard = board.begin_scan_with_extra_floor(UID, START, extra_ms);
    guard.finish(ScanEnd::NotRecognized, Some(START + 10 * MS_NS));
    let floor = START + NOT_RECOGNIZED_REVEAL_FLOOR_MS * MS_NS;
    assert_eq!(
        board.view(UID, floor).state,
        LockWidgetState::Scanning,
        "not revealed at the regular floor"
    );
    assert_eq!(
        board.view(UID, floor + extra_ms * MS_NS - 1).state,
        LockWidgetState::Scanning
    );
    assert_eq!(
        board.view(UID, floor + extra_ms * MS_NS).state,
        LockWidgetState::NotRecognized
    );

    let board = LockStateBoard::new();
    let guard = board.begin_scan_with_extra_floor(UID, START, 0);
    guard.finish(ScanEnd::NotRecognized, Some(START + 10 * MS_NS));
    assert_eq!(board.view(UID, floor).state, LockWidgetState::NotRecognized);
}
