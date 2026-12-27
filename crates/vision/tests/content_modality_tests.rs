//! Contract tests: the PAD modality is never taken from device metadata alone (security
//! review 2026-11-10 VPAD-03, GitHub #633, batch 14 #491; matrix CRR17-CRR19).
//!
//! An IR node that advertises YUYV, NV12 or MJPEG with generic names is classified `Rgb` (or
//! `Unknown`), so its near-infrared frames used to take the colour PAD path: no IR gate and the
//! 0.85 threshold instead of 0.95. A colour-format frame whose content is achromatic (neutral
//! chroma, greyscale JPEG) now takes the IR policy (fail closed toward the stricter policy).
//! `Rgb24` keeps the format rule (no near-infrared UVC node streams RGB24).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Contractual test suite uses assertions, unwrap and synthetic pixel math"
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use soos_frame::{Frame, PixelFormat, SensorType};
use soos_inference_ort::error::InferenceError;
use soos_inference_ort::mock::{MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_inference_ort::pad::{PadDetector, PadResult};
use soos_vision::{
    convert_to_rgb, rgb_is_achromatic, IrGateRejection, PadInputModality, VisionError,
    VisionPipeline, VisionPipelineConfig, ACHROMATIC_CHANNEL_TOLERANCE, DEFAULT_IR_PAD_THRESHOLD,
    MAX_ACHROMATIC_SAMPLES,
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
    let detector = Arc::new(MockFaceDetector::new_centered_face(W, H, 0.95));
    let pad = Arc::new(CountingPad {
        calls: AtomicUsize::new(0),
        inner: MockPadDetector::new_with_result(pad_result),
    });
    let extractor = Arc::new(MockEmbeddingExtractor::new(512));
    let pipeline = VisionPipeline::new(
        detector,
        pad.clone(),
        extractor,
        // These tests judge the infrared policy itself: they opt in, colour only being the default
        // (ADR 2026-12-26).
        VisionPipelineConfig {
            allow_monochrome: true,
            ..VisionPipelineConfig::default()
        },
    );
    (pipeline, pad)
}

/// YUYV 4:2:2 from a luma plane with the given chroma (`u`, `v`).
fn yuyv(luma: &[u8], u: u8, v: u8) -> Vec<u8> {
    luma.as_chunks::<2>()
        .0
        .iter()
        .flat_map(|pair| [pair[0], u, pair[1], v])
        .collect()
}

/// 16x16 checkerboard luma plane (well exposed, contrasted and textured).
fn checker_luma(lo: u8, hi: u8) -> Vec<u8> {
    let mut data = Vec::with_capacity((W * H) as usize);
    for y in 0..H {
        for x in 0..W {
            let on = ((x / 16) + (y / 16)) % 2 == 0;
            data.push(if on { hi } else { lo });
        }
    }
    data
}

fn yuyv_frame(data: Vec<u8>, sensor: SensorType) -> Frame {
    Frame::new(data, W, H, 1_000_000, PixelFormat::Yuyv, 1).with_sensor_type(sensor)
}

const RGB_16X8_JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08,
    0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B, 0x0C, 0x19, 0x12,
    0x13, 0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20, 0x24, 0x2E, 0x27, 0x20,
    0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31, 0x34, 0x34, 0x34, 0x1F, 0x27,
    0x39, 0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF, 0xDB, 0x00, 0x43, 0x01, 0x09, 0x09,
    0x09, 0x0C, 0x0B, 0x0C, 0x18, 0x0D, 0x0D, 0x18, 0x32, 0x21, 0x1C, 0x21, 0x32, 0x32, 0x32, 0x32,
    0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32,
    0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32,
    0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0x32, 0xFF, 0xC0,
    0x00, 0x11, 0x08, 0x00, 0x08, 0x00, 0x10, 0x03, 0x01, 0x22, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11,
    0x01, 0xFF, 0xC4, 0x00, 0x15, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0xFF, 0xC4, 0x00, 0x16, 0x10, 0x01, 0x01, 0x01,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x15, 0x62,
    0xFF, 0xC4, 0x00, 0x15, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x07, 0xFF, 0xC4, 0x00, 0x17, 0x11, 0x00, 0x03, 0x01, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05, 0x16, 0x52,
    0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00, 0x9A, 0x54,
    0xD1, 0x53, 0x40, 0xA3, 0x4C, 0x2D, 0xC0, 0x9D, 0x13, 0x0D, 0x9F, 0xFF, 0xD9,
];

