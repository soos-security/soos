//! GitHub #525 (ENRL-02): `soos-enroll enroll` and `soos-enroll verify` apply the
//! `[pipeline.thresholds]` of `daemon.toml` exactly like `soos-daemon` (owner decision of
//! 2026-12-10: Q2 = apply through `build_with_security_floor`, Q3 = fail closed, Q4 = shared
//! parser in `soos-policy`, Q5 = print the applied thresholds and their source).
//!
//! Every test uses a temporary directory, never `/etc`, and mock backends only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::float_cmp,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses assertions, unwrap and indexing"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;
use zeroize::Zeroizing;

use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey};
use soos_camera_v4l::{CameraConfig, MockCameraManager, PixelFormat};
use soos_enrollment_cli::args::{Cli, Commands, EnrollArgs, VerifyArgs};
use soos_enrollment_cli::error::EnrollmentCliError;
use soos_enrollment_cli::service::{build_full_service_with_notes, EnrollmentService};
use soos_enrollment_cli::thresholds::{
    enrollment_pipeline_config, read_enrollment_thresholds, ThresholdSource,
};
use soos_inference_ort::{
    BoundingBox, EmbeddingExtractor, FaceDetection, FaceLandmarks, MockEmbeddingExtractor,
    MockFaceDetector, MockPadDetector, PadResult, Point2f,
};
use soos_policy::ThresholdConfig;
use soos_protocol::Verdict;
use soos_vision::{VisionError, VisionPipeline, VisionPipelineConfig};

const UID: u32 = 2525;

fn write_config(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("daemon.toml");
    std::fs::write(&path, body).unwrap();
    path
}

fn detection() -> FaceDetection {
    FaceDetection {
        box_: BoundingBox::new(20.0, 20.0, 80.0, 80.0),
        score: 0.98,
        landmarks: Some(FaceLandmarks {
            left_eye: Point2f { x: 38.0, y: 52.0 },
            right_eye: Point2f { x: 74.0, y: 52.0 },
            nose: Point2f { x: 56.0, y: 70.0 },
            mouth_left: Point2f { x: 42.0, y: 88.0 },
            mouth_right: Point2f { x: 70.0, y: 88.0 },
        }),
    }
}

/// A mock service whose PAD model scores every frame live at `pad_score`, with the pipeline
/// configuration `config`.
fn service(
    temp: &TempDir,
    pad_score: f32,
    config: VisionPipelineConfig,
    with_template: bool,
) -> (EnrollmentService, Arc<BiometricStore>) {
    let key = MasterKey::generate().unwrap();
    let store = Arc::new(BiometricStore::new(temp.path().join("biometrics"), key).unwrap());
    let extractor = Arc::new(MockEmbeddingExtractor::new(512));
    if with_template {
        let crop = vec![128u8; 112 * 112 * 3];
        let enrolled = extractor.extract_embedding(&crop, 112, 112).unwrap();
        let template = BiometricTemplate::new(
            UID,
            soos_enrollment_cli::service::MODEL_ID_EMBEDDING.to_string(),
            "1.0.0".to_string(),
            1_700_000_000,
            Zeroizing::new(enrolled.as_slice().to_vec()),
        )
        .unwrap();
        store.enroll(&template).unwrap();
    }
    let detector = Arc::new(MockFaceDetector::new_with_detections(vec![detection()]));
    let pad = Arc::new(MockPadDetector::new_with_result(PadResult::live(pad_score)));
    let pipeline = Arc::new(VisionPipeline::new(detector, pad, extractor, config));
    let camera = Arc::new(MockCameraManager::new(CameraConfig {
        warmup_frames: 0,
        format: PixelFormat::Rgb24,
        ..Default::default()
    }));
    (
        EnrollmentService::new(Arc::clone(&store), camera, pipeline, false),
        store,
    )
}

