//! Contractual tests for the pre-PAD effective context-scale gate (security review
//! 2026-11-10, GitHub #632 / VPAD-02, `AI/architect_spec_face_backoff.md` §2.4, §8).
//!
//! `pad_crop_window` silently caps the requested PAD context scale at
//! `min((img_h - 1) / box_h, (img_w - 1) / box_w, requested)`, so a face box close enough to
//! the lens ends up cropped almost alone, stripping the context cues (bezel, hand, edge of a
//! print) the PAD model was trained on. `effective_pad_scale` exposes that same capped value
//! so the pipeline can reject the capture *before* any PAD or embedding inference runs,
//! instead of silently scoring a crop the model was never meant to see.
//!
//! This whole file is expected to fail to *compile* until `effective_pad_scale`,
//! `DEFAULT_MIN_PAD_CONTEXT_SCALE`, `FaceQualityRejection::TooClose`,
//! `VisionError::FaceTooClose` and `VisionPipelineConfig::min_pad_context_scale` exist (TDD
//! Red evidence, spec §8).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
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
use soos_vision::crop::{effective_pad_scale, pad_crop_window};
use soos_vision::quality::{FaceQualityRejection, DEFAULT_MIN_PAD_CONTEXT_SCALE};
use soos_vision::{VisionError, VisionPipeline, VisionPipelineConfig};

const W: u32 = 640;
const H: u32 = 480;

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

/// Face box of `w` x `h` pixels centred in the frame, with canonical landmarks.
fn centred_detection(w: f32, h: f32) -> FaceDetection {
    let cx = W as f32 / 2.0;
    let cy = H as f32 / 2.0;
    let box_ = BoundingBox::new(cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0);
    let landmarks = MockFaceDetector::canonical_landmarks_for_box(&box_);
    FaceDetection::with_landmarks(box_, 0.95, landmarks)
}

/// Embedding extractor instrumented with a call counter (vision crate has no shared harness
/// for this; mirrors `crates/daemon/tests/common::CountingExtractor`, spec §8).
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
    config: VisionPipelineConfig,
) -> (VisionPipeline, Arc<MockPadDetector>, Arc<AtomicUsize>) {
    let detector = Arc::new(MockFaceDetector::new_with_detections(vec![detection]));
    let pad = Arc::new(MockPadDetector::new_live());
    let calls = Arc::new(AtomicUsize::new(0));
    let extractor = Arc::new(CountingExtractor {
        inner: MockEmbeddingExtractor::new(512),
        calls: Arc::clone(&calls),
    });
    (
        VisionPipeline::new(detector, pad.clone(), extractor, config),
        pad,
        calls,
    )
}

// ---------------------------------------------------------------------------
// Constants and default config wiring
// ---------------------------------------------------------------------------

#[test]
fn test_default_min_pad_context_scale_is_1_5_and_wired_into_the_default_config() {
    assert_eq!(DEFAULT_MIN_PAD_CONTEXT_SCALE, 1.5);
    let config = VisionPipelineConfig::default();
    assert_eq!(config.min_pad_context_scale, DEFAULT_MIN_PAD_CONTEXT_SCALE);
}

// ---------------------------------------------------------------------------
// effective_pad_scale: direct unit tests of the capped formula
// ---------------------------------------------------------------------------

#[test]
fn test_effective_pad_scale_returns_the_requested_scale_when_it_is_not_capped() {
    // A small box in the middle of a generously sized frame: the cap never binds.
    let bbox = BoundingBox::new(300.0, 300.0, 340.0, 340.0); // 40x40 box
    let scale = 2.7_f32;
    let effective =
        effective_pad_scale(&bbox, scale, 2000, 2000).expect("geometry must be computable");
    assert!(
        (effective - scale).abs() < 1e-3,
        "expected ~{scale}, got {effective}"
    );
}

#[test]
fn test_effective_pad_scale_matches_pad_crop_window_cap_for_a_close_up_box() {
    // A 380x380 box on a 640x480 frame (spec §8's own example): the 2.7x request cannot fit,
    // so the cap binds to min((480-1)/380, (640-1)/380) = min(1.26..., 1.68...) ~= 1.26.
    let bbox = BoundingBox::new(130.0, 50.0, 510.0, 430.0); // 380x380, centred
    let scale = 2.7_f32;
    let effective = effective_pad_scale(&bbox, scale, W, H).expect("geometry must be computable");
    let expected_cap = ((H - 1) as f64 / 380.0).min((W - 1) as f64 / 380.0);
    assert!(
        (f64::from(effective) - expected_cap).abs() < 1e-3,
        "effective={effective} expected_cap={expected_cap}"
    );
    assert!(
        effective < scale,
        "the cap must bind below the requested 2.7x, got {effective}"
    );
}

