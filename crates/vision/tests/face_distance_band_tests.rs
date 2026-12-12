//! Contract tests of the presence face distance band (GitHub #685, matrix PFD1-PFD6).
//!
//! Presence unlock must fire only when the matched face is close enough to mean "sitting at
//! the screen": the smaller side of the face box divided by the frame width must reach a
//! configurable minimum ratio. The lower bound lives with the upper bound of GitHub #632
//! (effective PAD context scale) in one `FaceDistanceBand` check, and the pipeline applies it
//! after detection and before PAD and the embedding, so a far face costs no embedding.
//!
//! Expected to fail to compile until `soos_vision::distance` (`FaceDistanceBand`,
//! `face_frame_ratio`, `MIN_FACE_RATIO_OFF`), `VisionError::FaceTooFar` and
//! `VisionPipeline::process_frame_with_min_face_ratio` exist (TDD Red evidence).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    reason = "Contractual test suite uses direct assertions and proptest fixtures"
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use proptest::prelude::*;
use soos_frame::{Frame, PixelFormat};
use soos_inference_ort::{
    BiometricEmbedding, BoundingBox, EmbeddingExtractor, FaceDetection, InferenceError,
    MockEmbeddingExtractor, MockFaceDetector, MockPadDetector,
};
use soos_vision::distance::{face_frame_ratio, FaceDistanceBand, MIN_FACE_RATIO_OFF};
use soos_vision::{VisionError, VisionPipeline, VisionPipelineConfig};

const W: u32 = 640;
const H: u32 = 480;
const PAD_SCALE: f32 = 2.7;

fn flat_frame() -> Frame {
    Frame::new(
        vec![128u8; (W * H * 3) as usize],
        W,
        H,
        1_000_000,
        PixelFormat::Rgb24,
        1,
    )
}

/// Square box of side `side` centred in the 640x480 frame.
fn centred_box(side: f32) -> BoundingBox {
    let cx = W as f32 / 2.0;
    let cy = H as f32 / 2.0;
    BoundingBox::new(
        cx - side / 2.0,
        cy - side / 2.0,
        cx + side / 2.0,
        cy + side / 2.0,
    )
}

fn centred_detection(side: f32) -> FaceDetection {
    let box_ = centred_box(side);
    let landmarks = MockFaceDetector::canonical_landmarks_for_box(&box_);
    FaceDetection::with_landmarks(box_, 0.95, landmarks)
}

struct CountingExtractor {
    inner: MockEmbeddingExtractor,
    calls: Arc<AtomicUsize>,
}

impl EmbeddingExtractor for CountingExtractor {
    fn extract_embedding(
        &self,
        aligned_crop_rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<BiometricEmbedding, InferenceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner
            .extract_embedding(aligned_crop_rgb, width, height)
    }

    fn output_dimension(&self) -> Option<usize> {
        self.inner.output_dimension()
    }
}

fn pipeline_with(
    detection: FaceDetection,
) -> (VisionPipeline, Arc<MockPadDetector>, Arc<AtomicUsize>) {
    let detector = Arc::new(MockFaceDetector::new_with_detections(vec![detection]));
    let pad = Arc::new(MockPadDetector::new_live());
    let calls = Arc::new(AtomicUsize::new(0));
    let extractor = Arc::new(CountingExtractor {
        inner: MockEmbeddingExtractor::new(512),
        calls: Arc::clone(&calls),
    });
    (
        VisionPipeline::new(
            detector,
            pad.clone(),
            extractor,
            VisionPipelineConfig::default(),
        ),
        pad,
        calls,
    )
}

fn band(min_face_ratio: f32) -> FaceDistanceBand {
    FaceDistanceBand {
        min_face_ratio,
        min_pad_context_scale: VisionPipelineConfig::default().min_pad_context_scale,
    }
}

// ---------------------------------------------------------------------------
// PFD1: face_frame_ratio
// ---------------------------------------------------------------------------

