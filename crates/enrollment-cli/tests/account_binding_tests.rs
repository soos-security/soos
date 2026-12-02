//! GitHub #499 (BSTO-01): `soos-enroll` binds every template it writes to the account name
//! of the target UID, refuses (in production) a UID that has no account, and flags in `list`
//! the templates whose account no longer owns the UID.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use tempfile::TempDir;

use soos_biometric_store::{AccountBinding, BiometricStore, BiometricTemplate, MasterKey};
use soos_camera_v4l::{CameraConfig, MockCameraManager};
use soos_enrollment_cli::args::{Cli, Commands, ImportArgs};
use soos_enrollment_cli::error::EnrollmentCliError;
use soos_enrollment_cli::service::{
    format_account_warnings, EnrollmentService, TemplateAccountStatus, IMPORT_EMBEDDING_DIM,
    IMPORT_STDIN_PATH, MODEL_ID_EMBEDDING,
};
use soos_enrollment_cli::EnrollArgs;
use soos_inference_ort::{
    BoundingBox, FaceDetection, FaceLandmarks, MockEmbeddingExtractor, MockFaceDetector,
    MockPadDetector, Point2f,
};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

fn lookup_alice(_uid: u32) -> Result<Option<String>, String> {
    Ok(Some("alice".to_string()))
}

fn lookup_none(_uid: u32) -> Result<Option<String>, String> {
    Ok(None)
}

fn lookup_error(_uid: u32) -> Result<Option<String>, String> {
    Err("nss backend unavailable".to_string())
}

/// UID 1 is alice, UID 2 is bob, UID 3 and UID 4 have no account.
fn lookup_table(uid: u32) -> Result<Option<String>, String> {
    Ok(match uid {
        1 => Some("alice".to_string()),
        2 => Some("bob".to_string()),
        _ => None,
    })
}

fn store(temp: &TempDir) -> Arc<BiometricStore> {
    let key = MasterKey::generate().unwrap();
    Arc::new(BiometricStore::new(temp.path().join("biometrics"), key).unwrap())
}

fn import_args(uid: u32) -> ImportArgs {
    ImportArgs {
        uid: Some(uid),
        username: None,
        file: PathBuf::from(IMPORT_STDIN_PATH),
        model_id: MODEL_ID_EMBEDDING.to_string(),
        model_version: "2.0.0".to_string(),
    }
}

fn embedding_json() -> Cursor<Vec<u8>> {
    Cursor::new(
        serde_json::to_string(&vec![0.25f32; IMPORT_EMBEDDING_DIM])
            .unwrap()
            .into_bytes(),
    )
}

fn mock_pipeline_service(store: &Arc<BiometricStore>) -> EnrollmentService {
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
    EnrollmentService::new(Arc::clone(store), camera, pipeline, false)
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

#[test]
fn test_bsto01_import_binds_the_account_name() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let service = EnrollmentService::new_store_only(Arc::clone(&store), false)
        .with_account_lookup(lookup_alice);
    service
        .import_from_reader(&import_args(1000), embedding_json())
        .unwrap();
    assert_eq!(
        store.get(1000).unwrap().unwrap().account.as_deref(),
        Some("alice")
    );
}

#[test]
fn test_bsto01_required_account_refuses_a_uid_without_account() {
    for lookup in [
        lookup_none as fn(u32) -> Result<Option<String>, String>,
        lookup_error,
    ] {
        let temp = TempDir::new().unwrap();
        let store = store(&temp);
        let service = EnrollmentService::new_store_only(Arc::clone(&store), false)
            .with_account_lookup(lookup)
            .with_required_account(true);
        let result = service.import_from_reader(&import_args(4242), embedding_json());
        assert!(
            matches!(result, Err(EnrollmentCliError::AccountNotFound(4242))),
            "got {result:?}"
        );
        assert!(!store.exists(4242).unwrap(), "nothing is written");
    }
}

#[test]
fn test_bsto01_optional_account_writes_an_unbound_template() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let service = EnrollmentService::new_store_only(Arc::clone(&store), false)
        .with_account_lookup(lookup_none);
    service
        .import_from_reader(&import_args(4243), embedding_json())
        .unwrap();
    assert_eq!(store.get(4243).unwrap().unwrap().account, None);
}