const GREY_16X8_JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08,
    0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B, 0x0C, 0x19, 0x12,
    0x13, 0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20, 0x24, 0x2E, 0x27, 0x20,
    0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31, 0x34, 0x34, 0x34, 0x1F, 0x27,
    0x39, 0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x08,
    0x00, 0x10, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00, 0x15, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0xFF, 0xC4, 0x00,
    0x17, 0x10, 0x00, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x17, 0x64, 0xA2, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00,
    0x8E, 0xEA, 0xB4, 0x1D, 0xD5, 0x68, 0xFF, 0xD9,
];

fn modality_of(frame: &Frame) -> PadInputModality {
    let rgb = convert_to_rgb(&frame.data, frame.width, frame.height, frame.format).unwrap();
    PadInputModality::for_frame_content(frame, &rgb)
}

/// CRR17: a flat YUYV frame with neutral chroma from a node classified `Rgb` runs the IR gate
/// (the RGB-trained model is not consulted).
#[test]
fn test_crr17_neutral_chroma_yuyv_from_rgb_node_runs_the_ir_gate() {
    let (pipeline, pad) = pipeline(PadResult::live(0.99));
    let frame = yuyv_frame(
        yuyv(&vec![128u8; (W * H) as usize], 128, 128),
        SensorType::Rgb,
    );
    let err = pipeline
        .process_frame(&frame)
        .expect_err("a flat achromatic crop must never be accepted");
    assert!(
        matches!(
            err,
            VisionError::IrLivenessGateFailed {
                reason: IrGateRejection::LowContrast
            }
        ),
        "unexpected error: {err:?}"
    );
    assert_eq!(pad.calls.load(Ordering::SeqCst), 0);
}

/// CRR17: a textured neutral-chroma YUYV frame (chroma off by up to 2) from an `Unknown` node is
/// scored against the IR threshold.
#[test]
fn test_crr17_near_neutral_chroma_yuyv_uses_the_ir_threshold() {
    let (pipeline, _pad) = pipeline(PadResult::live(0.90));
    for (u, v) in [(128, 128), (126, 130), (130, 126)] {
        let frame = yuyv_frame(yuyv(&checker_luma(90, 170), u, v), SensorType::Unknown);
        match pipeline.process_frame(&frame) {
            Err(VisionError::PadFailed { threshold, .. }) => {
                assert_eq!(threshold, DEFAULT_IR_PAD_THRESHOLD, "chroma ({u}, {v})");
            }
            other => {
                panic!("chroma ({u}, {v}): expected PadFailed at the IR threshold, got {other:?}")
            }
        }
    }
}

/// CRR17: a colour YUYV frame (chroma far from neutral) keeps the colour path.
#[test]
fn test_crr17_colour_yuyv_keeps_the_colour_path() {
    let (pipeline, pad) = pipeline(PadResult::live(0.90));
    let frame = yuyv_frame(yuyv(&checker_luma(90, 170), 100, 170), SensorType::Rgb);
    let output = pipeline
        .process_frame(&frame)
        .expect("a colour frame keeps the RGB threshold (0.90 >= 0.85)");
    assert!(output.pad_result.is_live);
    assert_eq!(pad.calls.load(Ordering::SeqCst), 1);
    assert_eq!(modality_of(&frame), PadInputModality::Color);
}

