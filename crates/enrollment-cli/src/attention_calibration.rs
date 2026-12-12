//! Calibration helper of the presence attention gate (GitHub #686, level 1 "head").
//!
//! `soos-enroll presence calibrate-attention` records the owner's head pose while they look
//! at the middle of the screen from the usual seat, then prints a suggested
//! `[presence] attention*` window for `/etc/soos/daemon.toml`:
//!
//! - a frame is a sample only with exactly one face at or above the detection confidence
//!   floor that carries its 5 keypoints; the pose comes from the same 5-point estimator the
//!   presence scan uses ([`soos_vision::estimate_head_pose`]);
//! - the window is computed by the pure [`soos_policy::suggest_attention_window`] (median
//!   centre, margin from the spread, clamped to the daemon bounds, typed refusals).
//!
//! Nothing here logs, prints or stores a per-frame pose: the caller gets the suggested window
//! (which the owner reads on purpose, it is their own calibration) and the frame counts only.
//! The helper never writes `daemon.toml`; the owner pastes the lines.

use soos_inference_ort::FaceDetection;
use soos_policy::{AttentionCalibration, AttentionPose};

/// Default `--frames` of `presence calibrate-attention`: a few seconds of capture with the
/// detector in the loop. The bounds are the distance helper's
/// ([`crate::distance_calibration::MIN_CALIBRATION_FRAMES`] and
/// [`crate::distance_calibration::MAX_CALIBRATION_FRAMES`]).
pub const DEFAULT_ATTENTION_CALIBRATION_FRAMES: u32 = 30;

/// Result of an attention calibration: the suggested window and the frame counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttentionWindowCalibration {
    /// Suggestion of [`soos_policy::suggest_attention_window`].
    pub suggestion: AttentionCalibration,
    /// Frames captured and evaluated.
    pub evaluated_frames: usize,
}

impl AttentionWindowCalibration {
    /// Frames that gave a pose sample.
    #[must_use]
    pub const fn usable_frames(&self) -> usize {
        self.suggestion.samples
    }
}

/// Head pose of one frame, or `None` when the frame is not a calibration sample: not exactly
/// one detection, a detection below `min_confidence` (or with a non-finite score), or no
/// keypoints. A non-finite pose is returned as is; the suggestion refuses it.
#[must_use]
pub fn frame_head_pose(detections: &[FaceDetection], min_confidence: f32) -> Option<AttentionPose> {
    let [only] = detections else {
        return None;
    };
    if !(only.score.is_finite() && min_confidence.is_finite() && only.score >= min_confidence) {
        return None;
    }
    let landmarks = only.landmarks.as_ref()?;
    let pose = soos_vision::estimate_head_pose(landmarks);
    Some(AttentionPose {
        yaw_deg: pose.yaw,
        pitch_deg: pose.pitch,
    })
}

/// The suggestion as the `daemon.toml` lines to paste under `[presence]` (enables the gate).
#[must_use]
pub fn format_attention_window_toml(calibration: &AttentionWindowCalibration) -> Vec<String> {
    let w = calibration.suggestion.window;
    vec![
        "[presence]".to_string(),
        "attention = \"head\"".to_string(),
        format!("attention_max_yaw_deg = {}", w.max_abs_yaw_deg()),
        format!("attention_min_pitch_deg = {}", w.min_pitch_deg()),
        format!("attention_max_pitch_deg = {}", w.max_pitch_deg()),
    ]
}

/// Machine-readable report: the suggested window and the frame counts, nothing else.
#[must_use]
pub fn format_attention_calibration_json(calibration: &AttentionWindowCalibration) -> String {
    let w = calibration.suggestion.window;
    serde_json::json!({
        "attention_max_yaw_deg": w.max_abs_yaw_deg(),
        "attention_min_pitch_deg": w.min_pitch_deg(),
        "attention_max_pitch_deg": w.max_pitch_deg(),
        "usable_frames": calibration.usable_frames(),
        "evaluated_frames": calibration.evaluated_frames,
    })
    .to_string()
}
