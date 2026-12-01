//! GitHub #524 (ENRL-01): templates computed by `soos-enroll --mock` are recorded under a
//! reserved model id that the daemon never loads (they authenticate nobody), and `--mock`
//! never replaces a template computed by the real models (no silent loss of a real template).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::sync::Arc;

use clap::Parser;
use tempfile::TempDir;

use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey};
use soos_camera_v4l::{CameraConfig, MockCameraManager};
use soos_enrollment_cli::args::{Cli, Commands, VerifyArgs};
use soos_enrollment_cli::error::EnrollmentCliError;
use soos_enrollment_cli::service::{
    EnrollmentService, MOCK_EMBEDDING_MODEL_ID, MODEL_ID_EMBEDDING,
};
use soos_enrollment_cli::EnrollArgs;
use soos_inference_ort::{
    template_matches_model, BoundingBox, FaceDetection, FaceLandmarks, MockEmbeddingExtractor,
    MockFaceDetector, MockPadDetector, Point2f,
};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

fn mock_service(temp: &TempDir, mock_backends: bool) -> (EnrollmentService, Arc<BiometricStore>) {
    let key = MasterKey::generate().unwrap();
    let store = Arc::new(BiometricStore::new(temp.path().join("biometrics"), key).unwrap());
    let landmarks = FaceLandmarks {
        left_eye: Point2f { x: 38.0, y: 52.0 },
        right_eye: Point2f { x: 74.0, y: 52.0 },
        nose: Point2f { x: 56.0, y: 70.0 },
        mouth_left: Point2f { x: 42.0, y: 88.0 },
        mouth_right: Point2f { x: 70.0, y: 88.0 },
    };
    let detection = FaceDetection {
        box_: BoundingBox::new(20.0, 20.0, 80.0, 80.0),
        score: 0.95,
        landmarks: Some(landmarks),
    };
    let pipeline = Arc::new(VisionPipeline::new(
        Arc::new(MockFaceDetector::new_with_detections(vec![detection])),
        Arc::new(MockPadDetector::new_live()),
        Arc::new(MockEmbeddingExtractor::new(512)),
        VisionPipelineConfig::default(),
    ));
    let camera = Arc::new(MockCameraManager::new(CameraConfig {
        warmup_frames: 0,
        ..Default::default()
    }));
    (
        EnrollmentService::new(store.clone(), camera, pipeline, false)
            .with_mock_backends(mock_backends),
        store,
    )
}

fn enroll_args(uid: u32) -> EnrollArgs {
    let uid = uid.to_string();
    let cli = Cli::try_parse_from([
        "soos-enroll",
        "enroll",
        "--uid",
        uid.as_str(),
        "--frames",
        "2",
        "--yes",
    ])
    .unwrap();
    match cli.command {
        Commands::Enroll(args) => args,
        other => panic!("expected enroll, got {other:?}"),
    }
}

fn real_template(uid: u32) -> BiometricTemplate {
    BiometricTemplate::new(
        uid,
        MODEL_ID_EMBEDDING.to_string(),
        "2.0.0".to_string(),
        1,
        zeroize::Zeroizing::new(vec![0.25f32; 512]),
    )
    .unwrap()
}

#[test]
fn test_enrl01_mock_model_id_is_reserved_and_never_matches_the_loaded_model() {
    assert_eq!(MOCK_EMBEDDING_MODEL_ID, "soos_mock_embedding");
    assert_ne!(MOCK_EMBEDDING_MODEL_ID, MODEL_ID_EMBEDDING);
    assert!(!template_matches_model(
        MODEL_ID_EMBEDDING,
        Some(soos_inference_ort::EMBEDDING_DIMENSION),
        MOCK_EMBEDDING_MODEL_ID,
        soos_inference_ort::EMBEDDING_DIMENSION,
    ));
}

#[test]
fn test_enrl01_mock_enroll_records_the_reserved_model_id() {
    let temp = TempDir::new().unwrap();
    let (service, store) = mock_service(&temp, true);
    let outcome = service.enroll(&enroll_args(1600), |_| true).unwrap();
    assert_eq!(outcome.model_id, MOCK_EMBEDDING_MODEL_ID);
    assert_eq!(
        store.get(1600).unwrap().unwrap().model_id,
        MOCK_EMBEDDING_MODEL_ID
    );
}

#[test]
fn test_enrl01_mock_enroll_never_replaces_a_real_template() {
    let temp = TempDir::new().unwrap();
    let (service, store) = mock_service(&temp, true);
    store.enroll(&real_template(1601)).unwrap();
    let before = std::fs::read(store.template_path(1601).unwrap()).unwrap();

    let result = service.enroll(&enroll_args(1601), |_| true);
    assert!(
        matches!(
            result,
            Err(EnrollmentCliError::MockWouldReplaceTemplate(1601))
        ),
        "got {result:?}"
    );
    let after = std::fs::read(store.template_path(1601).unwrap()).unwrap();
    assert_eq!(before, after, "the real template is left byte-identical");
}

#[test]
fn test_enrl01_mock_enroll_may_replace_a_mock_template() {
    let temp = TempDir::new().unwrap();
    let (service, store) = mock_service(&temp, true);
    service.enroll(&enroll_args(1602), |_| true).unwrap();
    let outcome = service.enroll(&enroll_args(1602), |_| true).unwrap();
    assert!(outcome.replaced_existing);
    assert_eq!(
        store.get(1602).unwrap().unwrap().model_id,
        MOCK_EMBEDDING_MODEL_ID
    );
}

#[test]
fn test_enrl01_mock_verify_accepts_only_mock_templates() {
    let temp = TempDir::new().unwrap();
    let (service, store) = mock_service(&temp, true);
    service.enroll(&enroll_args(1603), |_| true).unwrap();
    service
        .verify(&VerifyArgs {
            uid: Some(1603),
            username: None,
        })
        .expect("--mock verify accepts the template --mock enrolled");

    store.enroll(&real_template(1604)).unwrap();
    let result = service.verify(&VerifyArgs {
        uid: Some(1604),
        username: None,
    });
    assert!(
        matches!(
            result,
            Err(EnrollmentCliError::TemplateModelMismatch { .. })
        ),
        "got {result:?}"
    );
}

#[test]
fn test_enrl01_real_service_keeps_the_loaded_model_id() {
    let temp = TempDir::new().unwrap();
    let (service, store) = mock_service(&temp, false);
    service.enroll(&enroll_args(1605), |_| true).unwrap();
    assert_eq!(
        store.get(1605).unwrap().unwrap().model_id,
        MODEL_ID_EMBEDDING
    );
}