#[test]
fn test_effective_pad_scale_fails_closed_on_non_finite_or_non_positive_inputs() {
    let valid_box = BoundingBox::new(100.0, 100.0, 200.0, 200.0);
    assert_eq!(effective_pad_scale(&valid_box, f32::NAN, W, H), None);
    assert_eq!(effective_pad_scale(&valid_box, 0.0, W, H), None);
    assert_eq!(effective_pad_scale(&valid_box, -1.0, W, H), None);
    assert_eq!(effective_pad_scale(&valid_box, 2.7, 0, H), None);
    assert_eq!(effective_pad_scale(&valid_box, 2.7, W, 0), None);

    let nan_box = BoundingBox::new(f32::NAN, 100.0, 200.0, 200.0);
    assert_eq!(effective_pad_scale(&nan_box, 2.7, W, H), None);

    // `BoundingBox::new` itself sorts corners (`x1 = min(x1,x2)`, ...), so swapped corners
    // can never reach `effective_pad_scale` as a degenerate box; a genuinely non-positive
    // box is a zero-area one, which `new`'s sorting cannot normalize away.
    let zero_area_box = BoundingBox::new(150.0, 150.0, 150.0, 150.0);
    assert_eq!(effective_pad_scale(&zero_area_box, 2.7, W, H), None);
}

// ---------------------------------------------------------------------------
// Property test: effective_pad_scale matches pad_crop_window's own cap arithmetic (§8)
// ---------------------------------------------------------------------------

proptest! {
    /// For a box kept well inside a frame sized relative to it (no inward-shift clamp ever
    /// triggers), `pad_crop_window`'s resulting geometry and `effective_pad_scale`'s reported
    /// scale must agree: `window.width ~= box_w * effective_scale` (within a few pixels for
    /// truncation and the inclusive +1 bound), and both functions must agree on whether the
    /// geometry is computable at all (`Some`/`None` parity).
    #[test]
    fn prop_effective_pad_scale_matches_pad_crop_window_geometry(
        box_w in 10.0f32..120.0,
        box_h in 10.0f32..120.0,
        scale in 0.3f32..4.0,
    ) {
        // Frame sized with generous margin so the scaled box always fits without the
        // inward-shift clamp changing its size (only pad_crop_window's position logic would
        // be exercised otherwise, which effective_pad_scale deliberately does not model).
        let margin = 50.0f32;
        let img_w = ((box_w * scale) * 2.0 + margin).ceil() as u32 + 2;
        let img_h = ((box_h * scale) * 2.0 + margin).ceil() as u32 + 2;
        let cx = img_w as f32 / 2.0;
        let cy = img_h as f32 / 2.0;
        let bbox = BoundingBox::new(cx - box_w / 2.0, cy - box_h / 2.0, cx + box_w / 2.0, cy + box_h / 2.0);

        let window = pad_crop_window(&bbox, scale, img_w, img_h);
        let effective = effective_pad_scale(&bbox, scale, img_w, img_h);

        prop_assert_eq!(window.is_some(), effective.is_some());
        if let (Some(window), Some(effective)) = (window, effective) {
            let expected_width = box_w * effective;
            let expected_height = box_h * effective;
            prop_assert!(
                (window.width as f32 - expected_width).abs() <= 3.0,
                "width: window={} expected~={} (box_w={box_w} effective={effective})",
                window.width,
                expected_width
            );
            prop_assert!(
                (window.height as f32 - expected_height).abs() <= 3.0,
                "height: window={} expected~={} (box_h={box_h} effective={effective})",
                window.height,
                expected_height
            );
        }
    }

    /// `effective_pad_scale` never panics on arbitrary finite or non-finite inputs.
    #[test]
    fn prop_effective_pad_scale_never_panics(
        x1 in -1.0e6f32..1.0e6,
        y1 in -1.0e6f32..1.0e6,
        x2 in -1.0e6f32..1.0e6,
        y2 in -1.0e6f32..1.0e6,
        scale in -10.0f32..10.0,
        img_w in 0u32..5000,
        img_h in 0u32..5000,
    ) {
        let bbox = BoundingBox::new(x1, y1, x2, y2);
        let _ = effective_pad_scale(&bbox, scale, img_w, img_h);
    }
}

