//! Shared camera wake and multi-frame PAD consensus (GitHub #147 / PAD-02, GitHub #323).
//!
//! Extracted verbatim from the dispatcher Step 8d-2 / 8e so that the PAM `Auth` path and the
//! presence auto-unlock scanner run exactly the same pipeline: capture freshness, inference
//! admission against the request deadline, `process_frame`, cosine match against the
//! enrolled template and the [`PadAggregator`] decision (`k` consecutive passing captures,
//! any spoof capture vetoes). The only difference between the callers is
//! [`InferencePriority`]: a `Background` run never waits for the inference slot and yields to
//! any interactive (PAM) request before each inference.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use tracing::{debug, warn};

use crate::error::DaemonError;
use crate::inference::{InferenceGate, InferencePriority, RequestDeadline};
use crate::lock_state::FaceMarker;
use crate::pipeline::{FRAME_POLL_INTERVAL_MS, MAX_FRAME_AGE_NS};
use soos_camera_v4l::{CameraManager, Frame};
use soos_policy::{
    AttentionConfig, AttentionPose, AttentionRefusal, AttentionSample, AttentionState,
    AttentionTracker, ConsensusDecision, FrameClass, FrameEvaluation, PadAggregator,
    ThresholdConfig,
};
use soos_protocol::types::{ReasonClass, Verdict};
use soos_vision::VisionPipeline;

tokio::task_local! {
    /// The face-in-view marker of the lock-screen scan the current task runs (GitHub #840),
    /// set only by [`observe_faces`].
    static FACE_MARKER: FaceMarker;
}

/// Runs `run` (a [`run_face_consensus`] or [`run_face_consensus_gated`] future) so that every
/// capture in which the face detector found a face stamps `marker` (GitHub #840, owner
/// decisions of 2026-12-20: the opt-in lock-screen eyes show their scan look only when a face is
/// in view). A detector hit is a capture whose result is a face, whatever happens after the
/// detection: one face (live or not, matching or not), several faces, a quality-gate rejection,
/// a face too far, a presentation-attack refusal, or an error of a later stage. No face, a face
/// below the detector confidence, an input error before the detection and an inference error
/// (whose stage is unknown) are not hits. An inference cut off by the deadline counts as a hit
/// whatever it would have found, so the bit never tells a slow live face from a spoof veto
/// (VPAD-01, GitHub #631). Without this wrapper nothing is stamped (the absence-lock probe).
pub async fn observe_faces<F: std::future::Future>(marker: FaceMarker, run: F) -> F::Output {
    FACE_MARKER.scope(marker, run).await
}

/// Whether one capture result shows that the face detector found a face (see [`observe_faces`]).
fn detector_hit<T>(result: &Result<T, soos_vision::VisionError>) -> bool {
    use soos_vision::VisionError;
    matches!(
        result,
        Ok(_)
            | Err(VisionError::PadFailed { .. }
                | VisionError::IrLivenessGateFailed { .. }
                | VisionError::MultipleFacesDetected { .. }
                | VisionError::FaceTooSmall { .. }
                | VisionError::FaceBlurred { .. }
                | VisionError::FaceTooClose { .. }
                | VisionError::InconsistentFaceGeometry { .. }
                | VisionError::FaceTooFar
                | VisionError::NoColour
                // Errors after the detection, whether or not presentation-attack detection
                // passed, so the bit never depends on its outcome (candid review F1).
                | VisionError::MissingLandmarks
                | VisionError::AlignmentFailed(_)
                | VisionError::InvalidPadEnsemble { .. }
                | VisionError::DimensionMismatch { .. }
                | VisionError::DegenerateEmbedding(_))
    )
}

/// Upper bound of the camera wake wait for one decision (formerly the literal 1200 ms of
/// dispatcher Step 8d-2).
pub const MAX_CAMERA_WAKE_WAIT_MS: u64 = 1200;

/// Camera wake wait used when the client sent no usable deadline (formerly the literal
/// 1000 ms of dispatcher Step 8d-2).
pub const DEFAULT_CAMERA_WAKE_WAIT_MS: u64 = 1000;

/// Poll interval of the camera wake wait (formerly the literal 15 ms).
pub const CAMERA_WAKE_POLL_MS: u64 = 15;

