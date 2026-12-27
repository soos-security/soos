//! Contract tests of the colour-only rule in `soos-enroll` (matrix CCO13, CCO15, ADR 2026-12-26
//! "Colour Cameras Only Until Infrared Is Proven"): the camera it opens, what it says when none can
//! be used, frames without colour, and the mark written in new templates.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses assertions and unwrap"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;

use clap::Parser;
use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey};
use soos_camera_v4l::{
    CameraConfig, CameraDeviceInfo, CameraEnumerator, CameraRefusal, MockCameraManager,
    PixelFormat, SensorPreference,
};
use soos_enrollment_cli::args::{Cli, Commands, EnrollArgs, ImportArgs, VerifyArgs};
use soos_enrollment_cli::service::{
    format_colour_camera_notes, resolve_camera_device_from_config_reported, CameraDeviceChoice,
    EnrollmentService,
};
use soos_enrollment_cli::EnrollmentCliError;
use soos_inference_ort::{MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_protocol::Verdict;
use soos_vision::{VisionError, VisionPipeline, VisionPipelineConfig};

struct Machine(bool);

impl CameraEnumerator for Machine {
    fn capture_devices(&self) -> Vec<CameraDeviceInfo> {
        let mut out = vec![CameraDeviceInfo {
            path: PathBuf::from("/dev/video2"),
            card_name: "Integrated Camera: Integrated I".to_string(),
            supported_formats: vec![PixelFormat::Grey],
        }];
        if self.0 {
            out.push(CameraDeviceInfo {
                path: PathBuf::from("/dev/video0"),
                card_name: "Integrated Camera: Integrated C".to_string(),
                supported_formats: vec![PixelFormat::Yuyv],
            });
        }
        out
    }

    fn by_id_aliases(&self) -> Vec<(PathBuf, PathBuf)> {
        Vec::new()
    }
}

fn choose(cli: Option<&str>, body: &str, colour: bool) -> CameraDeviceChoice {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    std::fs::write(&path, body).unwrap();
    resolve_camera_device_from_config_reported(
        cli.map(PathBuf::from),
        Some(&path),
        &Machine(colour),
    )
}

/// CCO13: same camera as the daemon, infrared settings reported once, and the refusal named.
#[test]
fn test_cco13_enrolment_uses_the_colour_camera_or_says_why_not() {
    let plain = choose(None, "", true);
    assert_eq!(plain.path, Path::new("/dev/video0"));
    assert_eq!(plain.sensor_preference, SensorPreference::RgbOnly);
    assert_eq!(plain.refusal, None);
    assert!(plain.notes.is_empty(), "{:?}", plain.notes);

    let asked = choose(
        None,
        "[pipeline]\nsensor_preference = \"prefer_ir\"\n",
        true,
    );
    assert_eq!(asked.path, Path::new("/dev/video0"));
    assert_eq!(asked.sensor_preference, SensorPreference::RgbOnly);
    assert_eq!(asked.notes.len(), 1, "{:?}", asked.notes);
    assert!(asked.notes[0].contains("infrared"));

    assert_eq!(
        choose(None, "", false).refusal,
        Some(CameraRefusal::NoColourCamera)
    );
    for choice in [
        choose(Some("/dev/video2"), "", true),
        choose(None, "[pipeline]\ncamera_device = \"/dev/video2\"\n", true),
    ] {
        assert_eq!(choice.path, Path::new("/dev/video2"));
        assert!(matches!(
            choice.refusal,
            Some(CameraRefusal::ExplicitNotColour { .. })
        ));
    }
    let text = EnrollmentCliError::NoColourCamera(CameraRefusal::NoColourCamera).to_string();
    assert!(
        text.contains("infrared cameras are not used for face unlock"),
        "{text}"
    );
}

fn service(dir: &TempDir, format: PixelFormat) -> (EnrollmentService, Arc<BiometricStore>) {
    let store = Arc::new(
        BiometricStore::new(
            dir.path().join("biometrics"),
            MasterKey::generate().unwrap(),
        )
        .unwrap(),
    );
    let camera = Arc::new(MockCameraManager::new(CameraConfig {
        warmup_frames: 0,
        format,
        ..CameraConfig::default()
    }));
    let pipeline = Arc::new(VisionPipeline::new(
        Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95)),
        Arc::new(MockPadDetector::new_live()),
        Arc::new(MockEmbeddingExtractor::new(128)),
        VisionPipelineConfig::default(),
    ));
    (
        EnrollmentService::new(Arc::clone(&store), camera, pipeline, false),
        store,
    )
}

