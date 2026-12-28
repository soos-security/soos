//! Background camera streaming and neural inference worker thread.

#![forbid(unsafe_code)]
#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "FPS calculation, frame rate timing, and latency measurements"
)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use arc_swap::ArcSwapOption;
use eframe::egui;
use soos_biometric_store::BiometricTemplate;
use soos_camera_v4l::CameraManager;
use soos_enrollment_cli::guided_enrollment::LivenessPolicy;
use soos_enrollment_cli::guided_enrollment::{
    EnrollmentStep, EnrollmentStepFeedback, GuidedEnrollmentSession,
};
use soos_inference_ort::FaceDetection;
use soos_vision::matcher::cosine_similarity;
use soos_vision::{PadInputModality, VisionAnalysis, VisionPipeline};
use zeroize::Zeroizing;

use crate::state::LatestFrameData;

/// Shared commands and inputs passed from GUI thread to worker thread.
#[derive(Default)]
pub struct WorkerSharedInput {
    /// Active guided enrollment session, set by [`Self::set_enrollment_session`].
    pub enrollment_session: Mutex<Option<GuidedEnrollmentSession>>,
    /// What the Enrollment page shows of the session: a copy made with each frame, so the window
    /// never waits for the worker.
    pub enrollment_reading: ArcSwapOption<EnrollmentReading>,
    /// Number of the frame that the Enrollment page shows, 0 while it shows none. A frame reaches
    /// the session only when the one before it is this one: nothing is sampled that nobody sees.
    pub enrollment_seen: AtomicU64,
    /// Active reference embedding for live 1-to-1 verification testing: a copy of the enrolled
    /// template embedding, wiped when it is replaced, cleared or dropped (GitHub #298).
    pub match_reference: Mutex<Option<Zeroizing<Vec<f32>>>>,
    /// Live match score of the last analysed frame against the reference embedding; `None` when
    /// that frame gave no embedding, so a score never outlives its face (GitHub #920).
    pub live_match_score: Mutex<Option<f32>>,
    /// No page shows the camera (GitHub #920): the worker neither asks for pictures nor keeps the
    /// camera awake.
    pub camera_idle: AtomicBool,
    /// The last picture as egui wants it, with the number of its frame. It is made here because the
    /// window has no time to lose, and [`Self::take_drawing`] leaves nothing behind.
    drawing: Mutex<Option<(u64, egui::ColorImage)>>,
}

impl WorkerSharedInput {
    /// Starts a session, or ends the current one. Nothing is left of the one before: neither its
    /// samples nor what it said last (the worker copies that while it holds the same lock).
    pub fn set_enrollment_session(&self, session: Option<GuidedEnrollmentSession>) {
        let mut current = self
            .enrollment_session
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *current = session;
        self.enrollment_reading.store(None);
    }

    pub(crate) fn put_drawing(&self, drawing: Option<(u64, egui::ColorImage)>) {
        *self.drawing.lock().unwrap_or_else(PoisonError::into_inner) = drawing;
    }

    /// The drawing of `frame`, once: made now when the worker has already gone on to another one.
    pub fn take_drawing(&self, frame: &LatestFrameData) -> egui::ColorImage {
        let ready = self
            .drawing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        ready
            .filter(|(sequence, _)| *sequence == frame.sequence)
            .map_or_else(|| drawing(frame), |(_, drawing)| drawing)
    }

    /// Lets go of a drawing that no page will show.
    pub fn forget_drawing(&self) {
        self.put_drawing(None);
    }

    /// The last picture and its match score, both of the same analysis: the worker publishes them
    /// while it holds the lock of the session.
    pub fn take(
        &self,
        slot: &ArcSwapOption<LatestFrameData>,
    ) -> (Option<Arc<LatestFrameData>>, Option<f32>) {
        let _published = self
            .enrollment_session
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let frame = slot.load_full();
        let score = *self
            .live_match_score
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        (frame, score)
    }
}

fn drawing(frame: &LatestFrameData) -> egui::ColorImage {
    egui::ColorImage::from_rgb([frame.width as usize, frame.height as usize], &frame.rgb)
}

