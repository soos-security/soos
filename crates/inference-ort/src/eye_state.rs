//! Eye-state backend seam of the presence intent gesture (GitHub #680, ADR 2026-12-12
//! "Deliberate Eye Gesture as the Presence Intent Signal", amendment "Double Blink Wired Behind
//! an Eye-State Trait").
//!
//! An eye-state backend reads how open each eye is on the 112x112 RGB24 face crop that the vision
//! pipeline aligns on the five SCRFD keypoints (`PipelineOutput::aligned_crop_rgb`). The eyes sit
//! at fixed canonical points of that crop, so a backend needs no new geometry and its input is
//! bounded ([`check_eye_state_input`]). Scores go from `0.0` (closed) to `1.0` (open); the caller
//! (`soos-daemon`) refuses a burst on any value that is not finite or outside that range.
//!
//! Backends: [`crate::eye_state_model::OrtEyeStateEstimator`] (MediaPipe Face Landmarker v2,
//! ADR 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal"; not wired into the daemon
//! yet) and the hardware-free [`crate::mock::MockEyeStateEstimator`]. A backend never logs a crop
//! or a score.

use crate::error::InferenceError;

/// Edge in pixels of the aligned face crop a backend reads (the vision pipeline's 112x112).
pub const EYE_STATE_INPUT_EDGE: u32 = 112;

/// Exact byte length of the accepted input (112 x 112 x 3).
const EYE_STATE_INPUT_BYTES: usize = 112 * 112 * 3;

/// Openness of both eyes on one crop, `0.0` (closed) to `1.0` (open).
///
/// `Debug` never prints the values (no eye-state score may reach a log, GitHub #680).
#[derive(Clone, Copy, PartialEq)]
pub struct EyeOpenness {
    /// Openness of the subject's left eye.
    pub left: f32,
    /// Openness of the subject's right eye.
    pub right: f32,
}

impl std::fmt::Debug for EyeOpenness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EyeOpenness(<redacted>)")
    }
}

/// Checks that an input is exactly the aligned 112x112 RGB24 face crop.
///
/// # Errors
/// [`InferenceError::InvalidDimensions`] for another size, [`InferenceError::InvalidBufferSize`]
/// for a buffer of another length.
pub fn check_eye_state_input(len: usize, width: u32, height: u32) -> Result<(), InferenceError> {
    if width != EYE_STATE_INPUT_EDGE || height != EYE_STATE_INPUT_EDGE {
        return Err(InferenceError::InvalidDimensions {
            expected: (EYE_STATE_INPUT_EDGE, EYE_STATE_INPUT_EDGE),
            actual: (width, height),
        });
    }
    if len != EYE_STATE_INPUT_BYTES {
        return Err(InferenceError::InvalidBufferSize {
            expected: EYE_STATE_INPUT_BYTES,
            actual: len,
        });
    }
    Ok(())
}

/// Trait implemented by eye-state backends.
pub trait EyeStateEstimator: Send + Sync {
    /// Reads the openness of both eyes on the aligned face crop (`width` x `height` RGB24, which
    /// must be [`EYE_STATE_INPUT_EDGE`] square).
    ///
    /// # Errors
    /// An input error ([`check_eye_state_input`]) or [`InferenceError::EyeStateFailed`].
    fn eye_openness(
        &self,
        aligned_face_rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<EyeOpenness, InferenceError>;
}
