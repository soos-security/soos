//! Double-blink intent burst of presence unlock (GitHub #680, ADR 2026-12-12 "Deliberate Eye
//! Gesture as the Presence Intent Signal", amendment "Double Blink Wired Behind an Eye-State
//! Trait").
//!
//! With `[presence] presence_intent = "double_blink"`, a presence scan whose PAD consensus
//! allowed the owner does not unlock yet: the worker runs one bounded burst of camera frames and
//! feeds each one to the pure [`soos_intent::IntentMachine`]. Every frame goes through the
//! unchanged vision pipeline (detection, quality gates, PAD, embedding) and is matched against the
//! same owner template with the presence thresholds; only a passing frame is the matched subject,
//! a PAD failure is `PadFailed`, any other frame (no face, several faces, no match, a quality or
//! distance refusal) is not matched. The eye state is read on the aligned face crop by the
//! [`EyeStateEstimator`] backend. Only [`IntentBurstEnd::Confirmed`] may let the caller unlock.
//!
//! Fail closed: a model or job failure aborts the burst, a frame without a capture timestamp is
//! refused, a burst that reaches [`INTENT_BURST_BUDGET_MS`] without the gesture is `Expired`, and
//! a PAM request preempts it. Nothing here logs a frame, a crop, an embedding, a similarity or an
//! eye value: the caller logs the final [`IntentOutcome`] only. The PAM path never runs a burst.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use tracing::{debug, warn};

use crate::consensus::CaptureClassifier;
use crate::error::DaemonError;
use crate::inference::{InferenceGate, DEFAULT_INFERENCE_ESTIMATE_MS};
use crate::pipeline::{FRAME_POLL_INTERVAL_MS, MAX_FRAME_AGE_NS};
use soos_camera_v4l::CameraManager;
use soos_inference_ort::{EyeOpenness, EyeStateEstimator, InferenceError, EYE_STATE_INPUT_EDGE};
use soos_intent::{
    FaceCheck, IntentFrame, IntentGesture, IntentMachine, IntentOutcome, RejectReason, SubjectTag,
    INTENT_WINDOW_MS,
};
use soos_policy::{FrameClass, FrameEvaluation, ThresholdConfig};
use soos_protocol::types::ReasonClass;
use soos_vision::{VisionError, VisionPipeline};

/// Longest burst: the gesture window plus one inference finishing after its admission and one
/// frame poll (3 090 ms). The presence scan's reveal floor and post-scan hold grow by it, so an
/// early end of the burst (a PAD veto) stays unobservable at the locked screen (GitHub #380).
pub const INTENT_BURST_BUDGET_MS: u64 = INTENT_WINDOW_MS
    .saturating_add(DEFAULT_INFERENCE_ESTIMATE_MS)
    .saturating_add(FRAME_POLL_INTERVAL_MS);

/// What a burst needs (all borrowed from the presence worker).
pub struct IntentBurstContext<'a> {
    /// Warm camera.
    pub camera: &'a Arc<dyn CameraManager>,
    /// Vision pipeline (the same as the consensus).
    pub vision: &'a Arc<VisionPipeline>,
    /// Shared inference slot; the burst runs at background priority.
    pub inference: &'a InferenceGate,
    /// Eye-state backend.
    pub eye_state: &'a Arc<dyn EyeStateEstimator>,
    /// Presence thresholds (PAD and match), the same as the consensus.
    pub thresholds: ThresholdConfig,
    /// Monotonic clock of the caller.
    pub clock: fn() -> Result<u64, DaemonError>,
    /// The scanned owner (the only subject a frame may match).
    pub uid: u32,
    /// Presence face distance gate (GitHub #685), the same as the consensus.
    pub min_face_ratio: f32,
}

impl std::fmt::Debug for IntentBurstContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IntentBurstContext")
            .field("uid", &self.uid)
            .finish_non_exhaustive()
    }
}

/// How a burst ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntentBurstEnd {
    /// The owner made the gesture on frames that all matched and passed PAD: the caller may go
    /// on to its unlock re-checks.
    Confirmed,
    /// The machine expired or rejected the burst (the enum is the only detail a caller logs).
    NotConfirmed(IntentOutcome),
    /// A PAM request appeared; nothing was decided.
    Preempted,
    /// A model, inference job or clock failure; never an unlock.
    Aborted(ReasonClass),
}

/// Face verdict and eye state of one evaluated frame, or why the burst must stop.
enum Judged {
    Frame(FaceCheck, EyeOpenness),
    Abort(ReasonClass),
}

/// Whether a capture taken at `timestamp_ns` is still fresh at `now_ns` (`MAX_FRAME_AGE_NS`).
fn is_fresh(timestamp_ns: u64, now_ns: u64) -> bool {
    now_ns <= timestamp_ns || now_ns.saturating_sub(timestamp_ns) <= MAX_FRAME_AGE_NS
}

/// Any score: the machine judges the face first and never reads the eyes of a frame that is not
/// matched.
const UNREAD_EYES: EyeOpenness = EyeOpenness {
    left: 1.0,
    right: 1.0,
};