/// Replaces the live-verification match reference after a profile selection (GitHub #298).
///
/// `template` is the stored template of the selected profile, or `None` when the lookup
/// failed or found nothing. Only a template of the loaded embedding model (same id, same
/// dimension, [`soos_inference_ort::template_matches_model`]) becomes the reference; a
/// foreign or missing template clears it (GitHub #278).
///
/// The score computed against the previous reference is withdrawn in the same critical
/// section that installs the new reference: the worker writes scores while it holds the
/// reference lock ([`update_live_match_score`]), so no stale score can be displayed for the
/// new selection. A poisoned lock is recovered so that the reference and score are cleared
/// in every case (display-only state, no invariant to protect).
///
/// Returns the re-enrollment note to display for a foreign template, `None` otherwise (the
/// note of a previous selection is therefore always replaced).
pub fn select_match_reference(
    shared: &WorkerSharedInput,
    template: Option<&BiometricTemplate>,
    loaded_model_id: &str,
    loaded_dimension: Option<usize>,
) -> Option<String> {
    let current = template.filter(|t| {
        soos_inference_ort::template_matches_model(
            loaded_model_id,
            loaded_dimension,
            &t.model_id,
            t.embedding.len(),
        )
    });
    let note = match (template, current) {
        (Some(t), None) => Some(format!(
            "Re-enrollment required: this template was enrolled with model '{}' ({}-D)",
            t.model_id,
            t.embedding.len()
        )),
        _ => None,
    };

    let mut ref_guard = shared
        .match_reference
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // The template is cloned straight into a new `Zeroizing` container (no plain `Vec`
    // intermediate); assigning drops, and therefore wipes, the previous reference.
    *ref_guard = current.map(|t| t.embedding.clone());
    let mut score_guard = shared
        .live_match_score
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *score_guard = None;
    drop(score_guard);
    drop(ref_guard);

    note
}

/// Publishes the cosine score of `live` against the current match reference, if any.
///
/// The reference lock is held while the score is written, so a score is always computed
/// against the reference that is current when it becomes visible (GitHub #298).
pub fn update_live_match_score(shared: &WorkerSharedInput, live: &[f32]) {
    if let Ok(ref_guard) = shared.match_reference.lock() {
        if let Some(ref_emb) = ref_guard.as_ref() {
            if let Ok(score) = cosine_similarity(ref_emb, live) {
                if let Ok(mut score_guard) = shared.live_match_score.lock() {
                    *score_guard = Some(score);
                }
            }
        }
    }
}

/// Withdraws the live match score of a frame that has no face to compare.
fn clear_live_match_score(shared: &WorkerSharedInput) {
    *shared
        .live_match_score
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// Feedback shown by the GUI guided enrollment (GitHub #304): the session's own feedback, or
/// the GUI-level refusal of a frame holding more than one face. The page has the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuiEnrollmentFeedback {
    /// Feedback of the guided enrollment session.
    Step(EnrollmentStepFeedback),
    /// The frame holds several faces: nothing was sampled and the live streak was broken.
    OneFaceOnly,
}

/// The numbers of the session after one frame. Nothing here is biometric.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollmentReading {
    /// Number of that frame ([`LatestFrameData::sequence`]).
    pub sequence: u64,
    /// The angle being captured.
    pub step: EnrollmentStep,
    /// Samples that the session holds, of [`GUI_GUIDED_SAMPLES`].
    pub taken: u8,
    /// Refused pictures since the session started.
    pub refusals: usize,
    /// Repeated refusals have ended the session: it holds nothing any more.
    pub stopped: bool,
    /// What the session says of that frame; `None` when the frame was not given to it, or says
    /// nothing new.
    pub feedback: Option<GuiEnrollmentFeedback>,
}

impl EnrollmentReading {
    fn new(
        session: &GuidedEnrollmentSession,
        sequence: u64,
        feedback: Option<GuiEnrollmentFeedback>,
    ) -> Self {
        let share = session.progress_percent() / 100.0;
        Self {
            sequence,
            step: session.current_step(),
            taken: (share * f32::from(GUI_GUIDED_SAMPLES)).round() as u8,
            refusals: session.spoof_events(),
            stopped: session.is_aborted(),
            feedback,
        }
    }
}

/// Follows one analysed frame with the session. `seen`: the person saw the frame before it.
///
/// A frame that comes while nobody sees the page is not given to the session: it brings no sample
/// and no refusal, and nothing is lost. It still ends the live run when it does not hold one live
/// face, so a sample always follows an uninterrupted live run.
pub fn guide_enrollment(
    session: &mut GuidedEnrollmentSession,
    analysis: &VisionAnalysis,
    frame_width: u32,
    frame_height: u32,
    pad_threshold: f32,
    seen: bool,
) -> Option<GuiEnrollmentFeedback> {
    if seen {
        return guided_enrollment_feedback(
            session,
            analysis,
            frame_width,
            frame_height,
            pad_threshold,
        );
    }
    if analysis.face_count() != 1 || live_verdict(analysis, pad_threshold) != Some(true) {
        session.interrupt_liveness_streak();
    }
    None
}

