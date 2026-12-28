//! Contract tests of the second colour-only barrier (matrix CCO9–CCO10, ADR 2026-12-26 "Colour
//! Cameras Only Until Infrared Is Proven"): a face in a frame without colour is refused before any
//! liveness or recognition model runs, as an unusable picture and never as an attack.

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
use soos_inference_ort::pad::{PadDetector, PadResult};
use soos_vision::{FaceQualityRejection, VisionError, VisionPipeline, VisionPipelineConfig};

const W: u32 = 640;
const H: u32 = 480;

/// A liveness model that always says "live" and counts its calls.
struct CountingPad(AtomicUsize);

impl PadDetector for CountingPad {
    fn evaluate_liveness(&self, _: &[u8], _: u32, _: u32) -> Result<PadResult, InferenceError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(PadResult::live(0.99))
    }
}

fn pipeline(config: VisionPipelineConfig) -> (VisionPipeline, Arc<CountingPad>) {
    let pad = Arc::new(CountingPad(AtomicUsize::new(0)));
    let pipeline = VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(W, H, 0.95)),
        pad.clone(),
        Arc::new(MockEmbeddingExtractor::new(128)),
        config,
    );
    (pipeline, pad)
}

fn checker() -> Vec<u8> {
    (0..H)
        .flat_map(|y| (0..W).map(move |x| if (x / 16 + y / 16) % 2 == 0 { 170 } else { 90 }))
        .collect()
}

fn yuyv(u: u8, v: u8) -> Vec<u8> {
    checker()
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|p| [p[0], u, p[1], v])
        .collect()
}

fn frame(data: Vec<u8>, format: PixelFormat, sensor: SensorType) -> Frame {
    Frame::new(data, W, H, 1_000_000, format, 1).with_sensor_type(sensor)
}

fn frames_without_colour() -> Vec<(&'static str, Frame)> {
    vec![
        (
            "infrared camera",
            frame(checker(), PixelFormat::Grey, SensorType::Infrared),
        ),
        (
            "greyscale format",
            frame(checker(), PixelFormat::Grey, SensorType::Unknown),
        ),
        (
            "infrared stamp on a colour format",
            frame(yuyv(90, 170), PixelFormat::Yuyv, SensorType::Infrared),
        ),
        (
            "infrared camera taken for a colour one",
            frame(yuyv(128, 128), PixelFormat::Yuyv, SensorType::Rgb),
        ),
        (
            "nearly neutral chroma",
            frame(yuyv(126, 130), PixelFormat::Yuyv, SensorType::Rgb),
        ),
    ]
}

/// CCO9: refused by default, before the liveness model, with an error that is not an attack.
#[test]
fn test_cco9_a_face_without_colour_is_refused_before_liveness() {
    for (label, frame) in frames_without_colour() {
        let (pipeline, pad) = pipeline(VisionPipelineConfig::default());
        let err = pipeline.process_frame(&frame).expect_err(label);
        assert!(matches!(err, VisionError::NoColour), "{label}: {err:?}");
        assert_eq!(pad.0.load(Ordering::SeqCst), 0, "{label}");
    }
}

/// CCO9: the app's analysis agrees: no liveness result and no embedding to sample.
#[test]
fn test_cco9_the_app_analysis_gives_no_verdict_without_colour() {
    for (label, frame) in frames_without_colour() {
        let (pipeline, pad) = pipeline(VisionPipelineConfig::default());
        let analysis = pipeline.analyze_frame(&frame).unwrap();
        assert_eq!(
            analysis.quality_rejection,
            Some(FaceQualityRejection::NoColour),
            "{label}"
        );
        assert!(analysis.pad_result.is_none(), "{label}");
        assert!(analysis.embedding.is_none(), "{label}");
        assert_eq!(pad.0.load(Ordering::SeqCst), 0, "{label}");
    }
}

/// CCO10: a colour frame is unaffected.
#[test]
fn test_cco10_colour_frames_are_unchanged() {
    let (pipeline, pad) = pipeline(VisionPipelineConfig::default());
    let colour = frame(yuyv(100, 170), PixelFormat::Yuyv, SensorType::Rgb);
    assert!(pipeline.process_frame(&colour).unwrap().pad_result.is_live);
    assert_eq!(pad.0.load(Ordering::SeqCst), 1);
}

/// CCO10: a grey scene without a face stays "no face", so absence detection keeps working.
#[test]
fn test_cco10_an_empty_grey_scene_is_still_no_face() {
    let pipeline = VisionPipeline::new(
        Arc::new(MockFaceDetector::new_with_detections(Vec::new())),
        Arc::new(MockPadDetector::new_live()),
        Arc::new(MockEmbeddingExtractor::new(128)),
        VisionPipelineConfig::default(),
    );
    let grey = frame(yuyv(128, 128), PixelFormat::Yuyv, SensorType::Rgb);
    assert!(matches!(
        pipeline.process_frame(&grey),
        Err(VisionError::NoFaceDetected)
    ));
}
