#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::float_cmp,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

//! Contract tests for `soos-enroll presence calibrate-attention` (GitHub #686, matrix
//! PACAL8-PACAL12).
//!
//! The helper records the owner's 5-point head pose over several camera frames while they look
//! at the screen and prints a suggested `[presence] attention*` window. It never writes
//! `daemon.toml` and reports only the window and the frame counts, never a per-frame pose.

use std::sync::Arc;

use clap::Parser;
use tempfile::TempDir;

use soos_biometric_store::{BiometricStore, MasterKey};
use soos_camera_v4l::{CameraConfig, MockCameraManager};
use soos_enrollment_cli::args::{
    CalibrateAttentionArgs, Cli, Commands, OutputFormat, PresenceSubcommand,
};
use soos_enrollment_cli::attention_calibration::{
    format_attention_calibration_json, format_attention_window_toml, frame_head_pose,
    AttentionWindowCalibration, DEFAULT_ATTENTION_CALIBRATION_FRAMES,
};
use soos_enrollment_cli::distance_calibration::{MAX_CALIBRATION_FRAMES, MIN_CALIBRATION_FRAMES};
use soos_enrollment_cli::error::EnrollmentCliError;
use soos_enrollment_cli::service::EnrollmentService;
use soos_inference_ort::landmarks::{FaceLandmarks, Point2f};
use soos_inference_ort::{
    BoundingBox, FaceDetection, MockEmbeddingExtractor, MockFaceDetector, MockPadDetector,
};
use soos_policy::{suggest_attention_window, AttentionCalibrationError, AttentionPose};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

/// A face whose 5 keypoints give the head pose `yaw` (degrees, nose shifted sideways) and
/// pitch 0 through `soos_vision::estimate_head_pose`.
fn face(yaw_deg: f32, score: f32) -> FaceDetection {
    // Pick yaws whose nose offset is exact in f32 (for example 9 degrees: 4 px).
    // Half the eye distance is 20 px; the estimator maps a nose offset of 20 px to 45 degrees.
    let nose_x = 150.0 + yaw_deg / 45.0 * 20.0;
    FaceDetection::with_landmarks(
        BoundingBox::new(100.0, 50.0, 228.0, 210.0),
        score,
        FaceLandmarks::new(
            Point2f::new(130.0, 90.0),
            Point2f::new(170.0, 90.0),
            Point2f::new(nose_x, 110.0),
            Point2f::new(135.0, 130.0),
            Point2f::new(165.0, 130.0),
        ),
    )
}

fn service_with(
    temp: &TempDir,
    detector: Arc<MockFaceDetector>,
    require_root: bool,
) -> EnrollmentService {
    let key = MasterKey::generate().unwrap();
    let store = Arc::new(BiometricStore::new(temp.path().join("biometrics"), key).unwrap());
    let pipeline = Arc::new(VisionPipeline::new(
        detector,
        Arc::new(MockPadDetector::new_live()),
        Arc::new(MockEmbeddingExtractor::new(512)),
        VisionPipelineConfig::default(),
    ));
    let camera = Arc::new(MockCameraManager::new(CameraConfig {
        warmup_frames: 0,
        ..Default::default()
    }));
    EnrollmentService::new(store, camera, pipeline, require_root)
}

fn calibrate_args(frames: u32) -> CalibrateAttentionArgs {
    CalibrateAttentionArgs {
        frames,
        format: OutputFormat::Table,
    }
}

// PACAL8: a frame is a sample only with exactly one confident face that carries keypoints;
// its pose is the 5-point estimator's.
#[test]
fn test_pacal8_frame_head_pose_requires_one_confident_face_with_keypoints() {
    assert_eq!(frame_head_pose(&[], 0.5), None);
    let facing = frame_head_pose(&[face(0.0, 0.9)], 0.5).unwrap();
    assert!(facing.yaw_deg.abs() < 1e-3 && facing.pitch_deg.abs() < 1e-3);
    let turned = frame_head_pose(&[face(30.0, 0.9)], 0.5).unwrap();
    assert!((turned.yaw_deg - 30.0).abs() < 1e-3);
    assert_eq!(
        frame_head_pose(&[face(0.0, 0.9), face(0.0, 0.9)], 0.5),
        None,
        "two faces are ambiguous"
    );
    assert_eq!(frame_head_pose(&[face(0.0, 0.3)], 0.5), None);
    assert_eq!(frame_head_pose(&[face(0.0, f32::NAN)], 0.5), None);
    let without_keypoints = FaceDetection::new(BoundingBox::new(100.0, 50.0, 228.0, 210.0), 0.9);
    assert_eq!(frame_head_pose(&[without_keypoints], 0.5), None);
}