/// Feeds one analyzed frame to the session and returns the GUI feedback to display.
///
/// A frame with more than one face ([`VisionAnalysis::face_count`]) is never sampled and
/// reports [`GuiEnrollmentFeedback::OneFaceOnly`]; every other frame goes through
/// [`feed_guided_enrollment`] (GitHub #304).
pub fn guided_enrollment_feedback(
    session: &mut GuidedEnrollmentSession,
    analysis: &VisionAnalysis,
    frame_width: u32,
    frame_height: u32,
    pad_threshold: f32,
) -> Option<GuiEnrollmentFeedback> {
    if analysis.face_count() > 1 {
        session.interrupt_liveness_streak();
        return Some(GuiEnrollmentFeedback::OneFaceOnly);
    }
    feed_guided_enrollment(session, analysis, frame_width, frame_height, pad_threshold)
        .map(GuiEnrollmentFeedback::Step)
}

/// Samples per step of a GUI guided enrollment session.
pub const GUI_GUIDED_SAMPLES_PER_STEP: usize = 4;
/// Samples of a whole session, for its four steps.
pub const GUI_GUIDED_SAMPLES: u8 = 4 * GUI_GUIDED_SAMPLES_PER_STEP as u8;

/// Creates the GUI guided enrollment session with the strict session-level liveness
/// policy (GitHub #217): k consecutive live frames per sample, abort on repeated spoofs.
pub fn new_guided_enrollment_session() -> GuidedEnrollmentSession {
    GuidedEnrollmentSession::with_liveness_policy(
        GUI_GUIDED_SAMPLES_PER_STEP,
        LivenessPolicy::strict(),
    )
}

/// Feeds one analyzed frame to a guided enrollment session.
///
/// - Not exactly one face ([`VisionAnalysis::face_count`], GitHub #304): the live streak is
///   broken and `None` is returned; no PAD verdict, sample or spoof event is taken from it
///   (the CLI enrollment rejects such frames in `process_frame` too).
///
/// - No usable face (no pose or embedding, no quality verdict): the live streak is broken
///   and `None` is returned (nothing new to report), unless the frame carries a spoof PAD
///   verdict, which is counted by the session (GitHub #285).
/// - Quality-gate rejection (GitHub #218): streak broken, `FaceQualityTooLow`.
/// - Face without a PAD verdict (crop or PAD failure): streak broken, `PromptHoldStill`;
///   it is not a spoof event, and no sample is recorded.
/// - Otherwise the frame is live when the model says live and the score reaches
///   `pad_threshold` (fail-closed on NaN); spoof frames are counted by the session. The
///   worker passes `VisionPipelineConfig::effective_pad_threshold` for the frame modality,
///   so this is the same decision as `VisionPipelineConfig::pad_passes` (GitHub #215).
pub fn feed_guided_enrollment(
    session: &mut GuidedEnrollmentSession,
    analysis: &VisionAnalysis,
    frame_width: u32,
    frame_height: u32,
    pad_threshold: f32,
) -> Option<EnrollmentStepFeedback> {
    if analysis.face_count() != 1 {
        session.interrupt_liveness_streak();
        return None;
    }
    if analysis.quality_rejection.is_some() {
        session.interrupt_liveness_streak();
        return Some(EnrollmentStepFeedback::FaceQualityTooLow);
    }
    let is_live = live_verdict(analysis, pad_threshold);
    let (Some(pose), Some(emb)) = (&analysis.pose, &analysis.embedding) else {
        // A spoof verdict counts even when no sample can be taken (GitHub #285), so
        // repeated attacks still abort the session.
        if is_live == Some(false) {
            return Some(session.record_presentation_attack());
        }
        session.interrupt_liveness_streak();
        return None;
    };
    let Some(is_live) = is_live else {
        session.interrupt_liveness_streak();
        return Some(EnrollmentStepFeedback::PromptHoldStill);
    };

    let is_centered = is_centered(&analysis.detections, frame_width, frame_height);
    Some(session.process_sample(pose, emb.as_slice(), is_live, is_centered))
}

/// Whether the liveness check accepts the face (fail-closed on NaN); `None` without a verdict.
fn live_verdict(analysis: &VisionAnalysis, pad_threshold: f32) -> Option<bool> {
    let pad = analysis.pad_result.as_ref()?;
    Some(pad.is_live && pad.score.is_finite() && pad.score >= pad_threshold)
}

