//! Calibration helper of the presence face distance gate (GitHub #766, follow-up of #685).
//!
//! `soos-enroll presence calibrate-distance` measures the owner's face ratio at the usual
//! seat (the smaller face-box side divided by the frame width, the quantity
//! `[presence] min_face_ratio` compares, [`soos_vision::face_frame_ratio`]) over several
//! frames and suggests a threshold below it:
//!
//! - a frame is a sample only with exactly one face at or above the detection confidence
//!   floor (two faces are ambiguous, no face is no sample);
//! - the seat is the lower median of the samples, so a frame leaning in or turned away does
//!   not move it;
//! - the suggestion is the seat times [`CALIBRATION_MARGIN`], rounded down to two decimals and
//!   capped at [`CALIBRATION_MIN_FACE_RATIO_CEILING`]; a seat whose suggestion would fall below
//!   [`CALIBRATION_MIN_FACE_RATIO_FLOOR`] is refused (move closer), never answered with "turn
//!   the gate off".
//!
//! Nothing here logs, prints or stores a sample or the seat: the caller gets only the
//! suggestion, the frame counts and whether the shipped default would refuse that seat. The
//! helper never writes `daemon.toml`; the administrator copies the value.

use soos_inference_ort::FaceDetection;

use crate::error::EnrollmentCliError;

/// Fraction of the measured seat ratio suggested as `min_face_ratio`: 25 % leeway, so the
/// owner leaning back in the same chair still passes the gate.
pub const CALIBRATION_MARGIN: f32 = 0.75;

/// Smallest enabled `[presence] min_face_ratio` the daemon accepts
/// (`MIN_PRESENCE_MIN_FACE_RATIO` of soos-daemon, pinned by an invariant contract).
pub const CALIBRATION_MIN_FACE_RATIO_FLOOR: f32 = 0.05;

/// Largest `[presence] min_face_ratio` the daemon accepts (`MAX_PRESENCE_MIN_FACE_RATIO`).
pub const CALIBRATION_MIN_FACE_RATIO_CEILING: f32 = 0.6;

/// Shipped default `[presence] min_face_ratio` (`DEFAULT_PRESENCE_MIN_FACE_RATIO`).
pub const DAEMON_DEFAULT_MIN_FACE_RATIO: f32 = 0.10;

/// Fewest usable frames a suggestion is built from.
pub const MIN_CALIBRATION_USABLE_FRAMES: usize = 5;

/// Fewest frames `--frames` accepts.
pub const MIN_CALIBRATION_FRAMES: u32 = 5;

/// Default `--frames`.
pub const DEFAULT_CALIBRATION_FRAMES: u32 = 15;

/// Most frames `--frames` accepts (bounds the capture loop).
pub const MAX_CALIBRATION_FRAMES: u32 = 60;

/// Result of a distance calibration. Carries no measured size: only the suggestion, which is
/// rounded down and below the seat, the frame counts and one comparison with the default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistanceCalibration {
    /// Suggested `[presence] min_face_ratio`, within the daemon's enabled range, two decimals.
    pub suggested_min_face_ratio: f32,
    /// Frames that held exactly one confident face.
    pub usable_frames: usize,
    /// Frames captured and evaluated.
    pub evaluated_frames: usize,
    /// `true` when the shipped default (`0.10`) would refuse the owner at this seat.
    pub default_rejects_seat: bool,
}

/// Face ratio of one frame, or `None` when the frame is not a calibration sample: not exactly
/// one detection, a detection below `min_confidence` (or with a non-finite score), or a
/// geometry [`soos_vision::face_frame_ratio`] refuses.
#[must_use]
pub fn frame_face_ratio(
    detections: &[FaceDetection],
    frame_width: u32,
    min_confidence: f32,
) -> Option<f32> {
    let [only] = detections else {
        return None;
    };
    if !(only.score.is_finite() && min_confidence.is_finite() && only.score >= min_confidence) {
        return None;
    }
    soos_vision::face_frame_ratio(&only.box_, frame_width)
}

/// Builds the suggestion from the per-frame ratios of `evaluated` frames.
///
/// # Errors
///
/// - [`EnrollmentCliError::CalibrationInsufficientFrames`] with fewer than
///   [`MIN_CALIBRATION_USABLE_FRAMES`] finite, positive ratios;
/// - [`EnrollmentCliError::CalibrationFaceTooFar`] when the suggestion would fall below
///   [`CALIBRATION_MIN_FACE_RATIO_FLOOR`].
pub fn suggest_min_face_ratio(
    ratios: &[f32],
    evaluated: usize,
) -> Result<DistanceCalibration, EnrollmentCliError> {
    let mut samples: Vec<f32> = ratios
        .iter()
        .copied()
        .filter(|r| r.is_finite() && *r > 0.0)
        .collect();
    let usable = samples.len();
    if usable < MIN_CALIBRATION_USABLE_FRAMES {
        return Err(EnrollmentCliError::CalibrationInsufficientFrames { evaluated, usable });
    }
    samples.sort_by(f32::total_cmp);
    // Lower median: never above a middle sample for an even count.
    let seat = samples
        .get(usable.saturating_sub(1) / 2)
        .copied()
        .ok_or(EnrollmentCliError::CalibrationInsufficientFrames { evaluated, usable })?;

    let suggested = ((seat * CALIBRATION_MARGIN * 100.0).floor() / 100.0)
        .min(CALIBRATION_MIN_FACE_RATIO_CEILING);
    if !(suggested.is_finite() && suggested >= CALIBRATION_MIN_FACE_RATIO_FLOOR) {
        return Err(EnrollmentCliError::CalibrationFaceTooFar);
    }
    Ok(DistanceCalibration {
        suggested_min_face_ratio: suggested,
        usable_frames: usable,
        evaluated_frames: evaluated,
        default_rejects_seat: seat < DAEMON_DEFAULT_MIN_FACE_RATIO,
    })
}

/// The suggestion formatted as `daemon.toml` writes it (two decimals).
#[must_use]
pub fn format_suggested_ratio(calibration: &DistanceCalibration) -> String {
    format!("{:.2}", calibration.suggested_min_face_ratio)
}

/// Machine-readable report: the four fields of [`DistanceCalibration`], nothing else.
#[must_use]
pub fn format_distance_calibration_json(calibration: &DistanceCalibration) -> String {
    // The two-decimal string is parsed back so the JSON number carries no f32 noise.
    let suggested: f64 = format_suggested_ratio(calibration)
        .parse()
        .unwrap_or(f64::from(calibration.suggested_min_face_ratio));
    serde_json::json!({
        "suggested_min_face_ratio": suggested,
        "usable_frames": calibration.usable_frames,
        "evaluated_frames": calibration.evaluated_frames,
        "default_rejects_seat": calibration.default_rejects_seat,
    })
    .to_string()
}