// PACAL9: the service records distinct mock-camera frames through the loaded detector and
// returns the window the pure suggestion gives for those poses.
#[test]
fn test_pacal9_service_suggests_the_window_of_the_recorded_poses() {
    let temp = TempDir::new().unwrap();
    let detector = Arc::new(MockFaceDetector::new_with_detections(vec![face(9.0, 0.95)]));
    let service = service_with(&temp, detector, false);
    let cal = service
        .calibrate_attention(&calibrate_args(MIN_CALIBRATION_FRAMES))
        .unwrap();
    assert_eq!(cal.evaluated_frames, MIN_CALIBRATION_FRAMES as usize);
    assert_eq!(cal.usable_frames(), MIN_CALIBRATION_FRAMES as usize);
    let expected = suggest_attention_window(&vec![
        AttentionPose {
            yaw_deg: 9.0,
            pitch_deg: 0.0
        };
        MIN_CALIBRATION_FRAMES as usize
    ])
    .unwrap();
    assert_eq!(cal.suggestion.window, expected.window);
    assert_eq!(cal.suggestion.window.max_abs_yaw_deg(), 19);
    assert_eq!(cal.suggestion.window.min_pitch_deg(), -10);
    assert_eq!(cal.suggestion.window.max_pitch_deg(), 10);
}

// PACAL10: no face, a head turned away, a detector failure, a bad frame count, a store-only
// service or a missing root privilege are errors, never a suggestion.
#[test]
fn test_pacal10_service_fails_closed() {
    let temp = TempDir::new().unwrap();
    let empty = service_with(&temp, Arc::new(MockFaceDetector::new_empty()), false);
    assert!(matches!(
        empty.calibrate_attention(&calibrate_args(MIN_CALIBRATION_FRAMES)),
        Err(EnrollmentCliError::CalibrationInsufficientFrames { usable: 0, .. })
    ));

    let temp1 = TempDir::new().unwrap();
    let away = service_with(
        &temp1,
        Arc::new(MockFaceDetector::new_with_detections(vec![face(
            60.0, 0.95,
        )])),
        false,
    );
    assert!(matches!(
        away.calibrate_attention(&calibrate_args(MIN_CALIBRATION_FRAMES)),
        Err(EnrollmentCliError::AttentionCalibration(
            AttentionCalibrationError::NotFacingTheScreen
        ))
    ));

    let failing = Arc::new(MockFaceDetector::new_with_detections(vec![face(0.0, 0.95)]));
    failing.set_fail_next(true);
    let temp2 = TempDir::new().unwrap();
    let svc = service_with(&temp2, failing, false);
    assert!(
        svc.calibrate_attention(&calibrate_args(MIN_CALIBRATION_FRAMES))
            .is_err(),
        "a detector failure must not be read as a missing face"
    );

    let temp3 = TempDir::new().unwrap();
    let ok = service_with(
        &temp3,
        Arc::new(MockFaceDetector::new_with_detections(vec![face(0.0, 0.95)])),
        false,
    );
    for frames in [0, MIN_CALIBRATION_FRAMES - 1, MAX_CALIBRATION_FRAMES + 1] {
        assert!(matches!(
            ok.calibrate_attention(&calibrate_args(frames)),
            Err(EnrollmentCliError::InvalidCalibrationFrames)
        ));
    }

    let key = MasterKey::generate().unwrap();
    let store = Arc::new(BiometricStore::new(temp3.path().join("store-only"), key).unwrap());
    let store_only = EnrollmentService::new_store_only(store, false);
    assert!(matches!(
        store_only.calibrate_attention(&calibrate_args(MIN_CALIBRATION_FRAMES)),
        Err(EnrollmentCliError::PipelineNotInitialized)
    ));

    if !nix::unistd::geteuid().is_root() {
        let temp4 = TempDir::new().unwrap();
        let rooted = service_with(&temp4, Arc::new(MockFaceDetector::new_empty()), true);
        assert!(matches!(
            rooted.calibrate_attention(&calibrate_args(MIN_CALIBRATION_FRAMES)),
            Err(EnrollmentCliError::RootRequired)
        ));
    }
}