/// Whether the middle of the first face is in the middle half of the frame, both ways.
pub fn is_centered(faces: &[FaceDetection], frame_width: u32, frame_height: u32) -> bool {
    faces.first().is_some_and(|d| {
        let center_x = (d.box_.x1 + d.box_.x2) * 0.5;
        let center_y = (d.box_.y1 + d.box_.y2) * 0.5;
        let w = frame_width as f32;
        let h = frame_height as f32;
        (center_x - w * 0.5).abs() < w * 0.25 && (center_y - h * 0.5).abs() < h * 0.25
    })
}

/// Wait between two worker iterations that found no new camera frame.
pub const WORKER_IDLE_POLL: Duration = Duration::from_millis(5);

/// Wait between two looks at [`WorkerSharedInput::camera_idle`] while no page shows the camera.
const CAMERA_IDLE_POLL: Duration = Duration::from_millis(20);

/// Delay before the next worker iteration: none right after a frame was analyzed, so the next
/// frame is picked up as soon as it is published, and [`WORKER_IDLE_POLL`] otherwise. A fixed
/// sleep after every frame added to the analysis time and skipped frames (about 27 instead of
/// 30 analyzed frames per second with a 25 ms analysis).
#[must_use]
pub const fn worker_idle_delay(analyzed_frame: bool) -> Duration {
    if analyzed_frame {
        Duration::ZERO
    } else {
        WORKER_IDLE_POLL
    }
}