/// Largest excess of `CLOCK_BOOTTIME` elapsed time over `CLOCK_MONOTONIC` elapsed time
/// tolerated inside one consensus run (GitHub #532, review finding G203-01).
///
/// Both clocks advance together while the system runs; only a suspend makes the boot clock
/// run ahead. The tolerance absorbs the scheduling jitter between the two clock reads; a real
/// suspend is never shorter than it.
pub const MAX_SUSPEND_GAP_NS: u64 = 50_000_000;

/// Whether a system suspend happened between the start readings (`mono_start_ns`,
/// `boot_start_ns`) and the current readings (`mono_now_ns`, `boot_now_ns`): the boot clock
/// (suspend included) advanced more than the monotonic clock (suspend excluded) by more than
/// [`MAX_SUSPEND_GAP_NS`] (GitHub #532).
///
/// A boot clock that went backwards is reported as a suspend (fail closed). A monotonic clock
/// ahead of the boot clock is never one.
#[must_use]
pub const fn suspend_gap_exceeded(
    mono_start_ns: u64,
    boot_start_ns: u64,
    mono_now_ns: u64,
    boot_now_ns: u64,
) -> bool {
    let Some(boot_elapsed) = boot_now_ns.checked_sub(boot_start_ns) else {
        return true;
    };
    let mono_elapsed = mono_now_ns.saturating_sub(mono_start_ns);
    boot_elapsed.saturating_sub(mono_elapsed) > MAX_SUSPEND_GAP_NS
}

/// Everything one consensus run reads; borrowed, nothing owned.
pub struct ConsensusContext<'a> {
    /// Shared camera manager (only `latest_frame` is used here).
    pub camera: &'a Arc<dyn CameraManager>,
    /// Shared vision pipeline.
    pub vision: &'a Arc<VisionPipeline>,
    /// Shared inference gate (single slot).
    pub inference: &'a InferenceGate,
    /// Thresholds copied from the shared `AuthorizationEngine`.
    pub thresholds: ThresholdConfig,
    /// Monotonic clock of the caller.
    pub clock: fn() -> Result<u64, DaemonError>,
    /// Boot clock of the caller (`CLOCK_BOOTTIME` in production, suspend included): read with
    /// `clock` to finalize a run that a system suspend interrupted (GitHub #532).
    pub boot_clock: fn() -> Result<u64, DaemonError>,
    /// Who runs the consensus.
    pub priority: InferencePriority,
    /// Target UID, for log lines only.
    pub uid: u32,
    /// Presence face distance gate (GitHub #685): every capture goes through
    /// [`soos_vision::VisionPipeline::process_frame_with_min_face_ratio`] with this value, so a
    /// face whose smaller box side divided by the frame width is below it is refused after
    /// detection and before PAD and the embedding. Only the presence worker sets a value
    /// other than [`soos_vision::MIN_FACE_RATIO_OFF`]; the PAM dispatcher always passes the
    /// off value.
    pub min_face_ratio: f32,
}

impl std::fmt::Debug for ConsensusContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsensusContext")
            .field("camera", &"<dyn CameraManager>")
            .field("vision", &"<VisionPipeline>")
            .field("priority", &self.priority)
            .field("uid", &self.uid)
            .finish_non_exhaustive()
    }
}

/// Outcome of one consensus run.
#[derive(Debug)]
pub enum ConsensusRun {
    /// The loop ended normally (`Allow`, `SpoofVetoed`, or `Pending` at the deadline).
    Decided {
        /// Aggregate decision.
        decision: ConsensusDecision,
        /// Captures evaluated by the aggregator.
        frames_evaluated: usize,
        /// Consecutive passing captures at the end of the run.
        consecutive_passing: usize,
        /// Whether the last capture seen was stale.
        last_capture_stale: bool,
        /// First spoof-classified capture (only used by the `Auth` evidence path).
        spoof_capture: Option<Arc<Frame>>,
        /// Longest run of consecutive captures that showed an **empty but usable** scene: the
        /// detector found zero faces **and** the frame was bright and structured enough to
        /// have shown one ([`soos_vision::frame_scene_usable`]). Counted at
        /// [`InferencePriority::Background`] only (always `0` for `Interactive`). Any capture
        /// that is not such an observation (a face, a quality rejection, a dark, bright or
        /// flat frame) ends the run: darkness never counts as absence (GitHub #516).
        absence_streak: u32,
        /// Captures refused by the presence face distance gate (GitHub #685): always `0`
        /// unless [`ConsensusContext::min_face_ratio`] turns the gate on.
        too_far_captures: u32,
        /// Whether the deadline cut off an inference in flight ([`InferencePriority::Interactive`]
        /// only). Its result is unknown, so an answer must not depend on it: a live face takes
        /// longer than a spoof, whose embedding is never computed (VPAD-01, GitHub #631).
        inference_abandoned: bool,
    },
    /// A failure the dispatcher answers with this verdict (clock error, inference job
    /// panic/cancel, `VisionError::Inference`, other `VisionError`).
    Aborted {
        /// Verdict to render.
        verdict: Verdict,
        /// Reason to render.
        reason: ReasonClass,
        /// Error reported after the response, if any.
        completion_error: Option<DaemonError>,
    },
    /// Background priority only: an interactive request appeared; nothing was decided.
    Preempted,
}

