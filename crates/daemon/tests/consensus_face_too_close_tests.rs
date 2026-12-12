//! Contractual test for the G202-01 critical property of GitHub #632 / VPAD-02
//! (`AI/architect_spec_face_backoff.md` §3): a face too close to the camera to preserve the
//! PAD context window must contribute to `no_face()` in the multi-frame consensus, **never**
//! to a presentation-attack veto.
//!
//! `VisionError::FaceTooClose` must be mapped by `crates/daemon/src/consensus.rs` exactly
//! like `VisionError::FaceTooSmall` / `FaceBlurred`: an unusable capture, counted as
//! `FrameClass::NoFace`, never a spoof. If it were mapped to a veto, a user merely leaning
//! toward the camera would arm the escalating back-off of GitHub #507 -- a lockout caused by
//! posture, not by an attack.
//!
//! This test compiles against the *existing* `consensus.rs` and vision pipeline (no new
//! type is referenced), so it is run, not just checked for compilation. Pre-fix (before
//! GitHub #632's gate existed), nothing rejected a close-up face at all: `pad_crop_window`'s
//! silent scale cap let the capture reach PAD and the embedding extractor unmodified, so
//! with a live PAD mock and a perfectly matching template the consensus reached `Allow`
//! after three captures -- the Red evidence this test recorded. Now that the gate and the
//! `consensus.rs` mapping exist, the same scene must never reach `Allow` and must never be
//! `SpoofVetoed`; it must stay `Pending(Some(FrameClass::NoFace))` for the whole deadline.
//! The enrolled template is still derived from this exact scene (so a match failure can
//! never explain a refusal), but through a gate-disabled twin pipeline: the gate itself
//! must not stand in the way of computing the "would otherwise be a perfect match"
//! baseline.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager, PixelFormat};
use soos_daemon::consensus::{run_face_consensus, ConsensusContext, ConsensusRun};
use soos_daemon::inference::{
    InferenceGate, InferencePriority, RequestDeadline, RESPONSE_WRITE_MARGIN_MS,
};
use soos_daemon::pipeline::{current_monotonic_nanos, DECISION_BUDGET_MS};
use soos_inference_ort::{
    BoundingBox, EmbeddingExtractor, FaceDetection, FaceDetector, MockEmbeddingExtractor,
    MockFaceDetector, MockPadDetector, PadDetector,
};
use soos_policy::{ConsensusDecision, FrameClass, ThresholdConfig};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

const W: u32 = 640;
const H: u32 = 480;

fn describe(run: &ConsensusRun) -> String {
    match run {
        ConsensusRun::Decided {
            decision,
            frames_evaluated,
            consecutive_passing,
            spoof_capture,
            ..
        } => format!(
            "Decided({decision:?}, frames {frames_evaluated}, consecutive {consecutive_passing}, spoof_capture={})",
            spoof_capture.is_some()
        ),
        ConsensusRun::Aborted { verdict, reason, .. } => format!("Aborted({verdict:?}, {reason:?})"),
        ConsensusRun::Preempted => "Preempted".to_string(),
    }
}

/// A 380x380 face box, centred on a 640x480 frame (spec §8's own example of a close-up that
/// cannot preserve the 2.7x PAD context window).
fn too_close_detection() -> FaceDetection {
    let (cx, cy) = (W as f32 / 2.0, H as f32 / 2.0);
    let box_ = BoundingBox::new(cx - 190.0, cy - 190.0, cx + 190.0, cy + 190.0);
    let landmarks = MockFaceDetector::canonical_landmarks_for_box(&box_);
    FaceDetection::with_landmarks(box_, 0.95, landmarks)
}

fn scan_deadline() -> RequestDeadline {
    RequestDeadline::compute(
        current_monotonic_nanos().unwrap(),
        0,
        Instant::now(),
        Duration::from_millis(DECISION_BUDGET_MS + RESPONSE_WRITE_MARGIN_MS),
    )
}