fn enroll_args() -> EnrollArgs {
    EnrollArgs {
        uid: Some(UID),
        username: None,
        frames: 3,
        yes: true,
        model_id: soos_enrollment_cli::service::MODEL_ID_EMBEDDING.to_string(),
        model_version: "1.0.0".to_string(),
    }
}

fn verify_args() -> VerifyArgs {
    VerifyArgs {
        uid: Some(UID),
        username: None,
    }
}

/// ETH10: no daemon configuration file means the built-in defaults soos-daemon also runs with.
#[test]
fn test_eth_missing_config_applies_the_builtin_defaults() {
    let tmp = TempDir::new().unwrap();
    let applied = read_enrollment_thresholds(&tmp.path().join("absent.toml")).unwrap();
    assert_eq!(applied.thresholds, ThresholdConfig::default());
    assert_eq!(applied.source, ThresholdSource::BuiltInDefaults);
}

/// ETH11: a file without `[pipeline.thresholds]` applies the defaults and says so.
#[test]
fn test_eth_config_without_section_applies_the_defaults() {
    let tmp = TempDir::new().unwrap();
    let cfg = write_config(tmp.path(), "[pipeline]\ncamera_device = \"/dev/video0\"\n");
    let applied = read_enrollment_thresholds(&cfg).unwrap();
    assert_eq!(applied.thresholds, ThresholdConfig::default());
    match &applied.source {
        ThresholdSource::DaemonConfigDefaults(shown) => {
            assert!(shown.contains("daemon.toml"), "{shown}");
        }
        other => panic!("expected DaemonConfigDefaults, got {other:?}"),
    }
}

/// ETH12: the operator thresholds of `daemon.toml` are the ones applied.
#[test]
fn test_eth_config_thresholds_are_applied() {
    let tmp = TempDir::new().unwrap();
    let cfg = write_config(
        tmp.path(),
        "[pipeline.thresholds]\nmatch_threshold = 0.62\npad_threshold = 0.95\n",
    );
    let applied = read_enrollment_thresholds(&cfg).unwrap();
    assert_eq!(applied.thresholds.match_threshold(), 0.62);
    assert_eq!(applied.thresholds.pad_threshold(), 0.95);
    match &applied.source {
        ThresholdSource::DaemonConfig(shown) => assert!(shown.contains("daemon.toml"), "{shown}"),
        other => panic!("expected DaemonConfig, got {other:?}"),
    }
    let text = applied.source.to_string();
    assert!(text.contains("[pipeline.thresholds]"), "{text}");
}

/// ETH13: a present file whose thresholds cannot be applied is refused (fail closed), like
/// soos-daemon refuses to start with it; the default is never substituted.
#[test]
fn test_eth_invalid_config_fails_closed() {
    let tmp = TempDir::new().unwrap();
    for body in [
        "[pipeline.thresholds]\npad_threshold = 0.2\n",
        "[pipeline.thresholds]\nmatch_threshold = 2.0\n",
        "[pipeline.thresholds]\npad_threshold = \"strict\"\n",
        "[pipeline]\nthresholds = true\n",
        "pipeline = 1\n",
        "[pipeline\n",
    ] {
        let cfg = write_config(tmp.path(), body);
        match read_enrollment_thresholds(&cfg) {
            Err(EnrollmentCliError::InvalidDaemonThresholds(msg)) => {
                assert!(msg.contains("daemon.toml"), "{body:?}: {msg}");
            }
            other => panic!("{body:?} must fail closed, got {other:?}"),
        }
    }
    // A directory in place of the file cannot be read: refused too.
    let dir = tmp.path().join("dir.toml");
    std::fs::create_dir(&dir).unwrap();
    assert!(matches!(
        read_enrollment_thresholds(&dir),
        Err(EnrollmentCliError::InvalidDaemonThresholds(_))
    ));
}

