//! Regression tests: uniform content from an unclassified source keeps the format rule
//! (security review 2026-11-10 VPAD-03, GitHub #633, batch 14 #491 CI follow-up; matrix CRR23).
//!
//! The V5 latency contract feeds a uniform grey YUYV frame stamped `Unknown`. A frame whose every
//! pixel is identical carries no sensor evidence and holds no face for a real detector, so the
//! content rule does not route it to the IR policy. An `Rgb` stamp never gets this exception and
//! any non-uniform achromatic frame still takes the IR policy.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite uses assertions, unwrap and synthetic pixel math"
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use soos_frame::{Frame, PixelFormat, SensorType};
use soos_inference_ort::error::InferenceError;
use soos_inference_ort::mock::{MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_inference_ort::pad::{AttackType, PadDetector, PadResult};
use soos_vision::{
    convert_to_rgb, rgb_is_uniform, PadInputModality, VisionError, VisionPipeline,
    VisionPipelineConfig,
};

const W: u32 = 640;
const H: u32 = 480;

struct CountingPad {
    calls: AtomicUsize,
    inner: MockPadDetector,
}

impl PadDetector for CountingPad {
    fn evaluate_liveness(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
    ) -> Result<PadResult, InferenceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.evaluate_liveness(rgb, width, height)
    }
}

fn pipeline(pad_result: PadResult) -> (VisionPipeline, Arc<CountingPad>) {
    let detector = Arc::new(MockFaceDetector::new_centered_face(W, H, 0.99));
    let pad = Arc::new(CountingPad {
        calls: AtomicUsize::new(0),
        inner: MockPadDetector::new_with_result(pad_result),
    });
    let extractor = Arc::new(MockEmbeddingExtractor::new(512));
    let pipeline = VisionPipeline::new(
        detector,
        pad.clone(),
        extractor,
        VisionPipelineConfig::default(),
    );
    (pipeline, pad)
}

/// The V5 bench frame: every byte 128 (uniform grey, neutral chroma), `Frame::new` stamp.
fn uniform_yuyv() -> Frame {
    Frame::new(
        vec![128u8; (W * H * 2) as usize],
        W,
        H,
        1_000_000,
        PixelFormat::Yuyv,
        1,
    )
}

fn modality_of(frame: &Frame) -> PadInputModality {
    let rgb = convert_to_rgb(&frame.data, frame.width, frame.height, frame.format).unwrap();
    PadInputModality::for_frame_content(frame, &rgb)
}

/// CRR23: the uniform `Unknown` frame takes the colour path: processed, PAD consulted once.
#[test]
fn test_crr23_uniform_unknown_yuyv_keeps_the_colour_path() {
    let frame = uniform_yuyv();
    assert_eq!(frame.sensor_type, SensorType::Unknown);
    assert_eq!(modality_of(&frame), PadInputModality::Color);
    let (pipeline, pad) = pipeline(PadResult::live(0.98));
    let output = pipeline
        .process_frame(&frame)
        .expect("a uniform unclassified frame keeps the format rule (colour path)");
    assert!(output.pad_result.is_live);
    assert_eq!(pad.calls.load(Ordering::SeqCst), 1);
}

/// CRR23: the exception never accepts a spoof verdict or a score below the colour threshold.
#[test]
fn test_crr23_uniform_unknown_frame_still_denies_a_spoof() {
    let config = VisionPipelineConfig::default();
    let (spoofed, _) = pipeline(PadResult::spoof(0.10, AttackType::UnknownSpoof));
    assert!(matches!(
        spoofed.process_frame(&uniform_yuyv()),
        Err(VisionError::PadFailed { .. })
    ));
    let (weak, _) = pipeline(PadResult::live(0.50));
    match weak.process_frame(&uniform_yuyv()) {
        Err(VisionError::PadFailed { threshold, .. }) => {
            assert_eq!(threshold, config.pad_threshold);
        }
        other => panic!("expected PadFailed at the colour threshold, got {other:?}"),
    }
}

/// CRR23: the exception is limited to uniform frames stamped `Unknown`.
#[test]
fn test_crr23_exception_is_limited_to_uniform_unknown_frames() {
    // Same uniform frame from a classified colour node: IR policy (the #633 surface).
    let rgb_node = uniform_yuyv().with_sensor_type(SensorType::Rgb);
    assert_eq!(modality_of(&rgb_node), PadInputModality::Monochrome);

    // One differing luma sample makes the frame non-uniform: IR policy for `Unknown` too.
    let mut data = vec![128u8; (W * H * 2) as usize];
    let last = data.len() - 2;
    data[last] = 129;
    let nearly = Frame::new(data, W, H, 1, PixelFormat::Yuyv, 1);
    assert_eq!(modality_of(&nearly), PadInputModality::Monochrome);

    // Uniform neutral NV12 follows the same rule.
    let (w, h) = (16u32, 8u32);
    let nv12 = vec![128u8; (w * h * 3 / 2) as usize];
    let unknown = Frame::new(nv12.clone(), w, h, 1, PixelFormat::Nv12, 1);
    assert_eq!(modality_of(&unknown), PadInputModality::Color);
    let rgb = Frame::new(nv12, w, h, 1, PixelFormat::Nv12, 1).with_sensor_type(SensorType::Rgb);
    assert_eq!(modality_of(&rgb), PadInputModality::Monochrome);

    // `Infrared` and `Grey` keep their rules on uniform content.
    let ir = uniform_yuyv().with_sensor_type(SensorType::Infrared);
    assert_eq!(modality_of(&ir), PadInputModality::Monochrome);
    let grey = Frame::new(vec![128u8; 16 * 8], 16, 8, 1, PixelFormat::Grey, 1);
    assert_eq!(modality_of(&grey), PadInputModality::Monochrome);
}

/// CRR23: `rgb_is_uniform` rules: whole-buffer scan, malformed buffers never uniform.
#[test]
fn test_crr23_rgb_is_uniform_rules() {
    assert!(rgb_is_uniform(&[7, 7, 7]));
    assert!(rgb_is_uniform(&[1, 2, 3, 1, 2, 3]));
    assert!(!rgb_is_uniform(&[1, 2, 3, 1, 2, 4]));
    assert!(!rgb_is_uniform(&[]));
    assert!(!rgb_is_uniform(&[1, 1]));
    assert!(!rgb_is_uniform(&[1, 1, 1, 1]));
    // A single differing pixel anywhere decides (no sampling).
    let mut large = vec![90u8; 3 * 1920 * 1080];
    assert!(rgb_is_uniform(&large));
    large[3 * 1001 + 1] = 91;
    assert!(!rgb_is_uniform(&large));
}