/// Spawns the dedicated vision worker thread that continuously processes camera frames.
pub fn spawn_vision_worker(
    camera: Arc<dyn CameraManager>,
    pipeline: Arc<VisionPipeline>,
    latest_frame_slot: Arc<ArcSwapOption<LatestFrameData>>,
    shared_input: Arc<WorkerSharedInput>,
    running: Arc<AtomicBool>,
    egui_ctx: egui::Context,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("soos-gui-worker".to_string())
        .spawn(move || {
            let mut last_seq = u64::MAX;
            let mut last_fps_time = Instant::now();
            let mut frames_in_second = 0u32;
            let mut current_fps = None;
            // Whether a frame from the camera is currently published to the UI.
            let mut published = false;
            // Number of the frame published last. The camera counts from 0 again each time it
            // opens; the UI needs numbers that never come back.
            let mut number = 0u64;
            // The next frame does not follow the last one that was analysed.
            let mut gap = false;

            while running.load(Ordering::Acquire) {
                if shared_input.camera_idle.load(Ordering::Acquire) {
                    // The rate counted before the pause says nothing about the frames after it.
                    current_fps = None;
                    frames_in_second = 0;
                    last_fps_time = Instant::now();
                    gap = true;
                    std::thread::sleep(CAMERA_IDLE_POLL);
                    continue;
                }
                camera.notify_activity();
                let mut analyzed_frame = false;

                if let Some(frame) = camera.latest_frame() {
                    if frame.sequence != last_seq {
                        last_seq = frame.sequence;
                        analyzed_frame = true;
                        frames_in_second = frames_in_second.saturating_add(1);

                        let now = Instant::now();
                        let elapsed_fps = now.duration_since(last_fps_time).as_secs_f32();
                        if elapsed_fps >= 1.0 {
                            current_fps = Some((frames_in_second as f32) / elapsed_fps);
                            frames_in_second = 0;
                            last_fps_time = now;
                        }

                        let start_analysis = Instant::now();
                        match pipeline.analyze_frame(&frame) {
                            Ok(analysis) => {
                                let total_latency = start_analysis.elapsed().as_secs_f64() * 1000.0;

                                // Single liveness decision shared with the daemon pipeline
                                // (GitHub #215): enrollment gating and on-screen label alike.
                                let modality = PadInputModality::for_frame(&frame);
                                let is_live = analysis
                                    .pad_result
                                    .as_ref()
                                    .is_some_and(|p| pipeline.config().pad_passes(p, modality));

                                let pad_threshold =
                                    pipeline.config().effective_pad_threshold(modality);
                                let seen = number > 0
                                    && shared_input.enrollment_seen.load(Ordering::Acquire)
                                        == number;
                                number += 1;
                                let frame_data = LatestFrameData {
                                    // Zeroizing copies (GitHub #314, CAM-NEW-6).
                                    rgb: analysis.rgb.clone(),
                                    width: frame.width,
                                    height: frame.height,
                                    detections: analysis.detections.clone(),
                                    pad_result: analysis.pad_result.clone(),
                                    pad_live: is_live,
                                    pad_threshold,
                                    pose: analysis.pose,
                                    aligned_crop: analysis.aligned_crop.clone(),
                                    quality_rejection: analysis.quality_rejection,
                                    failed: false,
                                    pipeline_latency_ms: Some(total_latency),
                                    fps: current_fps,
                                    sequence: number,
                                };
                                shared_input.put_drawing(Some((number, drawing(&frame_data))));

                                // Held for a few microseconds: the picture is ready before, and
                                // the one it replaces is wiped after.
                                let mut session = shared_input
                                    .enrollment_session
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner);
                                let reading = session.as_mut().map(|session| {
                                    if gap {
                                        session.interrupt_liveness_streak();
                                    }
                                    let feedback = guide_enrollment(
                                        session,
                                        &analysis,
                                        frame.width,
                                        frame.height,
                                        pad_threshold,
                                        seen,
                                    );
                                    Arc::new(EnrollmentReading::new(session, number, feedback))
                                });
                                match &analysis.embedding {
                                    Some(emb) => {
                                        update_live_match_score(&shared_input, emb.as_slice());
                                    }
                                    None => clear_live_match_score(&shared_input),
                                }
                                let replaced = latest_frame_slot.swap(Some(Arc::new(frame_data)));
                                shared_input.enrollment_reading.store(reading);
                                drop(session);
                                drop(replaced);
                                gap = false;
                                published = true;
                                egui_ctx.request_repaint();
                            }
                            Err(err) => {
                                tracing::warn!(
                                    "Vision pipeline analysis failed on frame #{}: {}",
                                    frame.sequence,
                                    err
                                );
                                clear_live_match_score(&shared_input);
                                gap = true;
                                if let Ok(rgb_buf) = soos_vision::convert_to_rgb(
                                    &frame.data,
                                    frame.width,
                                    frame.height,
                                    frame.format,
                                ) {
                                    number += 1;
                                    let fallback_frame = LatestFrameData {
                                        rgb: Zeroizing::new(rgb_buf),
                                        width: frame.width,
                                        height: frame.height,
                                        detections: Vec::new(),
                                        pad_result: None,
                                        pad_live: false,
                                        pad_threshold: f32::NAN,
                                        pose: None,
                                        aligned_crop: None,
                                        quality_rejection: None,
                                        failed: true,
                                        pipeline_latency_ms: None,
                                        fps: current_fps,
                                        sequence: number,
                                    };
                                    shared_input.forget_drawing();
                                    latest_frame_slot.store(Some(Arc::new(fallback_frame)));
                                    published = true;
                                    egui_ctx.request_repaint();
                                }
                            }
                        }
                    }
                } else if published && !camera.is_ready() {
                    // The source failed or was switched: withdraw the frozen frame so the UI
                    // shows the camera status instead (GitHub #154 / #155).
                    latest_frame_slot.store(None);
                    shared_input.forget_drawing();
                    published = false;
                    gap = true;
                    egui_ctx.request_repaint();
                }

                let delay = worker_idle_delay(analyzed_frame);
                if !delay.is_zero() {
                    std::thread::sleep(delay);
                }
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DUI123: the drawing that the worker made is the one of the frame on screen, it is given once,
    /// and nothing of it stays here.
    #[test]
    fn test_dui123_a_drawing_is_of_its_frame_and_leaves_nothing_behind() {
        let frame = LatestFrameData {
            rgb: Zeroizing::new(vec![9; 12]),
            width: 2,
            height: 2,
            detections: Vec::new(),
            pad_result: None,
            pad_live: false,
            pad_threshold: 0.0,
            pose: None,
            aligned_crop: None,
            quality_rejection: None,
            failed: false,
            pipeline_latency_ms: None,
            fps: None,
            sequence: 7,
        };
        let input = WorkerSharedInput::default();
        let empty = || input.drawing.lock().is_ok_and(|slot| slot.is_none());
        let mark = egui::ColorImage::filled([2, 2], egui::Color32::RED);
        let own = drawing(&frame);
        assert_eq!(own.pixels, [egui::Color32::from_rgb(9, 9, 9); 4]);

        input.put_drawing(Some((7, mark.clone())));
        assert!(input.take_drawing(&frame) == mark, "ready");
        assert!(empty() && input.take_drawing(&frame) == own, "once");

        input.put_drawing(Some((8, mark.clone())));
        assert!(input.take_drawing(&frame) == own, "never another frame");
        assert!(empty());

        input.put_drawing(Some((7, mark)));
        input.forget_drawing();
        assert!(empty(), "no page shows the camera");
    }
}