/// ETH14: the pipeline configuration carries the applied thresholds and the shared defaults
/// for everything else.
#[test]
fn test_eth_pipeline_config_carries_the_thresholds() {
    let thresholds = ThresholdConfig::builder()
        .match_threshold(0.62)
        .pad_threshold(0.95)
        .build_with_security_floor()
        .unwrap();
    let config = enrollment_pipeline_config(&thresholds);
    let defaults = VisionPipelineConfig::default();
    assert_eq!(config.match_threshold, 0.62);
    assert_eq!(config.pad_threshold, 0.95);
    assert_eq!(config.ir_pad_threshold, defaults.ir_pad_threshold);
    assert_eq!(config.min_face_confidence, defaults.min_face_confidence);
    assert_eq!(config.min_face_width_px, defaults.min_face_width_px);

    // The defaults coincide: without an override nothing changes.
    let default_config = enrollment_pipeline_config(&ThresholdConfig::default());
    assert_eq!(default_config.match_threshold, defaults.match_threshold);
    assert_eq!(default_config.pad_threshold, defaults.pad_threshold);
}

/// ETH15 (issue regression test): `pad_threshold = 0.95` in `daemon.toml` and a PAD score of
/// 0.9 make `enroll` fail with the PAD error and store nothing.
#[test]
fn test_eth_enroll_honours_the_configured_pad_threshold() {
    let tmp = TempDir::new().unwrap();
    let cfg = write_config(tmp.path(), "[pipeline.thresholds]\npad_threshold = 0.95\n");
    let applied = read_enrollment_thresholds(&cfg).unwrap();
    let (strict, store) = service(
        &tmp,
        0.9,
        enrollment_pipeline_config(&applied.thresholds),
        false,
    );
    match strict.enroll(&enroll_args(), |_| true) {
        Err(EnrollmentCliError::Vision(VisionError::PadFailed { threshold, .. })) => {
            assert_eq!(threshold, 0.95);
        }
        other => panic!("enroll must fail on the configured PAD threshold, got {other:?}"),
    }
    assert!(!store.exists(UID).unwrap(), "nothing is stored");

    // Control: the same score passes under the defaults.
    let tmp2 = TempDir::new().unwrap();
    let (default_service, default_store) = service(
        &tmp2,
        0.9,
        enrollment_pipeline_config(&ThresholdConfig::default()),
        false,
    );
    default_service.enroll(&enroll_args(), |_| true).unwrap();
    assert!(default_store.exists(UID).unwrap());
}

/// ETH16 (issue regression test): the same configuration makes `verify` report `SPOOF` with
/// the configured threshold and deny.
#[test]
fn test_eth_verify_honours_the_configured_pad_threshold() {
    let tmp = TempDir::new().unwrap();
    let cfg = write_config(tmp.path(), "[pipeline.thresholds]\npad_threshold = 0.95\n");
    let applied = read_enrollment_thresholds(&cfg).unwrap();
    let (svc, _) = service(
        &tmp,
        0.9,
        enrollment_pipeline_config(&applied.thresholds),
        true,
    );
    let report = svc.verify(&verify_args()).unwrap();
    assert_eq!(report.verdict, Verdict::Deny);
    assert!(
        report.pad_result.starts_with("SPOOF"),
        "{}",
        report.pad_result
    );
    assert_eq!(report.pad_threshold, Some(0.95));
}

/// ETH17: `verify` compares against the configured match threshold, not the default.
#[test]
fn test_eth_verify_uses_the_configured_match_threshold() {
    let tmp = TempDir::new().unwrap();
    let cfg = write_config(
        tmp.path(),
        "[pipeline.thresholds]\nmatch_threshold = 0.77\n",
    );
    let applied = read_enrollment_thresholds(&cfg).unwrap();
    let (svc, _) = service(
        &tmp,
        0.98,
        enrollment_pipeline_config(&applied.thresholds),
        true,
    );
    let report = svc.verify(&verify_args()).unwrap();
    assert_eq!(report.match_threshold, 0.77);
}