/// Outcome of one consensus run with the presence attention gate (GitHub #686).
#[derive(Debug)]
pub struct GatedConsensusRun {
    /// The run; with a gate, an `Allow` the head pose never confirmed is returned as
    /// `Decided { decision: Pending(Some(FrameClass::Passing)), .. }`.
    pub run: ConsensusRun,
    /// `Some` only when the PAD consensus allowed and the gate held the run back: the last
    /// refusal of the tracker (the only attention detail a caller may log).
    pub attention_refusal: Option<AttentionRefusal>,
}

/// Attention tracker of one gated run and its last refusal.
struct AttentionGate {
    tracker: AttentionTracker,
    last_refusal: Option<AttentionRefusal>,
}

impl AttentionGate {
    /// Feeds one evaluated capture; `true` when the tracker is `Attending` after it.
    fn observe(&mut self, sample: AttentionSample) -> bool {
        match self.tracker.observe(sample) {
            AttentionState::Attending => true,
            AttentionState::Dwelling => false,
            AttentionState::Refused(refusal) => {
                self.last_refusal = Some(refusal);
                false
            }
        }
    }
}

/// Whether a capture taken at `timestamp_ns` is still fresh at `now_ns` (`MAX_FRAME_AGE_NS`).
///
/// Captures without a timestamp, or stamped in the future, are accepted as before.
fn is_frame_fresh(timestamp_ns: u64, now_ns: u64) -> bool {
    if timestamp_ns > 0 && now_ns > timestamp_ns {
        now_ns.saturating_sub(timestamp_ns) <= MAX_FRAME_AGE_NS
    } else {
        true
    }
}

/// Waits at most `max_wake` for the camera to become ready (call `notify_activity` first).
///
/// Returns `camera.is_ready()` at the end of the wait; returns at once for a ready camera.
pub async fn wake_camera(camera: &Arc<dyn CameraManager>, max_wake: Duration) -> bool {
    if !camera.is_ready() {
        let wake_start = Instant::now();
        while !camera.is_ready() && wake_start.elapsed() < max_wake {
            tokio::time::sleep(Duration::from_millis(CAMERA_WAKE_POLL_MS)).await;
        }
    }
    camera.is_ready()
}

/// Classifies single captures with the consensus' own per-frame rules (face count, PAD, match
/// threshold). The double-blink intent burst of GitHub #680 judges every burst frame like a
/// consensus capture through it, so the one [`PadAggregator`] construction site stays in this
/// module (PAU10).
pub struct CaptureClassifier(PadAggregator);

impl CaptureClassifier {
    /// A classifier with the consensus defaults and `thresholds`.
    #[must_use]
    pub fn new(thresholds: ThresholdConfig) -> Self {
        Self(PadAggregator::with_defaults(thresholds))
    }

    /// The class of one capture, exactly as the consensus classifies it.
    #[must_use]
    pub fn classify(&self, evaluation: &FrameEvaluation) -> FrameClass {
        self.0.classify(evaluation)
    }
}

