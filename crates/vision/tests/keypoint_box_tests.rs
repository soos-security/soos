//! GitHub #508 (review finding DDECB-01): the PAD decision runs on a crop of the detection
//! box while the identity decision runs on a crop warped from the five keypoints. Nothing tied
//! them together, so a detection whose keypoints sit on another face than its box could pass
//! PAD on one face and match on another. The pipeline now refuses, before PAD and embedding,
//! a detection whose keypoints are not inside the box (plus a margin) or whose inter-ocular
//! distance is implausible for the box width.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Contractual test suite uses direct assertions"
)]

use std::sync::Arc;

use soos_frame::{Frame, PixelFormat};
use soos_inference_ort::{
    BoundingBox, FaceDetection, FaceLandmarks, MockEmbeddingExtractor, MockFaceDetector,
    MockPadDetector, Point2f,
};
use soos_vision::quality::{
    check_landmarks_bind_box, FaceQualityRejection, LANDMARK_BOX_MARGIN, MAX_IOD_BOX_RATIO,
    MIN_IOD_BOX_RATIO,
};
use soos_vision::{VisionError, VisionPipeline, VisionPipelineConfig};

const W: u32 = 640;
const H: u32 = 480;

fn frame() -> Frame {
    Frame::new(
        vec![128u8; (W * H * 3) as usize],
        W,
        H,
        1_000_000,
        PixelFormat::Rgb24,
        1,
    )
}

fn face_box() -> BoundingBox {
    BoundingBox::new(270.0, 190.0, 370.0, 290.0) // 100x100, centred
}

fn shifted(lm: &FaceLandmarks, dx: f32, dy: f32) -> FaceLandmarks {
    let p = |q: Point2f| Point2f::new(q.x + dx, q.y + dy);
    FaceLandmarks::new(
        p(lm.left_eye),
        p(lm.right_eye),
        p(lm.nose),
        p(lm.mouth_left),
        p(lm.mouth_right),
    )
}

fn run(landmarks: FaceLandmarks) -> (Result<(), VisionError>, Arc<MockPadDetector>) {
    let detection = FaceDetection::with_landmarks(face_box(), 0.95, landmarks);
    let detector = Arc::new(MockFaceDetector::new_with_detections(vec![detection]));
    let pad = Arc::new(MockPadDetector::new_live());
    let config = VisionPipelineConfig {
        min_face_width_px: 0.0,
        min_pad_crop_sharpness: 0.0,
        ..Default::default()
    };
    let pipeline = VisionPipeline::new(
        detector,
        pad.clone(),
        Arc::new(MockEmbeddingExtractor::new(512)),
        config,
    );
    (pipeline.process_frame(&frame()).map(|_| ()), pad)
}

#[test]
fn test_508_canonical_keypoints_inside_the_box_pass() {
    let canonical = MockFaceDetector::canonical_landmarks_for_box(&face_box());
    assert!(check_landmarks_bind_box(&face_box(), &canonical).is_ok());
    let (result, pad) = run(canonical);
    assert!(result.is_ok(), "{result:?}");
    assert!(pad.call_count() > 0);
}

#[test]
fn test_508_keypoints_on_another_face_are_refused_before_pad() {
    let canonical = MockFaceDetector::canonical_landmarks_for_box(&face_box());
    let (result, pad) = run(shifted(&canonical, 200.0, 0.0));
    assert!(
        matches!(result, Err(VisionError::InconsistentFaceGeometry { .. })),
        "{result:?}"
    );
    assert_eq!(
        pad.call_count(),
        0,
        "PAD never scores a mismatched detection"
    );
}

#[test]
fn test_508_margin_and_inter_ocular_bounds() {
    let b = face_box();
    let canonical = MockFaceDetector::canonical_landmarks_for_box(&b);
    let w = b.width();
    // Inside the margin: accepted; beyond it: refused.
    // Shift the keypoints down so the lowest one ends half a margin, or one and a half
    // margins, below the bottom edge of the box.
    let lowest = canonical.mouth_left.y.max(canonical.mouth_right.y);
    let gap = b.y2 - lowest;
    let h = b.height();
    let inside = shifted(&canonical, 0.0, gap + LANDMARK_BOX_MARGIN * 0.5 * h);
    let outside = shifted(&canonical, 0.0, gap + LANDMARK_BOX_MARGIN * 1.5 * h);
    assert!(check_landmarks_bind_box(&b, &inside).is_ok());
    assert!(check_landmarks_bind_box(&b, &outside).is_err());

    // Inter-ocular distance: eyes almost on top of each other, or wider than the box allows.
    let cy = b.y1 + 0.45 * b.height();
    let with_eyes = |lx: f32, rx: f32| {
        FaceLandmarks::new(
            Point2f::new(lx, cy),
            Point2f::new(rx, cy),
            canonical.nose,
            canonical.mouth_left,
            canonical.mouth_right,
        )
    };
    let mid = b.x1 + w / 2.0;
    let narrow = (MIN_IOD_BOX_RATIO * 0.5) * w;
    let wide = (MAX_IOD_BOX_RATIO + 0.1) * w;
    assert!(
        check_landmarks_bind_box(&b, &with_eyes(mid - narrow / 2.0, mid + narrow / 2.0)).is_err()
    );
    assert!(check_landmarks_bind_box(&b, &with_eyes(mid - wide / 2.0, mid + wide / 2.0)).is_err());
    let ok = 0.4 * w;
    assert!(check_landmarks_bind_box(&b, &with_eyes(mid - ok / 2.0, mid + ok / 2.0)).is_ok());
}

#[test]
fn test_508_non_finite_keypoints_fail_closed() {
    let canonical = MockFaceDetector::canonical_landmarks_for_box(&face_box());
    let broken = FaceLandmarks::new(
        Point2f::new(f32::NAN, canonical.left_eye.y),
        canonical.right_eye,
        canonical.nose,
        canonical.mouth_left,
        canonical.mouth_right,
    );
    assert!(matches!(
        check_landmarks_bind_box(&face_box(), &broken),
        Err(VisionError::AlignmentFailed(_))
    ));
}

/// The diagnostics / guided-enrollment path (`analyze_frame`, used by soos-gui) applies the
/// same binding: no PAD verdict and no embedding for a mismatched detection.
#[test]
fn test_508_analyze_frame_reports_inconsistent_geometry_without_pad_or_embedding() {
    let canonical = MockFaceDetector::canonical_landmarks_for_box(&face_box());
    let detection =
        FaceDetection::with_landmarks(face_box(), 0.95, shifted(&canonical, 200.0, 0.0));
    let pad = Arc::new(MockPadDetector::new_live());
    let config = VisionPipelineConfig {
        min_face_width_px: 0.0,
        min_pad_crop_sharpness: 0.0,
        ..Default::default()
    };
    let pipeline = VisionPipeline::new(
        Arc::new(MockFaceDetector::new_with_detections(vec![detection])),
        pad.clone(),
        Arc::new(MockEmbeddingExtractor::new(512)),
        config,
    );
    let analysis = pipeline.analyze_frame(&frame()).unwrap();
    assert_eq!(
        analysis.quality_rejection,
        Some(FaceQualityRejection::InconsistentGeometry)
    );
    assert!(analysis.pad_result.is_none());
    assert!(analysis.embedding.is_none());
    assert_eq!(pad.call_count(), 0);
}
