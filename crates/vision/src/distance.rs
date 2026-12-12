//! Face distance band (GitHub #685, with the upper bound of GitHub #632).
//!
//! A face box gives a cheap, model-free proxy for how far the person sits from the screen.
//! The band has two bounds, both checked after detection and before PAD and the embedding:
//! - **lower bound** (GitHub #685, presence only): the smaller side of the face box divided
//!   by the frame width must reach `min_face_ratio`, so an owner walking behind the desk or
//!   sitting back across the room is not taken as someone at the screen. `0.0`
//!   ([`MIN_FACE_RATIO_OFF`]) disables it;
//! - **upper bound** (GitHub #632, every path): the effective PAD context scale must reach
//!   `min_pad_context_scale`, so a face too close to the lens cannot strip the 2.7x context
//!   the PAD model needs. `0.0` disables it.
//!
//! Every comparison is fail-closed: a non-computable geometry or a non-finite (or, for the
//! lower bound, negative) threshold rejects the face. The lower-bound refusal
//! ([`VisionError::FaceTooFar`]) carries no value, so no log line built from it can tell how
//! far the person sat.

use soos_inference_ort::BoundingBox;

use crate::crop::effective_pad_scale;
use crate::quality::passes_min;
use crate::VisionError;

/// Value of `min_face_ratio` that disables the lower bound of the band.
pub const MIN_FACE_RATIO_OFF: f32 = 0.0;

/// Smaller side of `bbox` divided by `frame_width` (GitHub #685).
///
/// Returns `None` (fail-closed) for a zero frame width, a non-finite corner or a box whose
/// width or height is not positive.
#[must_use]
pub fn face_frame_ratio(bbox: &BoundingBox, frame_width: u32) -> Option<f32> {
    if frame_width == 0 {
        return None;
    }
    if [bbox.x1, bbox.y1, bbox.x2, bbox.y2]
        .iter()
        .any(|c| !c.is_finite())
    {
        return None;
    }
    let (w, h) = (bbox.width(), bbox.height());
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return None;
    }
    #[allow(
        clippy::cast_precision_loss,
        reason = "Frame widths are far below 2^24, exactly representable in f32"
    )]
    let ratio = w.min(h) / frame_width as f32;
    ratio.is_finite().then_some(ratio)
}

/// Both distance bounds of a face, checked in one place (GitHub #685, #632).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceDistanceBand {
    /// Minimum smaller-box-side to frame-width ratio ([`MIN_FACE_RATIO_OFF`] disables it).
    pub min_face_ratio: f32,
    /// Minimum effective PAD context scale (`0.0` disables it, GitHub #632).
    pub min_pad_context_scale: f32,
}

impl FaceDistanceBand {
    /// Checks the lower bound, then the upper bound.
    ///
    /// # Errors
    ///
    /// [`VisionError::FaceTooFar`] when the face is below `min_face_ratio` (or the ratio or
    /// the threshold is invalid); [`VisionError::FaceTooClose`] when the effective PAD
    /// context scale is below `min_pad_context_scale` (or is not computable).
    pub fn check(
        &self,
        bbox: &BoundingBox,
        pad_bbox_scale: f32,
        img_w: u32,
        img_h: u32,
    ) -> Result<(), VisionError> {
        self.check_lower(bbox, img_w)?;
        self.check_upper(bbox, pad_bbox_scale, img_w, img_h)
    }

    fn check_lower(&self, bbox: &BoundingBox, img_w: u32) -> Result<(), VisionError> {
        let min = self.min_face_ratio;
        if min == MIN_FACE_RATIO_OFF {
            return Ok(());
        }
        // A negative threshold would let every face through: treat it as invalid.
        let ratio = face_frame_ratio(bbox, img_w).unwrap_or(f32::NAN);
        if min > 0.0 && passes_min(ratio, min) {
            Ok(())
        } else {
            Err(VisionError::FaceTooFar)
        }
    }

    fn check_upper(
        &self,
        bbox: &BoundingBox,
        pad_bbox_scale: f32,
        img_w: u32,
        img_h: u32,
    ) -> Result<(), VisionError> {
        let min = self.min_pad_context_scale;
        if min == 0.0 {
            return Ok(());
        }
        let scale = effective_pad_scale(bbox, pad_bbox_scale, img_w, img_h).unwrap_or(f32::NAN);
        if passes_min(scale, min) {
            Ok(())
        } else {
            Err(VisionError::FaceTooClose {
                scale,
                min_scale: min,
            })
        }
    }
}