/// G202-01: a close-up face must never reach `Allow` and must never be `SpoofVetoed`, in a
/// scene that is otherwise a perfect live match (live PAD, exact-match template) -- so any
/// refusal to `Allow` can only come from the pre-PAD context-scale gate, not from PAD or the
/// matcher disagreeing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_g202_01_close_up_face_never_allows_and_never_arms_the_backoff() {
    let camera = Arc::new(MockCameraManager::new(
        CameraConfigBuilder::new()
            .device_path("/dev/null")
            .resolution(W, H)
            .fps(30)
            .idle_timeout(Duration::from_secs(60))
            .format(PixelFormat::Rgb24)
            .warmup_frames(0)
            .build(),
    ));
    let mut frame = None;
    for _ in 0..200 {
        if let Some(f) = camera.latest_frame() {
            frame = Some(f);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let frame = frame.expect("mock camera frame");

    let detector: Arc<dyn FaceDetector> = Arc::new(MockFaceDetector::new_with_detections(vec![
        too_close_detection(),
    ]));
    let pad: Arc<dyn PadDetector> = Arc::new(MockPadDetector::new_live());
    let extractor: Arc<dyn EmbeddingExtractor> = Arc::new(MockEmbeddingExtractor::new(512));
    let config = VisionPipelineConfig {
        min_face_confidence: 0.70,
        match_threshold: 0.45,
        pad_threshold: 0.80,
        target_width: 112,
        target_height: 112,
        ..Default::default()
    };
    let vision = Arc::new(VisionPipeline::new(
        Arc::clone(&detector),
        Arc::clone(&pad),
        Arc::clone(&extractor),
        config.clone(),
    ));

    // The enrolled template is derived from this exact scene so that, absent the
    // context-scale gate, the match score is a perfect 1.0: any refusal in this test can
    // only be attributed to the pre-PAD gate, never to PAD or to the matcher disagreeing by
    // chance. The gate now exists (GitHub #632) and correctly rejects this same close-up
    // scene, so the template must be derived through a gate-disabled twin pipeline sharing
    // the same detector/PAD/extractor: enrollment is a one-time administrative action that
    // predates this scene's own gate check, never the thing under test here.
    let template_vision = VisionPipeline::new(
        detector,
        pad,
        extractor,
        VisionPipelineConfig {
            min_pad_context_scale: 0.0,
            ..config
        },
    );
    let template = match template_vision.process_frame(&frame) {
        Ok(output) => output.embedding.as_slice().to_vec(),
        Err(err) => {
            panic!("template derivation (gate-disabled twin pipeline) must still process this scene: {err}");
        }
    };

    let gate = InferenceGate::new(1, Duration::from_millis(80));
    let camera_manager: Arc<dyn CameraManager> = camera.clone();
    let ctx = ConsensusContext {
        camera: &camera_manager,
        vision: &vision,
        inference: &gate,
        thresholds: ThresholdConfig::default(),
        clock: current_monotonic_nanos,
        boot_clock: soos_daemon::pipeline::current_boot_nanos,
        priority: InferencePriority::Interactive,
        uid: 1000,
        min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF,
    };
    let run = run_face_consensus(&ctx, &template, scan_deadline()).await;
    camera.stop();

    // G202-01, the property that must hold whatever the implementation state: a close-up
    // face must never be classified as a presentation attack.
    assert!(
        !matches!(
            run,
            ConsensusRun::Decided {
                decision: ConsensusDecision::SpoofVetoed,
                ..
            }
        ),
        "a close-up face must never arm the back-off via a spoof veto, got {}",
        describe(&run)
    );
    if let ConsensusRun::Decided { spoof_capture, .. } = &run {
        assert!(
            spoof_capture.is_none(),
            "no capture of a close-up face may be sealed as spoof evidence"
        );
    }

    // The property this test is actually written to prove once GitHub #632's gate and its
    // consensus.rs mapping exist: a close-up face can never reach consensus `Allow` --
    // ever-evaluated-as-NoFace instead of Passing. Pre-fix, nothing stops the pipeline from
    // scoring the close-up crop as a normal live, matching face, so three consecutive
    // captures reach `Allow`: this assertion is EXPECTED TO FAIL against the current
    // (unfixed) consensus.rs / vision pipeline. That failure is this test's Red evidence.
    assert!(
        !matches!(
            run,
            ConsensusRun::Decided {
                decision: ConsensusDecision::Allow,
                ..
            }
        ),
        "a close-up face must never reach Allow once the pre-PAD context-scale gate exists; \
         got {} (pre-fix this is expected to be Allow -- see the doc comment at the top of \
         this file)",
        describe(&run)
    );

    // Once the gate exists, the decision settles as Pending(NoFace) (the same bucket as
    // FaceTooSmall / FaceBlurred): never a pass, never a veto.
    match run {
        ConsensusRun::Decided {
            decision: ConsensusDecision::Pending(Some(FrameClass::NoFace)),
            ..
        } => {}
        other => {
            // Not a hard failure beyond the two assertions above: this assertion pins the
            // *exact* final bucket once the fix lands, which is stronger evidence than "not
            // Allow, not SpoofVetoed" alone.
            panic!(
                "expected Decided(Pending(Some(NoFace))) once the gate exists, got {}",
                describe(&other)
            );
        }
    }
}