// ---------------------------------------------------------------------------
// Pipeline gate: a 380x380 box on a 640x480 frame triggers FaceTooClose (spec §8 example)
// ---------------------------------------------------------------------------

#[test]
fn test_process_frame_rejects_380px_face_as_too_close_before_pad_and_embedding() {
    let (pipeline, pad, extractor_calls) = pipeline_with(
        centred_detection(380.0, 380.0),
        VisionPipelineConfig::default(),
    );
    let err = pipeline.process_frame(&flat_frame()).unwrap_err();
    match err {
        VisionError::FaceTooClose { scale, min_scale } => {
            assert!(scale < min_scale, "scale={scale} min_scale={min_scale}");
            assert_eq!(min_scale, DEFAULT_MIN_PAD_CONTEXT_SCALE);
        }
        other => panic!("Expected FaceTooClose, got {other:?}"),
    }
    assert_eq!(
        pad.call_count(),
        0,
        "the PAD model must never score a too-close face"
    );
    assert_eq!(
        extractor_calls.load(Ordering::SeqCst),
        0,
        "the embedding extractor must never run on a too-close face"
    );
}

#[test]
fn test_pad_context_scale_gate_runs_before_pad_and_embedding_even_on_a_large_frame() {
    // A 300x300 box, still large enough to pass the face-size gate (>48px) but close enough
    // that 2.7x cannot fit in a 640x480 frame: min((480-1)/300, (640-1)/300) ~= 1.596, still
    // above the 1.5 default floor, so this one must actually pass through. Confirms the
    // positive side of the gate shares the same code path (no PAD/embedding skip by accident).
    let (pipeline, pad, extractor_calls) = pipeline_with(
        centred_detection(300.0, 300.0),
        VisionPipelineConfig::default(),
    );
    let output = pipeline
        .process_frame(&flat_frame())
        .expect("300px face must pass");
    assert!(output.pad_result.is_live);
    assert_eq!(pad.call_count(), 1);
    assert_eq!(extractor_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn test_zero_threshold_disables_the_pad_context_scale_gate() {
    let config = VisionPipelineConfig {
        min_pad_context_scale: 0.0,
        ..Default::default()
    };
    let (pipeline, pad, _extractor_calls) = pipeline_with(centred_detection(380.0, 380.0), config);
    let output = pipeline
        .process_frame(&flat_frame())
        .expect("0.0 must disable the gate entirely");
    assert!(output.pad_result.is_live);
    assert_eq!(pad.call_count(), 1);
}

#[test]
fn test_non_finite_threshold_fails_closed_and_rejects_every_face() {
    let config = VisionPipelineConfig {
        min_pad_context_scale: f32::NAN,
        ..Default::default()
    };
    // Even a large, otherwise-unproblematic face must be rejected: a non-finite threshold is
    // fail-closed, exactly like the existing min_face_width_px / min_pad_crop_sharpness gates.
    let (pipeline, pad, extractor_calls) = pipeline_with(centred_detection(120.0, 120.0), config);
    let err = pipeline.process_frame(&flat_frame()).unwrap_err();
    assert!(
        matches!(err, VisionError::FaceTooClose { .. }),
        "got {err:?}"
    );
    assert_eq!(pad.call_count(), 0);
    assert_eq!(extractor_calls.load(Ordering::SeqCst), 0);
}

// ---------------------------------------------------------------------------
// analyze_frame reports TooClose through the same path as TooSmall
// ---------------------------------------------------------------------------

#[test]
fn test_analyze_frame_reports_too_close_and_skips_pad_and_embedding() {
    let (pipeline, pad, extractor_calls) = pipeline_with(
        centred_detection(380.0, 380.0),
        VisionPipelineConfig::default(),
    );
    let analysis = pipeline.analyze_frame(&flat_frame()).expect("analysis");
    assert_eq!(
        analysis.quality_rejection,
        Some(FaceQualityRejection::TooClose)
    );
    assert!(analysis.pad_result.is_none());
    assert!(analysis.embedding.is_none());
    assert_eq!(pad.call_count(), 0);
    assert_eq!(extractor_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn test_analyze_frame_does_not_report_too_close_for_a_comfortable_face() {
    let (pipeline, _pad, _extractor_calls) = pipeline_with(
        centred_detection(120.0, 120.0),
        VisionPipelineConfig::default(),
    );
    let analysis = pipeline.analyze_frame(&flat_frame()).expect("analysis");
    assert_eq!(analysis.quality_rejection, None);
}