fn enroll_args(uid: u32) -> EnrollArgs {
    let cli = Cli::try_parse_from([
        "soos-enroll",
        "enroll",
        "--uid",
        &uid.to_string(),
        "--frames",
        "2",
        "--yes",
    ])
    .unwrap();
    let Commands::Enroll(args) = cli.command else {
        panic!("expected the enroll subcommand");
    };
    args
}

/// CCO13: a face without colour is never enrolled, and the error says so instead of calling it an
/// attack; `verify` reports it as a refusal.
#[test]
fn test_cco13_a_face_without_colour_is_never_enrolled() {
    let dir = tempfile::tempdir().unwrap();
    let (service, store) = service(&dir, PixelFormat::Grey);
    let err = service.enroll(&enroll_args(3000), |_| true).unwrap_err();
    assert!(
        matches!(err, EnrollmentCliError::Vision(VisionError::NoColour)),
        "{err:?}"
    );
    assert!(!store.exists(3000).unwrap());

    store.enroll(&stored_template(3001)).unwrap();
    let report = service
        .verify(&VerifyArgs {
            uid: Some(3001),
            username: None,
        })
        .unwrap();
    assert_eq!(report.verdict, Verdict::Deny);
    assert_eq!(report.pad_result, "NO_COLOUR");
    assert_eq!(report.pad_score, None);
}

fn stored_template(uid: u32) -> BiometricTemplate {
    BiometricTemplate::new(
        uid,
        soos_enrollment_cli::service::MODEL_ID_EMBEDDING.to_string(),
        soos_enrollment_cli::service::EMBEDDING_MODEL_VERSION.to_string(),
        1_700_000_000,
        zeroize::Zeroizing::new(vec![0.5; 128]),
    )
    .unwrap()
}

fn import_args(uid: u32, file: PathBuf) -> ImportArgs {
    let file = file.to_str().unwrap().to_string();
    let cli = Cli::try_parse_from([
        "soos-enroll",
        "import",
        "--uid",
        &uid.to_string(),
        "--file",
        &file,
    ])
    .unwrap();
    let Commands::Import(cmd) = cli.command else {
        panic!("expected the import subcommand");
    };
    cmd.args
}

/// CCO15: a new enrolment and the app's import are marked as made in colour; a file of unknown
/// origin is not; a template file keeps its own mark.
#[test]
fn test_cco15_new_templates_are_marked() {
    let dir = tempfile::tempdir().unwrap();
    let (service, store) = service(&dir, PixelFormat::Rgb24);
    let marked = |uid| store.get(uid).unwrap().unwrap().colour_camera;

    service.enroll(&enroll_args(3100), |_| true).unwrap();
    assert!(marked(3100));

    let json = serde_json::to_vec(&vec![0.5f32; 128]).unwrap();
    service
        .import_with_overwrite_from_reader(
            &import_args(3101, PathBuf::from("-")),
            true,
            json.as_slice(),
        )
        .unwrap();
    assert!(marked(3101), "the app only sends faces seen in colour");

    let file = dir.path().join("face.json");
    std::fs::write(&file, &json).unwrap();
    service.import(&import_args(3102, file)).unwrap();
    assert!(!marked(3102));

    let file = dir.path().join("face.cbor");
    let bytes = stored_template(3103)
        .with_colour_camera(true)
        .to_cbor()
        .unwrap();
    std::fs::write(&file, &*bytes).unwrap();
    service.import(&import_args(3103, file)).unwrap();
    assert!(marked(3103));
}

/// CCO15: `soos-enroll list` advises a new enrolment, one line per template without the mark.
#[test]
fn test_cco15_list_advises_a_new_enrolment() {
    assert!(format_colour_camera_notes(&[]).is_empty());
    let lines = format_colour_camera_notes(&[1000, 1002]);
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("[INFO] UID 1000:"), "{}", lines[0]);
    assert!(lines[1].contains("soos-enroll enroll"), "{}", lines[1]);
    assert!(lines[1].contains("1002"));
}