#[test]
fn test_bsto01_enroll_binds_the_account_name() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let service = mock_pipeline_service(&store)
        .with_account_lookup(lookup_alice)
        .with_required_account(true);
    service.enroll(&enroll_args(1500), |_| true).unwrap();
    assert_eq!(
        store.get(1500).unwrap().unwrap().account.as_deref(),
        Some("alice")
    );
}

#[test]
fn test_bsto01_enroll_refuses_a_uid_without_account_before_any_write() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let service = mock_pipeline_service(&store)
        .with_account_lookup(lookup_none)
        .with_required_account(true);
    let result = service.enroll(&enroll_args(1501), |_| true);
    assert!(
        matches!(result, Err(EnrollmentCliError::AccountNotFound(1501))),
        "got {result:?}"
    );
    assert!(!store.exists(1501).unwrap());
}

#[test]
fn test_bsto01_list_account_bindings_flags_orphaned_and_reused_uids() {
    let temp = TempDir::new().unwrap();
    let store = store(&temp);
    let base = |uid: u32| {
        BiometricTemplate::new(
            uid,
            MODEL_ID_EMBEDDING.to_string(),
            "2.0.0".to_string(),
            1,
            zeroize::Zeroizing::new(vec![0.25f32; IMPORT_EMBEDDING_DIM]),
        )
        .unwrap()
    };
    store
        .enroll(&base(1).with_account("alice").unwrap())
        .unwrap();
    store
        .enroll(&base(2).with_account("carol").unwrap())
        .unwrap();
    store
        .enroll(&base(3).with_account("dave").unwrap())
        .unwrap();
    store.enroll(&base(4)).unwrap();

    let service = EnrollmentService::new_store_only(Arc::clone(&store), false)
        .with_account_lookup(lookup_table);
    let statuses = service.list_account_bindings().unwrap();
    assert_eq!(
        statuses,
        vec![
            TemplateAccountStatus {
                uid: 1,
                binding: AccountBinding::Bound,
            },
            TemplateAccountStatus {
                uid: 2,
                binding: AccountBinding::Mismatch,
            },
            TemplateAccountStatus {
                uid: 3,
                binding: AccountBinding::NoAccount,
            },
            TemplateAccountStatus {
                uid: 4,
                binding: AccountBinding::Unbound,
            },
        ]
    );

    let lines = format_account_warnings(&statuses);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("UID 1:")), "{lines:?}");
    let reused = lines.iter().find(|l| l.contains("UID 2:")).unwrap();
    assert!(reused.starts_with("[WARN]") && reused.contains("soos-enroll delete --uid 2"));
    let orphan = lines.iter().find(|l| l.contains("UID 3:")).unwrap();
    assert!(orphan.starts_with("[WARN]") && orphan.contains("soos-enroll delete --uid 3"));
    let legacy = lines.iter().find(|l| l.contains("UID 4:")).unwrap();
    assert!(legacy.starts_with("[INFO]") && legacy.contains("re-enroll"));
    for line in &lines {
        assert!(
            !line.contains("carol") && !line.contains("dave"),
            "warnings name UIDs, not recorded names: {line}"
        );
    }
}

#[test]
fn test_bsto01_production_builders_require_the_account() {
    let source = include_str!("../src/service.rs");
    let store_only = &source[source.find("pub fn build_store_only(").unwrap()..];
    let store_only = &store_only[..store_only.find("\n}\n").unwrap()];
    assert!(
        store_only.contains(".with_required_account(true)"),
        "build_store_only must require an account"
    );
    let full = &source[source
        .find("pub fn build_full_service_with_notes(")
        .unwrap()..];
    let full = &full[..full.find("\n}\n").unwrap()];
    assert!(
        full.contains(".with_required_account(!cli.mock)"),
        "the full service requires an account outside --mock"
    );
    assert!(
        full.contains(".with_mock_backends(cli.mock)"),
        "the full service tags --mock templates"
    );
}