#[test]
fn test_pfd1_ratio_is_the_smaller_box_side_over_the_frame_width() {
    // 128 x 96 box: the smaller side (96) over the frame width (640) = 0.15.
    let bbox = BoundingBox::new(100.0, 100.0, 228.0, 196.0);
    let ratio = face_frame_ratio(&bbox, 640).expect("computable");
    assert!((ratio - 0.15).abs() < 1e-6, "got {ratio}");
}

#[test]
fn test_pfd1_ratio_refuses_invalid_geometry() {
    let good = BoundingBox::new(0.0, 0.0, 100.0, 100.0);
    assert_eq!(face_frame_ratio(&good, 0), None, "zero frame width");
    for bad in [
        BoundingBox::new(f32::NAN, 0.0, 100.0, 100.0),
        BoundingBox::new(0.0, 0.0, f32::INFINITY, 100.0),
        BoundingBox::new(0.0, f32::NEG_INFINITY, 100.0, 100.0),
        BoundingBox::new(50.0, 0.0, 50.0, 100.0),
        // `BoundingBox::new` orders the corners; an inverted box is built field by field.
        BoundingBox {
            x1: 60.0,
            y1: 0.0,
            x2: 50.0,
            y2: 100.0,
        },
    ] {
        assert_eq!(face_frame_ratio(&bad, 640), None, "{bad:?}");
    }
}

// ---------------------------------------------------------------------------
// PFD2: the lower bound of the band
// ---------------------------------------------------------------------------

#[test]
fn test_pfd2_face_below_the_ratio_is_refused_as_too_far() {
    // 63 px / 640 = 0.0984 < 0.10.
    let err = band(0.10)
        .check(&centred_box(63.0), PAD_SCALE, W, H)
        .unwrap_err();
    assert!(matches!(err, VisionError::FaceTooFar), "got {err:?}");
}

#[test]
fn test_pfd2_face_at_or_above_the_ratio_passes() {
    // 64 px / 640 = 0.10 exactly, then a seated-distance face.
    band(0.10)
        .check(&centred_box(64.0), PAD_SCALE, W, H)
        .expect("at the ratio passes");
    band(0.10)
        .check(&centred_box(160.0), PAD_SCALE, W, H)
        .expect("above the ratio passes");
}

#[test]
fn test_pfd2_invalid_geometry_is_refused_when_the_gate_is_on() {
    let err = band(0.10)
        .check(&centred_box(160.0), PAD_SCALE, 0, H)
        .unwrap_err();
    assert!(
        matches!(err, VisionError::FaceTooFar),
        "zero width: {err:?}"
    );
    let nan_box = BoundingBox::new(f32::NAN, 0.0, 100.0, 100.0);
    let err = band(0.10).check(&nan_box, PAD_SCALE, W, H).unwrap_err();
    assert!(matches!(err, VisionError::FaceTooFar), "NaN box: {err:?}");
}

#[test]
fn test_pfd2_invalid_threshold_is_fail_closed() {
    for min in [f32::NAN, f32::INFINITY, -0.1] {
        let err = band(min)
            .check(&centred_box(200.0), PAD_SCALE, W, H)
            .unwrap_err();
        assert!(
            matches!(err, VisionError::FaceTooFar),
            "threshold {min}: {err:?}"
        );
    }
}

#[test]
fn test_pfd2_off_value_disables_the_lower_bound_only() {
    assert_eq!(MIN_FACE_RATIO_OFF, 0.0);
    band(MIN_FACE_RATIO_OFF)
        .check(&centred_box(10.0), PAD_SCALE, W, H)
        .expect("off: a tiny face passes the distance band");
    // The upper bound of GitHub #632 still applies with the lower bound off.
    let err = band(MIN_FACE_RATIO_OFF)
        .check(&centred_box(380.0), PAD_SCALE, W, H)
        .unwrap_err();
    assert!(
        matches!(err, VisionError::FaceTooClose { .. }),
        "got {err:?}"
    );
}