/// Builds the `Decided` outcome from the aggregator state.
///
/// `suspended` (GitHub #532): a run that a system suspend interrupted never reports `Allow`
/// (it is finalized as `Pending` before such a capture is recorded; this is the backstop).
fn decided(
    aggregator: &PadAggregator,
    last_capture_stale: bool,
    spoof_capture: Option<Arc<Frame>>,
    absence_streak: u32,
    suspended: bool,
    too_far_captures: u32,
    inference_abandoned: bool,
) -> ConsensusRun {
    let decision = match aggregator.decision() {
        ConsensusDecision::Allow if suspended => ConsensusDecision::Pending(None),
        decision => decision,
    };
    ConsensusRun::Decided {
        decision,
        frames_evaluated: usize::try_from(aggregator.frames_evaluated()).unwrap_or(usize::MAX),
        consecutive_passing: aggregator.consecutive_passing(),
        last_capture_stale,
        spoof_capture,
        absence_streak,
        too_far_captures,
        inference_abandoned,
    }
}

/// Start readings of both clocks of one consensus run (GitHub #532).
struct SuspendGuard {
    mono_start_ns: u64,
    boot_start_ns: u64,
}

impl SuspendGuard {
    /// Reads both clocks, monotonic first, then boot ([`Self::suspended`] reads them in the
    /// opposite order). A delay between two reads (preemption on a loaded host) then always
    /// counts as monotonic time rather than boot time, so it shrinks the measured gap and can
    /// never fake a suspend. It opens no bypass: a suspend that lands between the two reads
    /// of [`Self::suspended`] happened after the inference was recorded, like one right after
    /// the check.
    fn start(ctx: &ConsensusContext<'_>) -> Result<Self, DaemonError> {
        let mono_start_ns = (ctx.clock)()?;
        let boot_start_ns = (ctx.boot_clock)()?;
        Ok(Self {
            mono_start_ns,
            boot_start_ns,
        })
    }

    /// Whether a system suspend happened since [`Self::start`]. Reads the boot clock first,
    /// then the monotonic clock (see [`Self::start`]).
    fn suspended(&self, ctx: &ConsensusContext<'_>) -> Result<bool, DaemonError> {
        let boot_now_ns = (ctx.boot_clock)()?;
        let mono_now_ns = (ctx.clock)()?;
        Ok(suspend_gap_exceeded(
            self.mono_start_ns,
            self.boot_start_ns,
            mono_now_ns,
            boot_now_ns,
        ))
    }
}

/// `Aborted` for a clock that could not be read (the error is reported after the response).
fn clock_aborted(err: DaemonError) -> ConsensusRun {
    ConsensusRun::Aborted {
        verdict: Verdict::Unavailable,
        reason: ReasonClass::InternalError,
        completion_error: Some(err),
    }
}

/// `Aborted` with no completion error.
const fn aborted(verdict: Verdict, reason: ReasonClass) -> ConsensusRun {
    ConsensusRun::Aborted {
        verdict,
        reason,
        completion_error: None,
    }
}

/// Runs the multi-frame PAD consensus against `template` until `deadline`.
///
/// `Interactive`: identical to the former dispatcher Step 8e (`acquire_within`, never
/// `Preempted`). `Background`: before every inference it returns `Preempted` if an
/// interactive request is registered, and acquires the slot only through
/// [`InferenceGate::try_acquire_background`] (a busy slot is polled again after
/// `FRAME_POLL_INTERVAL_MS`, never waited for).
///
/// Deadline (VPAD-01, GitHub #631): an `Interactive` run never waits past `deadline` for an
/// inference in flight. That capture is not recorded (no pass, no veto) and the run is finalized
/// with the captures already evaluated (`ConsensusRun::Decided::inference_abandoned`); the job
/// keeps the inference slot until it ends. A `Background` run answers nobody and waits for its
/// inference.
///
/// Suspend (GitHub #532): `CLOCK_MONOTONIC` and the `Instant` bound of `deadline` stop during
/// a system suspend, so a run frozen part-way would keep its budget after resume and could
/// record its final pass on a pre-suspend image. Both clocks are read when the run starts; at
/// the top of every iteration and after every inference returns (before its capture is
/// recorded, hence before any `Allow`), a boot clock ahead of the monotonic clock by more than
/// [`MAX_SUSPEND_GAP_NS`] finalizes the run as `Pending` (fail closed). A clock read failure
/// aborts it (`Unavailable` / `InternalError`).
///
/// Face distance (GitHub #685): with [`ConsensusContext::min_face_ratio`] on, a capture whose
/// face is too far from the screen (`VisionError::FaceTooFar`) is unusable, like a quality-gate
/// rejection: never a pass, never a veto, never an absence observation. Nothing is logged per
/// capture; the run reports the count in `ConsensusRun::Decided::too_far_captures`.
pub async fn run_face_consensus(
    ctx: &ConsensusContext<'_>,
    template: &[f32],
    deadline: RequestDeadline,
) -> ConsensusRun {
    consensus_loop(ctx, template, deadline, None).await
}

