//! Pre-PAD face quality gate (GitHub #218 / PAD-13).
//!
//! MiniFASNet scores are unreliable on tiny or blurred faces (a phone held at arm's
//! length, a print seen from far): the 2.7x context crop is upsampled into the 80x80
//! PAD input and the texture cues the model relies on are gone. The pipeline therefore
//! rejects, before the PAD model is consulted:
//! - a face whose smaller bounding-box side is below `min_face_width_px`
//!   ([`DEFAULT_MIN_FACE_WIDTH_PX`]);
//! - a PAD crop whose sharpness (variance of the 4-neighbour Laplacian of the luma,
//!   [`laplacian_variance`]) is below `min_pad_crop_sharpness`
//!   ([`DEFAULT_MIN_PAD_CROP_SHARPNESS`], disabled until calibrated on real hardware).
//!
//! Every comparison is written fail-closed: a non-finite size, sharpness or threshold
//! rejects the face.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    clippy::indexing_slicing,
    reason = "Bounded per-pixel arithmetic over a buffer whose length is validated first"
)]

/// Default minimum face size in pixels (smaller side of the detector bounding box).
///
/// Above the no-upsampling floor of the PAD crop (`80 / 2.7 ~= 29.6` px) with margin,
/// and below the smallest face produced at normal laptop distance on a 640x480 sensor.
pub const DEFAULT_MIN_FACE_WIDTH_PX: f32 = 48.0;

/// Default minimum PAD crop sharpness (variance of the Laplacian).
///
/// `0.0` disables the blur gate: no real-camera calibration exists yet, and an
/// uncalibrated positive floor would deny genuine users (see `AI/DECISIONS.md`,
/// "Pre-PAD Face Quality Gate").
pub const DEFAULT_MIN_PAD_CROP_SHARPNESS: f32 = 0.0;

/// Default floor on the effective PAD context scale (review VPAD-02, GitHub #632).
///
/// The PAD model is trained on a 2.7x context window: the bezel of a phone, the edge of a
/// print, the hand holding it. `pad_crop_window` silently caps the scale at
/// `(img - 1) / box`, so an attacker who brings a screen or print close to the lens chooses
/// a crop that is almost the face alone and strips every one of those cues.
///
/// `1.5` rejects a face box taller or wider than `(img - 1) / 1.5` -- about 319 px on the
/// 480 px height of the shipped 640x480 capture, two thirds of the frame. No genuine user
/// seated at a laptop produces such a box, while a `2.0` floor would reject a box above
/// about 239 px (half the frame height), which a user leaning toward the screen does
/// produce: this gate denies face authentication, so a floor that is too high is a
/// lockout. `0.0` disables the gate.
pub const DEFAULT_MIN_PAD_CONTEXT_SCALE: f32 = 1.5;

/// Reason a face was rejected by the quality gate (reported by `analyze_frame`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceQualityRejection {
    /// Face bounding box is smaller than `min_face_width_px` (or not finite).
    TooSmall,
    /// PAD crop sharpness is below `min_pad_crop_sharpness` (or not finite).
    Blurred,
    /// Effective PAD context scale is below `min_pad_context_scale` (or not computable):
    /// the face fills too much of the frame for the PAD context window to exist
    /// (review VPAD-02, GitHub #632).
    TooClose,
    /// The keypoints do not belong to the detection box (GitHub #508): PAD and the embedding
    /// would score different faces.
    InconsistentGeometry,
    /// The picture has no colour ([`crate::VisionError::NoColour`]).
    NoColour,
}

/// Returns `true` when `size` passes `min` (fail-closed on any non-finite value).
pub(crate) fn passes_min(value: f32, min: f32) -> bool {
    value.is_finite() && min.is_finite() && value >= min
}

/// Smaller side of a bounding box given by its corners (may be non-finite or negative).
pub(crate) fn face_size_px(x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    let w = x2 - x1;
    let h = y2 - y1;
    if w.is_nan() || h.is_nan() {
        return f32::NAN;
    }
    w.min(h)
}