fn sample_calibration() -> AttentionWindowCalibration {
    let poses = vec![
        AttentionPose {
            yaw_deg: 0.0,
            pitch_deg: 8.0
        };
        6
    ];
    AttentionWindowCalibration {
        suggestion: suggest_attention_window(&poses).unwrap(),
        evaluated_frames: 7,
    }
}

// PACAL11: the command line is bounded; the printed lines are the daemon's keys; the JSON
// report carries the window and the counts only.
#[test]
fn test_pacal11_cli_bounds_and_report() {
    let cli = Cli::try_parse_from(["soos-enroll", "presence", "calibrate-attention"]).unwrap();
    match cli.command {
        Commands::Presence(cmd) => match cmd.command {
            PresenceSubcommand::CalibrateAttention(args) => {
                assert_eq!(args.frames, DEFAULT_ATTENTION_CALIBRATION_FRAMES);
                assert_eq!(args.format, OutputFormat::Table);
            }
            other => panic!("unexpected subcommand {other:?}"),
        },
        other => panic!("unexpected command {other:?}"),
    }
    const {
        assert!(DEFAULT_ATTENTION_CALIBRATION_FRAMES >= MIN_CALIBRATION_FRAMES);
        assert!(DEFAULT_ATTENTION_CALIBRATION_FRAMES <= MAX_CALIBRATION_FRAMES);
    }
    for bad in [
        (MIN_CALIBRATION_FRAMES - 1).to_string(),
        (MAX_CALIBRATION_FRAMES + 1).to_string(),
    ] {
        assert!(
            Cli::try_parse_from([
                "soos-enroll",
                "presence",
                "calibrate-attention",
                "--frames",
                &bad
            ])
            .is_err(),
            "--frames {bad} must be refused"
        );
    }

    let cal = sample_calibration();
    assert_eq!(
        format_attention_window_toml(&cal),
        [
            "[presence]",
            "attention = \"head\"",
            "attention_max_yaw_deg = 10",
            "attention_min_pitch_deg = -2",
            "attention_max_pitch_deg = 18",
        ]
    );
    let json: serde_json::Value =
        serde_json::from_str(&format_attention_calibration_json(&cal)).unwrap();
    let obj = json.as_object().unwrap();
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "attention_max_pitch_deg",
            "attention_max_yaw_deg",
            "attention_min_pitch_deg",
            "evaluated_frames",
            "usable_frames"
        ]
    );
    assert_eq!(obj["attention_max_yaw_deg"], 10);
    assert_eq!(obj["attention_min_pitch_deg"], -2);
    assert_eq!(obj["attention_max_pitch_deg"], 18);
    assert_eq!(obj["usable_frames"], 6);
    assert_eq!(obj["evaluated_frames"], 7);
}

// PACAL12: the suggested lines are valid TOML and their window is a configuration the gate
// accepts (`AttentionConfig::new`, the validation the daemon applies).
#[test]
fn test_pacal12_suggested_lines_parse_as_daemon_presence_keys() {
    let cal = sample_calibration();
    let toml_text = format_attention_window_toml(&cal).join("\n");
    let parsed: toml::Table = toml::from_str(&toml_text).unwrap();
    let presence = parsed["presence"].as_table().unwrap();
    assert_eq!(presence["attention"].as_str(), Some("head"));
    let yaw = u8::try_from(presence["attention_max_yaw_deg"].as_integer().unwrap()).unwrap();
    let min = i8::try_from(presence["attention_min_pitch_deg"].as_integer().unwrap()).unwrap();
    let max = i8::try_from(presence["attention_max_pitch_deg"].as_integer().unwrap()).unwrap();
    assert!(soos_policy::AttentionConfig::new(1000, yaw, min, max).is_ok());
}
