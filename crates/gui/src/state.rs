//! Shared application state and telemetry data structures for the SOOS GUI.

#![forbid(unsafe_code)]
#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "Telemetry calculation and GUI coordinate conversions"
)]

use std::sync::Arc;

use soos_enrollment_cli::service::EnrolledUserSummary;
use soos_inference_ort::{FaceDetection, PadResult};
use soos_vision::ir_liveness::IR_MIN_MEAN_LUMA;
use soos_vision::pose::HeadPose;
use soos_vision::FaceQualityRejection;
use zeroize::Zeroizing;

use crate::enrollment_target::{
    process_default_enrollment_username, EnrollmentTarget, EnrollmentTargetError,
};
use crate::worker::EnrollmentReading;

/// Captured frame telemetry and neural model outputs ready for UI rendering.
///
/// The pixel buffers are zeroizing copies and `Debug` never prints them (GitHub #314,
/// CAM-NEW-6).
#[derive(Clone)]
pub struct LatestFrameData {
    /// RGB24 raw pixel buffer.
    pub rgb: Zeroizing<Vec<u8>>,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Raw detections from SCRFD face detector.
    pub detections: Vec<FaceDetection>,
    /// Presentation attack detection result.
    pub pad_result: Option<PadResult>,
    /// Pipeline liveness decision (`VisionPipelineConfig::pad_passes`) for `pad_result`; the
    /// only value the GUI displays as LIVE (GitHub #215, never a GUI-local threshold).
    pub pad_live: bool,
    /// Liveness from which that decision accepts a face, for this picture (colour or infrared).
    pub pad_threshold: f32,
    /// Estimated 3D head rotation pose.
    pub pose: Option<HeadPose>,
    /// 112x112 aligned face crop for preview.
    pub aligned_crop: Option<Zeroizing<Vec<u8>>>,
    /// Why the only face of the frame could not be judged, if so.
    pub quality_rejection: Option<FaceQualityRejection>,
    /// The analysis of the frame failed: only its picture and its size mean something.
    pub failed: bool,
    /// Time of the whole analysis in milliseconds; `None` when it failed.
    pub pipeline_latency_ms: Option<f64>,
    /// Analysed frames per second; `None` until one second was counted.
    pub fps: Option<f32>,
    /// Number of the frame. The worker counts the frames it publishes, from 1: a number never
    /// comes back, whatever the camera does.
    pub sequence: u64,
}

impl LatestFrameData {
    /// Whether the picture has no light in it: at most one pixel in a hundred is as bright as the
    /// darkest face that the infrared rule accepts.
    #[must_use]
    pub fn is_black(&self) -> bool {
        let seen = self.rgb.as_chunks::<3>().0.iter().step_by(31);
        let all = seen.len();
        let lit = |pixel: &&[u8; 3]| pixel.iter().any(|c| f32::from(*c) >= IR_MIN_MEAN_LUMA);
        seen.filter(lit).count() * 100 <= all
    }
}

impl std::fmt::Debug for LatestFrameData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LatestFrameData")
            .field("rgb_len", &self.rgb.len())
            .field("width", &self.width)
            .field("height", &self.height)
            .field("detections", &self.detections)
            .field("pad_result", &self.pad_result)
            .field("pad_live", &self.pad_live)
            .field("pose", &self.pose)
            .field(
                "aligned_crop_len",
                &self.aligned_crop.as_ref().map(|c| c.len()),
            )
            .field("quality_rejection", &self.quality_rejection)
            .field("failed", &self.failed)
            .field("pipeline_latency_ms", &self.pipeline_latency_ms)
            .field("fps", &self.fps)
            .field("sequence", &self.sequence)
            .finish_non_exhaustive()
    }
}

/// Where an enrolment stands, beside what its session says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum EnrollmentPhase {
    /// Nothing has started.
    #[default]
    Ready,
    /// The session takes samples, waits for Save, or was stopped.
    Running,
    /// The profile is being written.
    Saving,
    /// The profile of this account was written.
    Saved(EnrollmentTarget),
    /// The profile was not written, and why. The samples are kept.
    NotSaved(String),
}

/// State of the enrolment page.
#[derive(Debug, Clone)]
pub struct EnrollmentGuiState {
    /// Where the enrolment stands.
    pub phase: EnrollmentPhase,
    /// Account to enroll (GitHub #547): the only target input; its UID is resolved from the
    /// account database when the template is saved, never typed.
    pub target_username: String,
    /// UID whose template the next Save replaces: set by the answer to the question that Save
    /// asked, cleared when the name changes or the template is saved.
    pub replacement_armed: Option<u32>,
    /// Resolution of `target_username` shown read-only under the field, cached until the
    /// field changes: `(field value, resolution)`.
    pub resolved_target: Option<(String, Result<EnrollmentTarget, EnrollmentTargetError>)>,
    /// What the session said last, copied at the start of each frame of the window.
    pub reading: Option<Arc<EnrollmentReading>>,
}

impl Default for EnrollmentGuiState {
    fn default() -> Self {
        // GitHub #547: the invoking user, never an implicit root (empty field instead).
        Self {
            phase: EnrollmentPhase::Ready,
            target_username: process_default_enrollment_username(),
            replacement_armed: None,
            resolved_target: None,
            reading: None,
        }
    }
}

/// State of the profiles page.
#[derive(Debug, Clone, Default)]
pub struct ProfilesGuiState {
    /// The enrolled people.
    pub profiles: Vec<EnrolledUserSummary>,
    /// Accounts that have a profile on this PC which could not be read.
    pub unread: Vec<u32>,
    /// The person whose details are shown.
    pub shown_uid: Option<u32>,
    /// The person the face is compared with on Live.
    pub selected_uid: Option<u32>,
}

impl ProfilesGuiState {
    /// Every account that has a profile on this PC, whether it could be read or not.
    pub fn enrolled(&self) -> Vec<u32> {
        let read = self.profiles.iter().map(|p| p.uid);
        read.chain(self.unread.iter().copied()).collect()
    }

    /// Name of the account `uid`, or its number.
    pub fn name(&self, uid: u32) -> String {
        self.profiles
            .iter()
            .find(|p| p.uid == uid)
            .map_or_else(|| uid.to_string(), |p| p.username.clone())
    }

    /// Notes a profile that was just written, in place of an older one of the same account.
    pub fn note_saved(&mut self, person: EnrolledUserSummary) {
        self.profiles.retain(|p| p.uid != person.uid);
        self.profiles.push(person);
        self.profiles.sort_by_key(|p| p.uid);
    }
}