/// ETH18 (Q5): the enrollment summary and the verification report carry the applied
/// thresholds and their source.
#[test]
fn test_eth_summary_and_report_name_the_thresholds_and_source() {
    let tmp = TempDir::new().unwrap();
    let cfg = write_config(tmp.path(), "[pipeline.thresholds]\npad_threshold = 0.9\n");
    let applied = read_enrollment_thresholds(&cfg).unwrap();
    let (svc, _) = service(
        &tmp,
        0.98,
        enrollment_pipeline_config(&applied.thresholds),
        false,
    );
    let svc = svc.with_threshold_source(applied.source.clone());

    let mut seen = None;
    let mut args = enroll_args();
    args.yes = false;
    svc.enroll(&args, |summary| {
        seen = Some(summary.clone());
        true
    })
    .unwrap();
    let summary = seen.expect("the summary is shown");
    assert_eq!(summary.pad_threshold, 0.9);
    assert_eq!(
        summary.match_threshold,
        ThresholdConfig::DEFAULT_MATCH_THRESHOLD
    );
    assert_eq!(summary.threshold_source, applied.source);

    let report = svc.verify(&verify_args()).unwrap();
    assert_eq!(report.threshold_source, applied.source);

    // A service built by a caller says so.
    let tmp2 = TempDir::new().unwrap();
    let (plain, _) = service(&tmp2, 0.98, VisionPipelineConfig::default(), true);
    assert_eq!(
        plain.verify(&verify_args()).unwrap().threshold_source,
        ThresholdSource::Caller
    );
}

/// ETH19: the production builder fails closed on invalid thresholds before the key, the
/// store, the models or the camera are touched (the key path given here does not exist and
/// is never created).
#[test]
fn test_eth_full_service_refuses_invalid_thresholds_before_the_key() {
    let tmp = TempDir::new().unwrap();
    let cfg = write_config(
        tmp.path(),
        "[pipeline]\ncamera_device = \"/dev/null\"\n[pipeline.thresholds]\npad_threshold = 0.3\n",
    );
    let cli = Cli {
        biometrics_dir: Some(PathBuf::from("/var/lib/soos/eth19-absent/biometrics")),
        key_file: Some(PathBuf::from("/var/lib/soos/eth19-absent/master.key")),
        models_dir: Some(PathBuf::from("/var/lib/soos/eth19-absent/models")),
        camera_device: None,
        mock: false,
        command: Commands::Verify(verify_args()),
    };
    let mut calls = 0;
    let result = build_full_service_with_notes(&cli, &cfg, &mut |_| calls += 1);
    match result {
        Err(EnrollmentCliError::InvalidDaemonThresholds(msg)) => {
            assert!(msg.contains("pad_threshold"), "{msg}");
        }
        Err(other) => panic!("expected InvalidDaemonThresholds, got {other:?}"),
        Ok(_) => panic!("expected InvalidDaemonThresholds, got a service"),
    }
    assert_eq!(
        calls, 1,
        "the camera notes of the same read are still reported"
    );
    assert!(!Path::new("/var/lib/soos/eth19-absent").exists());
}

/// ETH20: the production sources build every pipeline from the applied thresholds, never
/// from `VisionPipelineConfig::default()`, and the false "exactly the authentication
/// thresholds" claim is gone.
#[test]
fn test_eth_service_sources_apply_the_thresholds() {
    let service = include_str!("../src/service.rs");
    assert!(
        !service.contains("VisionPipelineConfig::default()"),
        "service.rs must build the pipeline from the applied thresholds"
    );
    assert!(!service.contains("exactly the authentication thresholds"));
    let body = &service[service
        .find("pub fn build_full_service_with_notes(")
        .unwrap()..];
    let body = &body[..body.find("\n}\n").unwrap()];
    assert!(body.contains("enrollment_pipeline_config("), "{body}");
    assert!(body.contains(".with_threshold_source("), "{body}");

    let main = include_str!("../src/main.rs");
    assert!(
        main.matches("threshold_source").count() >= 2,
        "enroll and verify print the threshold source"
    );
}