/// [`run_face_consensus`] with the presence attention gate (GitHub #686); `None` is exactly
/// [`run_face_consensus`].
///
/// With a gate, every evaluated capture is also an [`AttentionSample`] (capture timestamp,
/// `Some(ctx.uid)` only for a passing capture, head pose of the single face). The run breaks
/// on `Allow` only when the tracker is `Attending` on the same capture; otherwise it keeps
/// evaluating captures until the deadline. An `Allow` that the gate never confirmed is
/// returned as `Pending(Some(FrameClass::Passing))`, a plain non-match (never a veto).
pub async fn run_face_consensus_gated(
    ctx: &ConsensusContext<'_>,
    template: &[f32],
    deadline: RequestDeadline,
    attention: Option<AttentionConfig>,
) -> GatedConsensusRun {
    let mut gate = attention.map(|config| AttentionGate {
        tracker: AttentionTracker::new(config),
        last_refusal: None,
    });
    let run = consensus_loop(ctx, template, deadline, gate.as_mut()).await;
    let Some(gate) = gate else {
        return GatedConsensusRun {
            run,
            attention_refusal: None,
        };
    };
    match run {
        ConsensusRun::Decided {
            decision: ConsensusDecision::Allow,
            frames_evaluated,
            consecutive_passing,
            last_capture_stale,
            spoof_capture,
            absence_streak,
            too_far_captures,
            inference_abandoned,
        } if !gate.tracker.is_attending() => GatedConsensusRun {
            run: ConsensusRun::Decided {
                decision: ConsensusDecision::Pending(Some(FrameClass::Passing)),
                frames_evaluated,
                consecutive_passing,
                last_capture_stale,
                spoof_capture,
                absence_streak,
                too_far_captures,
                inference_abandoned,
            },
            attention_refusal: gate.last_refusal,
        },
        run => GatedConsensusRun {
            run,
            attention_refusal: None,
        },
    }
}