#[test]
fn test_pfd2_the_refusal_carries_no_face_size_or_ratio() {
    // The error is a unit variant and its text names neither a size nor a ratio, so no log
    // line built from it can leak how far the person sat.
    let text = VisionError::FaceTooFar.to_string();
    assert!(!text.chars().any(|c| c.is_ascii_digit()), "{text}");
}

proptest! {
    #[test]
    fn prop_pfd2_band_check_never_panics(
        x1 in -1.0e6f32..1.0e6,
        y1 in -1.0e6f32..1.0e6,
        x2 in -1.0e6f32..1.0e6,
        y2 in -1.0e6f32..1.0e6,
        ratio in -1.0f32..2.0,
        img_w in 0u32..5000,
        img_h in 0u32..5000,
    ) {
        let bbox = BoundingBox::new(x1, y1, x2, y2);
        let _ = band(ratio).check(&bbox, PAD_SCALE, img_w, img_h);
        let _ = face_frame_ratio(&bbox, img_w);
    }

    #[test]
    fn prop_pfd2_passing_the_lower_bound_means_the_ratio_reached_it(
        side in 1.0f32..470.0,
        ratio in 0.05f32..0.6,
    ) {
        let bbox = centred_box(side);
        let result = FaceDistanceBand { min_face_ratio: ratio, min_pad_context_scale: 0.0 }
            .check(&bbox, PAD_SCALE, W, H);
        let actual = face_frame_ratio(&bbox, W).unwrap();
        prop_assert_eq!(result.is_ok(), actual >= ratio);
    }
}

// ---------------------------------------------------------------------------
// PFD3: the pipeline applies the band before PAD and the embedding
// ---------------------------------------------------------------------------

#[test]
fn test_pfd3_far_face_is_refused_before_pad_and_embedding() {
    let (pipeline, pad, extractor_calls) = pipeline_with(centred_detection(60.0));
    let err = pipeline
        .process_frame_with_min_face_ratio(&flat_frame(), 0.10)
        .unwrap_err();
    assert!(matches!(err, VisionError::FaceTooFar), "got {err:?}");
    assert_eq!(pad.call_count(), 0, "no PAD on a far face");
    assert_eq!(
        extractor_calls.load(Ordering::SeqCst),
        0,
        "no embedding on a far face"
    );
}

#[test]
fn test_pfd3_near_face_passes_with_the_gate_on() {
    let (pipeline, pad, extractor_calls) = pipeline_with(centred_detection(160.0));
    let output = pipeline
        .process_frame_with_min_face_ratio(&flat_frame(), 0.10)
        .expect("a seated-distance face passes");
    assert!(output.pad_result.is_live);
    assert_eq!(pad.call_count(), 1);
    assert_eq!(extractor_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn test_pfd3_process_frame_is_unchanged_by_the_presence_band() {
    // The PAM path (`process_frame`) never applies the lower bound: a 60 px face (above the
    // 48 px quality floor) still passes.
    let (pipeline, _pad, _calls) = pipeline_with(centred_detection(60.0));
    pipeline
        .process_frame(&flat_frame())
        .expect("process_frame applies no minimum face ratio");
    let (pipeline, _pad, _calls) = pipeline_with(centred_detection(60.0));
    pipeline
        .process_frame_with_min_face_ratio(&flat_frame(), MIN_FACE_RATIO_OFF)
        .expect("the off value leaves the pipeline unchanged");
}

#[test]
fn test_pfd3_the_size_quality_gate_still_reports_first() {
    // A 40 px face is both below the 48 px quality floor and below the ratio: the existing
    // `FaceTooSmall` keeps priority, so the quality gate's behaviour does not change.
    let (pipeline, _pad, _calls) = pipeline_with(centred_detection(40.0));
    let err = pipeline
        .process_frame_with_min_face_ratio(&flat_frame(), 0.10)
        .unwrap_err();
    assert!(
        matches!(err, VisionError::FaceTooSmall { .. }),
        "got {err:?}"
    );
}