/// CRR18: a greyscale (L8) MJPEG frame from an `Unknown` node is monochrome; a colour MJPEG
/// frame is not.
#[test]
fn test_crr18_greyscale_mjpeg_is_monochrome_and_colour_mjpeg_is_not() {
    let grey = Frame::new(GREY_16X8_JPEG.to_vec(), 16, 8, 1, PixelFormat::Mjpeg, 1)
        .with_sensor_type(SensorType::Unknown);
    assert_eq!(modality_of(&grey), PadInputModality::Monochrome);
    let colour = Frame::new(RGB_16X8_JPEG.to_vec(), 16, 8, 1, PixelFormat::Mjpeg, 1)
        .with_sensor_type(SensorType::Rgb);
    assert_eq!(modality_of(&colour), PadInputModality::Color);
}

/// CRR18: an NV12 frame with neutral chroma is monochrome; with colour chroma it is not.
#[test]
fn test_crr18_nv12_follows_its_chroma() {
    let (w, h) = (16u32, 8u32);
    let luma: Vec<u8> = (0..w * h).map(|i| (i * 7 % 200 + 20) as u8).collect();
    let mut neutral = luma.clone();
    neutral.extend(std::iter::repeat_n(128u8, (w * h / 2) as usize));
    let frame =
        Frame::new(neutral, w, h, 1, PixelFormat::Nv12, 1).with_sensor_type(SensorType::Rgb);
    assert_eq!(modality_of(&frame), PadInputModality::Monochrome);
    let mut colour = luma;
    colour.extend([90u8, 180].repeat((w * h / 4) as usize));
    let frame = Frame::new(colour, w, h, 1, PixelFormat::Nv12, 1).with_sensor_type(SensorType::Rgb);
    assert_eq!(modality_of(&frame), PadInputModality::Color);
}

/// CRR18: `Rgb24` keeps the format rule (flat grey RGB24 stays colour), an `Infrared` stamp
/// stays monochrome whatever the content, and `Grey` stays monochrome.
#[test]
fn test_crr18_rgb24_infrared_and_grey_keep_their_rules() {
    let flat = vec![128u8; 16 * 8 * 3];
    let rgb24 =
        Frame::new(flat.clone(), 16, 8, 1, PixelFormat::Rgb24, 1).with_sensor_type(SensorType::Rgb);
    assert_eq!(
        PadInputModality::for_frame_content(&rgb24, &flat),
        PadInputModality::Color
    );
    let colour: Vec<u8> = [200u8, 40, 40].repeat(16 * 8);
    let ir = Frame::new(
        yuyv(&[60u8; 16 * 8], 90, 200),
        16,
        8,
        1,
        PixelFormat::Yuyv,
        1,
    )
    .with_sensor_type(SensorType::Infrared);
    assert_eq!(
        PadInputModality::for_frame_content(&ir, &colour),
        PadInputModality::Monochrome
    );
    let grey = Frame::new(vec![10u8; 16 * 8], 16, 8, 1, PixelFormat::Grey, 1);
    assert_eq!(
        PadInputModality::for_frame_content(&grey, &colour),
        PadInputModality::Monochrome
    );
}

/// CRR19: the achromatic test: tolerance bound inclusive, any chromatic sample decides,
/// malformed buffers are never achromatic, sampling is bounded.
#[test]
fn test_crr19_rgb_is_achromatic_rules() {
    let t = ACHROMATIC_CHANNEL_TOLERANCE;
    assert!(rgb_is_achromatic(&[100, 100 + t, 100]));
    assert!(!rgb_is_achromatic(&[100, 101 + t, 100]));
    assert!(!rgb_is_achromatic(&[]));
    assert!(!rgb_is_achromatic(&[1, 2]));
    assert!(!rgb_is_achromatic(&[1, 1, 1, 1]));
    let mut mostly_grey = vec![50u8; 3 * 1000];
    mostly_grey[3 * 500] = 200;
    assert!(
        !rgb_is_achromatic(&mostly_grey),
        "one colour pixel among sampled pixels decides"
    );
    assert_eq!(MAX_ACHROMATIC_SAMPLES, 4096);
    // A large grey buffer is still classified (bounded sampling, no panic).
    assert!(rgb_is_achromatic(&vec![77u8; 3 * 1920 * 1080]));
}