/// The consensus loop shared by [`run_face_consensus`] and [`run_face_consensus_gated`].
#[allow(
    clippy::too_many_lines,
    reason = "verbatim extraction of the dispatcher consensus loop (GitHub #323)"
)]
async fn consensus_loop(
    ctx: &ConsensusContext<'_>,
    template: &[f32],
    deadline: RequestDeadline,
    mut gate: Option<&mut AttentionGate>,
) -> ConsensusRun {
    // Multi-frame PAD consensus loop (GitHub #147 / PAD-02).
    // Allow requires k consecutive passing captures (live at or above the PAD
    // threshold and matching at or above the cosine threshold) inside a bounded
    // window; any spoof-classified capture vetoes the whole request (fail closed).
    let mut aggregator = PadAggregator::with_defaults(ctx.thresholds);
    let mut last_sequence: Option<u64> = None;
    let mut last_capture_stale = false;
    // First capture classified as a presentation attack (GitHub #261 / PAD-14),
    // kept only to seal it as opt-in evidence once the verdict is rendered.
    let mut spoof_capture: Option<Arc<Frame>> = None;
    // Presence absence signal (GitHub #516): the current and the longest run of empty,
    // usable-scene captures.
    let mut absence_run: u32 = 0;
    let mut absence_streak: u32 = 0;
    // GitHub #532: a system suspend during the run finalizes it as `Pending`.
    let suspend_guard = match SuspendGuard::start(ctx) {
        Ok(guard) => guard,
        Err(err) => {
            warn!(error = %err, "Clock query failed starting the consensus run");
            return clock_aborted(err);
        }
    };
    let mut suspended = false;
    let mut inference_abandoned = false;
    // GitHub #685: captures refused by the presence face distance gate (count only).
    let mut too_far_captures: u32 = 0;
    // GitHub #840: the face-in-view marker of the scan, when the caller observes faces.
    let face_marker = FACE_MARKER.try_with(FaceMarker::clone).ok();

    loop {
        let cur_ns = match (ctx.clock)() {
            Ok(ns) => ns,
            Err(err) => {
                warn!(error = %err, "Monotonic clock query failed checking loop deadline");
                return clock_aborted(err);
            }
        };

        match suspend_guard.suspended(ctx) {
            Ok(false) => {}
            Ok(true) => {
                warn!(
                    uid = ctx.uid,
                    "System suspend detected during the consensus; finalizing without Allow"
                );
                suspended = true;
                break;
            }
            Err(err) => {
                warn!(error = %err, "Clock query failed checking for a system suspend");
                return clock_aborted(err);
            }
        }

        if deadline.remaining(cur_ns).is_zero() {
            break;
        }

        if let Some(frame) = ctx.camera.latest_frame() {
            let is_new = match last_sequence {
                Some(seq) => frame.sequence != seq,
                None => true,
            };

            if is_new {
                last_sequence = Some(frame.sequence);

                if frame.timestamp_mono_ns < deadline.not_before_ns() {
                    // GitHub #329: a capture stamped before the window's lower bound
                    // (e.g. while the sensor's auto-exposure settles after a presence
                    // wake) is never evaluated: neither a pass nor a spoof, no admission,
                    // no inference, no estimate decay. An unknown stamp (0) under a bound
                    // is never treated as settled. Bound 0 (every PAM request) skips nothing.
                } else if is_frame_fresh(frame.timestamp_mono_ns, cur_ns) {
                    last_capture_stale = false;

                    // Background priority (GitHub #323): never start an inference while a
                    // PAM request is registered.
                    if ctx.priority == InferencePriority::Background
                        && ctx.inference.interactive_demand() > 0
                    {
                        debug!("Interactive request registered; background consensus preempted");
                        return ConsensusRun::Preempted;
                    }

                    // Inference admission (GitHub #158 / #159). Never start an
                    // inference whose estimated duration exceeds the remaining budget,
                    // and never queue behind a busy inference slot past the last
                    // feasible start time: finalize with the current consensus instead.
                    let estimate = ctx.inference.estimate();
                    if !deadline.can_start(cur_ns, estimate) {
                        debug!(
                            estimate_ms = estimate.as_millis(),
                            "Remaining budget below the inference estimate; finalizing"
                        );
                        // GitHub #315 (DMN-NEW-2): with no capture evaluated, no
                        // measurement would ever lower an estimate above every
                        // client budget; decay it so face auth recovers. This
                        // request still fails closed.
                        if aggregator.frames_evaluated() == 0 {
                            ctx.inference.decay_estimate();
                        }
                        break;
                    }
                    let permit = match ctx.priority {
                        InferencePriority::Interactive => {
                            let max_wait = deadline.remaining(cur_ns).saturating_sub(estimate);
                            let Some(permit) = ctx.inference.acquire_within(max_wait).await else {
                                debug!("Inference slot still busy at the last feasible start; finalizing");
                                break;
                            };
                            Some(permit)
                        }
                        InferencePriority::Background => ctx.inference.try_acquire_background(),
                    };
                    if let Some(permit) = permit {
                        let start_ns = (ctx.clock)().unwrap_or(u64::MAX);
                        if !deadline.can_start(start_ns, ctx.inference.estimate()) {
                            drop(permit);
                            break;
                        }
                        if !is_frame_fresh(frame.timestamp_mono_ns, start_ns) {
                            // Aged while waiting for the slot: never evaluate it.
                            drop(permit);
                            continue;
                        }

                        // CPU inference on the bounded blocking pool; the async
                        // worker stays free for the accept loop and Status requests.
                        let vision = Arc::clone(ctx.vision);
                        let job_frame = Arc::clone(&frame);
                        let measure_scene = ctx.priority == InferencePriority::Background;
                        let min_face_ratio = ctx.min_face_ratio;
                        let job = ctx.inference.run(permit, move || {
                            let result = vision
                                .process_frame_with_min_face_ratio(&job_frame, min_face_ratio);
                            // Only a zero-face capture of the background (presence) path
                            // needs the lighting check; it never runs for PAM.
                            let scene_usable = measure_scene
                                && matches!(&result, Err(soos_vision::VisionError::NoFaceDetected))
                                && soos_vision::frame_scene_usable(&job_frame);
                            (result, scene_usable)
                        });
                        let outcome = match ctx.priority {
                            // VPAD-01 (GitHub #631): a denial is released at the deadline, so
                            // never wait past it for an inference slower than its estimate: a
                            // late answer would tell a non-match from a spoof veto. The job
                            // ends on its own with its slot; its result is dropped.
                            InferencePriority::Interactive => {
                                let budget = deadline.remaining(start_ns);
                                let Ok(outcome) = tokio::time::timeout(budget, job).await else {
                                    debug!("Inference overran the deadline; finalizing without it");
                                    inference_abandoned = true;
                                    // A spoof veto stamps the face-in-view bit: so must this
                                    // capture, or the bit would tell the two apart.
                                    if let Some(marker) = face_marker.as_ref() {
                                        marker.mark(start_ns, None);
                                    }
                                    break;
                                };
                                outcome
                            }
                            InferencePriority::Background => job.await,
                        };
                        let (result, scene_usable) = match outcome {
                            Ok(result) => result,
                            Err(err) => {
                                warn!(error = %err, "Vision inference job failed; failing closed");
                                return aborted(Verdict::Unavailable, ReasonClass::InternalError);
                            }
                        };

                        // GitHub #532: an inference in flight at suspend finishes after resume
                        // on a pre-suspend image; never record it (no pass, no Allow).
                        match suspend_guard.suspended(ctx) {
                            Ok(false) => {}
                            Ok(true) => {
                                warn!(
                                    uid = ctx.uid,
                                    "System suspend detected during an inference; finalizing without Allow"
                                );
                                suspended = true;
                                break;
                            }
                            Err(err) => {
                                warn!(error = %err, "Clock query failed checking for a system suspend");
                                return clock_aborted(err);
                            }
                        }

                        // GitHub #840: a detector hit stamps the scan's face-in-view bit from the
                        // inference start (never from the result time alone).
                        if let Some(marker) = face_marker.as_ref() {
                            if detector_hit(&result) {
                                marker.mark(start_ns, (ctx.clock)().ok());
                            }
                        }

                        // GitHub #516: a zero-face capture proves an empty room only when the
                        // sensor could have seen a face (neither dark, blown out nor flat).
                        if scene_usable {
                            absence_run = absence_run.saturating_add(1);
                            absence_streak = absence_streak.max(absence_run);
                        } else {
                            absence_run = 0;
                        }

                        // GitHub #686: head pose of the single face, for the attention gate
                        // only (never logged).
                        let mut pose: Option<AttentionPose> = None;
                        let evaluation = match result {
                            Ok(output) => {
                                if gate.is_some() {
                                    let head = soos_vision::estimate_head_pose(&output.landmarks);
                                    pose = Some(AttentionPose {
                                        yaw_deg: head.yaw,
                                        pitch_deg: head.pitch,
                                    });
                                }
                                let sim = match soos_vision::cosine_similarity(
                                    template,
                                    output.embedding.as_slice(),
                                ) {
                                    Ok(s) => s,
                                    Err(e) => {
                                        warn!(error = %e, "Cosine similarity calculation error");
                                        0.0
                                    }
                                };
                                FrameEvaluation::new(
                                    1,
                                    output.pad_result.is_live,
                                    output.pad_result.score,
                                    sim,
                                )
                            }
                            Err(soos_vision::VisionError::PadFailed { score, threshold }) => {
                                debug!(
                                    score = score,
                                    threshold = threshold,
                                    "Presentation attack detected (PAD failed)"
                                );
                                FrameEvaluation::spoof(score)
                            }
                            Err(soos_vision::VisionError::IrLivenessGateFailed { reason }) => {
                                debug!(
                                    reason = %reason,
                                    "Presentation attack detected (IR liveness gate)"
                                );
                                FrameEvaluation::spoof(0.0)
                            }
                            Err(soos_vision::VisionError::NoFaceDetected) => {
                                debug!("Zero faces detected in capture");
                                FrameEvaluation::no_face()
                            }
                            Err(soos_vision::VisionError::MultipleFacesDetected { count }) => {
                                let count_u8 = u8::try_from(count).unwrap_or(u8::MAX);
                                debug!(count = count, "Multiple faces detected in capture");
                                FrameEvaluation::multiple_faces(count_u8)
                            }
                            Err(soos_vision::VisionError::FaceBelowConfidence { .. }) => {
                                debug!("Face detected below confidence threshold");
                                FrameEvaluation::no_face()
                            }
                            // Pre-PAD quality gate (GitHub #218, #632): an unusable capture,
                            // never a pass and never a veto. `FaceTooClose` must map exactly
                            // like `FaceTooSmall` / `FaceBlurred` (review VPAD-02, G202-01):
                            // a user leaning toward the camera must never arm the escalating
                            // back-off of GitHub #507.
                            Err(
                                soos_vision::VisionError::FaceTooSmall { .. }
                                | soos_vision::VisionError::FaceBlurred { .. }
                                | soos_vision::VisionError::FaceTooClose { .. }
                                // GitHub #508: keypoints not bound to the box.
                                | soos_vision::VisionError::InconsistentFaceGeometry { .. },
                            ) => {
                                debug!("Face rejected by the pre-PAD quality gate");
                                FrameEvaluation::no_face()
                            }
                            // ADR 2026-12-26 (F-040): an infrared picture, or a colour one too
                            // dark to have colours. Unusable, never an attack: the owner in dim
                            // light must not arm the back-off.
                            Err(soos_vision::VisionError::NoColour) => {
                                debug!("Face in a picture without colour; capture not used");
                                FrameEvaluation::no_face()
                            }
                            // GitHub #685: a face too far from the screen for presence
                            // unlock. Unusable, like the quality gate; counted, never logged
                            // per capture (no face size or ratio ever reaches a log line).
                            Err(soos_vision::VisionError::FaceTooFar) => {
                                too_far_captures = too_far_captures.saturating_add(1);
                                FrameEvaluation::no_face()
                            }
                            Err(soos_vision::VisionError::Inference(err)) => {
                                warn!(error = %err, "Vision neural inference failure");
                                return aborted(
                                    Verdict::Unavailable,
                                    ReasonClass::ModelUnavailable,
                                );
                            }
                            Err(err) => {
                                warn!(error = %err, "Vision pipeline processing error");
                                return aborted(Verdict::Unavailable, ReasonClass::InternalError);
                            }
                        };

                        let class = aggregator.record(&evaluation);
                        if class == FrameClass::Spoof && spoof_capture.is_none() {
                            spoof_capture = Some(Arc::clone(&frame));
                        }
                        // GitHub #686: every recorded capture is also an attention sample.
                        let attending = gate.as_deref_mut().is_none_or(|gate| {
                            gate.observe(AttentionSample {
                                timestamp_ns: frame.timestamp_mono_ns,
                                subject: (class == FrameClass::Passing).then_some(ctx.uid),
                                pose,
                            })
                        });
                        match aggregator.decision() {
                            ConsensusDecision::Allow if attending => break,
                            ConsensusDecision::Allow => {
                                debug!(
                                    uid = ctx.uid,
                                    "PAD consensus reached; waiting for the attention dwell"
                                );
                            }
                            ConsensusDecision::SpoofVetoed => {
                                warn!(
                                    uid = ctx.uid,
                                    captures_evaluated = aggregator.frames_evaluated(),
                                    "Presentation attack detected; vetoing request"
                                );
                                break;
                            }
                            ConsensusDecision::Pending(_) => {
                                debug!(
                                    class = ?class,
                                    consecutive_live = aggregator.consecutive_passing(),
                                    required = aggregator.config().required(),
                                    "Capture recorded; consensus pending"
                                );
                            }
                        }
                    } else {
                        // Background only: the slot is busy; poll again, never queue.
                        debug!("Inference slot busy; background consensus polls again");
                    }
                } else {
                    last_capture_stale = true;
                }
            }
        }

        // Deadline-aware poll: never sleep past the decision budget so the response
        // is always rendered before the connection timeout.
        let remaining = deadline.remaining((ctx.clock)().unwrap_or(u64::MAX));
        if remaining.is_zero() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(FRAME_POLL_INTERVAL_MS).min(remaining)).await;
    }

    decided(
        &aggregator,
        last_capture_stale,
        spoof_capture,
        absence_streak,
        suspended,
        too_far_captures,
        inference_abandoned,
    )
}
