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

use soos_enrollment_cli::guided_enrollment::GuidedEnrollmentSession;
use soos_enrollment_cli::service::EnrolledUserSummary;
use soos_inference_ort::{FaceDetection, PadResult};
use soos_vision::pose::HeadPose;
use zeroize::Zeroizing;

use crate::enrollment_target::{
    process_default_enrollment_username, EnrollmentTarget, EnrollmentTargetError,
};
use crate::worker::GuiEnrollmentFeedback;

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
    /// Estimated 3D head rotation pose.
    pub pose: Option<HeadPose>,
    /// 112x112 aligned face crop for preview.
    pub aligned_crop: Option<Zeroizing<Vec<u8>>>,
    /// Instantaneous pipeline latency in milliseconds.
    pub pipeline_latency_ms: f64,
    /// Detector inference latency in milliseconds.
    pub det_latency_ms: f64,
    /// PAD inference latency in milliseconds.
    pub pad_latency_ms: f64,
    /// Current video frame rate.
    pub fps: f32,
    /// Monotonic frame sequence counter.
    pub sequence: u64,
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
            .field("pipeline_latency_ms", &self.pipeline_latency_ms)
            .field("fps", &self.fps)
            .field("sequence", &self.sequence)
            .finish_non_exhaustive()
    }
}

/// GUI state for guided multi-step face enrollment.
#[derive(Debug, Clone)]
pub struct EnrollmentGuiState {
    /// Active guided enrollment session tracking steps and samples.
    pub session: Option<GuidedEnrollmentSession>,
    /// Whether enrollment is currently actively sampling.
    pub is_active: bool,
    /// Account to enroll (GitHub #547): the only target input; its UID is resolved from the
    /// account database when the template is saved, never typed.
    pub target_username: String,
    /// UID whose listed template the next Save click replaces: set when Save first found a
    /// template for the resolved account (the button then reads "Replace"), cleared when the
    /// username changes or the template is saved.
    pub replacement_armed: Option<u32>,
    /// Resolution of `target_username` shown read-only under the field, cached until the
    /// field changes: `(field value, resolution)`.
    pub resolved_target: Option<(String, Result<EnrollmentTarget, EnrollmentTargetError>)>,
    /// Last feedback received from state machine.
    pub last_feedback: Option<GuiEnrollmentFeedback>,
    /// Generated composite embedding ready for encryption and storage.
    pub composite_embedding: Option<Vec<f32>>,
    /// Status or error banner message.
    pub status_message: Option<(String, bool)>, // (message, is_error)
}

impl Default for EnrollmentGuiState {
    fn default() -> Self {
        // GitHub #547: the invoking user, never an implicit root (empty field instead).
        Self {
            session: None,
            is_active: false,
            target_username: process_default_enrollment_username(),
            replacement_armed: None,
            resolved_target: None,
            last_feedback: None,
            composite_embedding: None,
            status_message: None,
        }
    }
}

/// GUI state for biometric profiles and templates management.
#[derive(Debug, Clone, Default)]
pub struct ProfilesGuiState {
    /// Enrolled user template summaries.
    pub profiles: Vec<EnrolledUserSummary>,
    /// Currently selected UID for inspection or deletion.
    pub selected_uid: Option<u32>,
    /// Real-time live match comparison score against selected profile.
    pub live_match_score: Option<f32>,
    /// Status or confirmation message.
    pub status_message: Option<(String, bool)>,
    /// Confirmation dialog state for deletion.
    pub confirm_delete_uid: Option<u32>,
}

impl ProfilesGuiState {
    /// Replaces the listed templates and reconciles the pending delete question.
    ///
    /// The question is dropped when its UID is no longer listed (including an emptied or
    /// failed list), so it cannot reopen later for a template that was enrolled again.
    pub fn replace_profiles(&mut self, profiles: Vec<EnrolledUserSummary>) {
        self.profiles = profiles;
        if let Some(uid) = self.confirm_delete_uid {
            if !self.profiles.iter().any(|summary| summary.uid == uid) {
                self.confirm_delete_uid = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(uid: u32) -> EnrolledUserSummary {
        EnrolledUserSummary {
            uid,
            username: format!("user{uid}"),
            model_id: "model".to_string(),
            model_version: "1".to_string(),
            enrollment_timestamp: 0,
            embedding_dim: 512,
        }
    }

    #[test]
    fn confirm_delete_is_dropped_when_uid_leaves_the_list() {
        let mut state = ProfilesGuiState::default();
        state.replace_profiles(vec![summary(1000), summary(1001)]);
        state.confirm_delete_uid = Some(1001);

        // The UID is still listed: the question stays open.
        state.replace_profiles(vec![summary(1000), summary(1001)]);
        assert_eq!(state.confirm_delete_uid, Some(1001));

        // A failed or emptied list drops the question.
        state.replace_profiles(Vec::new());
        assert_eq!(state.confirm_delete_uid, None);

        // A later load that lists the UID again must not reopen it.
        state.replace_profiles(vec![summary(1001)]);
        assert_eq!(state.confirm_delete_uid, None);
    }
}