/// Variance of the 4-neighbour Laplacian of the luma of an RGB24 image.
///
/// Returns `None` when the buffer length does not match `width * height * 3` or when
/// the image is smaller than 3x3 (no interior pixel). A flat image scores `0.0`.
pub fn laplacian_variance(rgb: &[u8], width: u32, height: u32) -> Option<f32> {
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    if w < 3 || h < 3 {
        return None;
    }
    let expected = w.checked_mul(h)?.checked_mul(3)?;
    if rgb.len() != expected {
        return None;
    }

    // Integer BT.601 luma keeps the Laplacian exact (a flat image scores exactly 0). The luma
    // plane is derived from face pixels and is wiped on drop (GitHub #285).
    let luma: zeroize::Zeroizing<Vec<i32>> = zeroize::Zeroizing::new(
        rgb.as_chunks::<3>()
            .0
            .iter()
            .map(|p| (77 * i32::from(p[0]) + 150 * i32::from(p[1]) + 29 * i32::from(p[2])) >> 8)
            .collect(),
    );

    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut count = 0u64;
    for y in 1..h - 1 {
        let row = y * w;
        for x in 1..w - 1 {
            let i = row + x;
            let lap = luma[i - 1] + luma[i + 1] + luma[i - w] + luma[i + w] - 4 * luma[i];
            let lap = f64::from(lap);
            sum += lap;
            sum_sq += lap * lap;
            count += 1;
        }
    }
    let n = count as f64;
    let mean = sum / n;
    let variance = (sum_sq / n - mean * mean).max(0.0);
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Variance of 8-bit Laplacian responses is far below f32::MAX"
    )]
    let variance = variance as f32;
    Some(variance)
}

/// Margin, as a fraction of the box side, by which a keypoint may lie outside the detection
/// box (GitHub #508). Real detector keypoints sit well inside the box; keypoints regressed
/// onto another face elsewhere in the frame lie far beyond this margin.
pub const LANDMARK_BOX_MARGIN: f32 = 0.20;
/// Smallest plausible inter-ocular distance as a fraction of the box width (GitHub #508).
pub const MIN_IOD_BOX_RATIO: f32 = 0.2;
/// Largest plausible inter-ocular distance as a fraction of the box width (GitHub #508).
pub const MAX_IOD_BOX_RATIO: f32 = 0.7;

/// Ties the five keypoints to the detection box (GitHub #508, review finding DDECB-01).
///
/// PAD scores a crop of the box while the embedding is warped from the keypoints; both
/// decisions must cover the same face. Every keypoint must be finite and inside the box
/// expanded by [`LANDMARK_BOX_MARGIN`], and the inter-ocular distance must lie within
/// [`MIN_IOD_BOX_RATIO`]..=[`MAX_IOD_BOX_RATIO`] of the box width.
///
/// # Errors
///
/// [`VisionError::InconsistentFaceGeometry`] naming the failed rule.
pub fn check_landmarks_bind_box(
    face_box: &soos_inference_ort::BoundingBox,
    landmarks: &soos_inference_ort::FaceLandmarks,
) -> Result<(), crate::VisionError> {
    let refuse =
        |reason: &'static str| Err(crate::VisionError::InconsistentFaceGeometry { reason });
    let (bw, bh) = (face_box.width(), face_box.height());
    if !(bw.is_finite() && bh.is_finite() && bw > 0.0 && bh > 0.0) {
        return refuse("degenerate box");
    }
    let (mx, my) = (bw * LANDMARK_BOX_MARGIN, bh * LANDMARK_BOX_MARGIN);
    let points = [
        landmarks.left_eye,
        landmarks.right_eye,
        landmarks.nose,
        landmarks.mouth_left,
        landmarks.mouth_right,
    ];
    for p in points {
        if !(p.x.is_finite() && p.y.is_finite()) {
            // Same error as the alignment step that used to catch it first.
            return Err(crate::VisionError::AlignmentFailed(
                "Non-finite source landmark coordinates".to_owned(),
            ));
        }
        let inside = p.x >= face_box.x1 - mx
            && p.x <= face_box.x2 + mx
            && p.y >= face_box.y1 - my
            && p.y <= face_box.y2 + my;
        if !inside {
            return refuse("keypoint outside the face box");
        }
    }
    let dx = landmarks.right_eye.x - landmarks.left_eye.x;
    let dy = landmarks.right_eye.y - landmarks.left_eye.y;
    let iod_ratio = (dx * dx + dy * dy).sqrt() / bw;
    if !(MIN_IOD_BOX_RATIO..=MAX_IOD_BOX_RATIO).contains(&iod_ratio) {
        return refuse("implausible inter-ocular distance");
    }
    Ok(())
}