fn judge(
    ctx: &IntentBurstContext<'_>,
    aggregator: &CaptureClassifier,
    template: &[f32],
    result: Result<soos_vision::PipelineOutput, VisionError>,
    eyes: Option<Result<EyeOpenness, InferenceError>>,
) -> Judged {
    match result {
        Ok(output) => {
            let similarity = soos_vision::cosine_similarity(template, output.embedding.as_slice())
                .unwrap_or(0.0);
            let evaluation = FrameEvaluation::new(
                1,
                output.pad_result.is_live,
                output.pad_result.score,
                similarity,
            );
            let face = match aggregator.classify(&evaluation) {
                FrameClass::Passing => FaceCheck::Matched(SubjectTag(u64::from(ctx.uid))),
                FrameClass::Spoof => FaceCheck::PadFailed,
                FrameClass::NoFace | FrameClass::MultipleFaces | FrameClass::NoMatch => {
                    FaceCheck::NotMatched
                }
            };
            match eyes {
                Some(Ok(eyes)) => Judged::Frame(face, eyes),
                Some(Err(err)) => {
                    // The error text never carries a crop or a score.
                    warn!(error = %err, "Eye-state backend failed during the intent burst");
                    Judged::Abort(ReasonClass::ModelUnavailable)
                }
                None => Judged::Abort(ReasonClass::InternalError),
            }
        }
        Err(VisionError::PadFailed { .. } | VisionError::IrLivenessGateFailed { .. }) => {
            Judged::Frame(FaceCheck::PadFailed, UNREAD_EYES)
        }
        Err(
            VisionError::NoFaceDetected
            | VisionError::MultipleFacesDetected { .. }
            | VisionError::FaceBelowConfidence { .. }
            | VisionError::FaceTooSmall { .. }
            | VisionError::FaceBlurred { .. }
            | VisionError::FaceTooClose { .. }
            | VisionError::InconsistentFaceGeometry { .. }
            | VisionError::FaceTooFar
            | VisionError::NoColour,
        ) => Judged::Frame(FaceCheck::NotMatched, UNREAD_EYES),
        Err(VisionError::Inference(err)) => {
            warn!(error = %err, "Vision neural inference failure during the intent burst");
            Judged::Abort(ReasonClass::ModelUnavailable)
        }
        Err(err) => {
            warn!(error = %err, "Vision pipeline error during the intent burst");
            Judged::Abort(ReasonClass::InternalError)
        }
    }
}

/// Runs one bounded burst against `template` and waits for `gesture` (see the module docs).
pub async fn run_intent_burst(
    ctx: &IntentBurstContext<'_>,
    template: &[f32],
    gesture: IntentGesture,
) -> IntentBurstEnd {
    let aggregator = CaptureClassifier::new(ctx.thresholds);
    let mut machine = IntentMachine::new(gesture);
    let budget = Duration::from_millis(INTENT_BURST_BUDGET_MS);
    let started = Instant::now();
    let mut last_sequence: Option<u64> = None;

    loop {
        let elapsed = started.elapsed();
        if elapsed >= budget {
            break;
        }
        // Background priority: never start an inference while a PAM request is registered.
        if ctx.inference.interactive_demand() > 0 {
            debug!("Interactive request registered; intent burst preempted");
            return IntentBurstEnd::Preempted;
        }
        let Ok(now_ns) = (ctx.clock)() else {
            return IntentBurstEnd::Aborted(ReasonClass::InternalError);
        };
        let fresh_frame = ctx
            .camera
            .latest_frame()
            .filter(|frame| last_sequence != Some(frame.sequence));
        if let Some(frame) = fresh_frame {
            last_sequence = Some(frame.sequence);
            if frame.timestamp_mono_ns == 0 {
                // No capture time: the gesture timing cannot be trusted (fail closed).
                return IntentBurstEnd::NotConfirmed(IntentOutcome::Rejected(
                    RejectReason::NonMonotonicTime,
                ));
            }
            if is_fresh(frame.timestamp_mono_ns, now_ns) {
                if let Some(permit) = ctx.inference.try_acquire_background() {
                    let vision = Arc::clone(ctx.vision);
                    let eye_state = Arc::clone(ctx.eye_state);
                    let job_frame = Arc::clone(&frame);
                    let min_face_ratio = ctx.min_face_ratio;
                    let job = ctx.inference.run(permit, move || {
                        let result =
                            vision.process_frame_with_min_face_ratio(&job_frame, min_face_ratio);
                        let eyes = result.as_ref().ok().map(|output| {
                            eye_state.eye_openness(
                                &output.aligned_crop_rgb,
                                EYE_STATE_INPUT_EDGE,
                                EYE_STATE_INPUT_EDGE,
                            )
                        });
                        (result, eyes)
                    });
                    let (result, eyes) = match job.await {
                        Ok(output) => output,
                        Err(err) => {
                            warn!(error = %err, "Intent burst inference job failed; failing closed");
                            return IntentBurstEnd::Aborted(ReasonClass::InternalError);
                        }
                    };
                    let (face, eyes) = match judge(ctx, &aggregator, template, result, eyes) {
                        Judged::Frame(face, eyes) => (face, eyes),
                        Judged::Abort(reason) => return IntentBurstEnd::Aborted(reason),
                    };
                    let outcome = machine.observe(&IntentFrame {
                        t_ms: frame.timestamp_mono_ns / 1_000_000,
                        face,
                        left_eye_open: eyes.left,
                        right_eye_open: eyes.right,
                    });
                    match outcome {
                        IntentOutcome::Pending => {}
                        IntentOutcome::Confirmed => return IntentBurstEnd::Confirmed,
                        other => return IntentBurstEnd::NotConfirmed(other),
                    }
                }
            }
        }
        let remaining = budget.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(FRAME_POLL_INTERVAL_MS).min(remaining)).await;
    }
    IntentBurstEnd::NotConfirmed(IntentOutcome::Expired)
}
