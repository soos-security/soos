#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::float_cmp,
    clippy::cast_precision_loss,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

//! Contract tests for `soos-enroll presence calibrate-distance` (GitHub #766, matrix
//! PCAL1-PCAL12).
//!
//! The helper measures the owner's face ratio (smaller face-box side divided by the frame
//! width, the quantity of the presence face distance gate of GitHub #685) over several
//! frames at the usual seat and suggests a `[presence] min_face_ratio` below it. It never
//! writes `daemon.toml`, never logs a face size, and reports only the suggestion, the frame
//! counts and whether the shipped default would refuse the owner at that seat.

use std::sync::Arc;

use clap::Parser;
use tempfile::TempDir;

use soos_biometric_store::{BiometricStore, MasterKey};
use soos_camera_v4l::{CameraConfig, MockCameraManager};
use soos_enrollment_cli::args::{
    CalibrateDistanceArgs, Cli, Commands, OutputFormat, PresenceSubcommand,
};
use soos_enrollment_cli::distance_calibration::{
    format_distance_calibration_json, frame_face_ratio, suggest_min_face_ratio, CALIBRATION_MARGIN,
    CALIBRATION_MIN_FACE_RATIO_CEILING, CALIBRATION_MIN_FACE_RATIO_FLOOR,
    DAEMON_DEFAULT_MIN_FACE_RATIO, DEFAULT_CALIBRATION_FRAMES, MAX_CALIBRATION_FRAMES,
    MIN_CALIBRATION_FRAMES, MIN_CALIBRATION_USABLE_FRAMES,
};
use soos_enrollment_cli::error::EnrollmentCliError;
use soos_enrollment_cli::service::EnrollmentService;
use soos_inference_ort::{
    BoundingBox, FaceDetection, MockEmbeddingExtractor, MockFaceDetector, MockPadDetector,
};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

const FRAME_WIDTH: u32 = 640;

fn detection(side_w: f32, side_h: f32, score: f32) -> FaceDetection {
    FaceDetection::new(
        BoundingBox::new(100.0, 50.0, 100.0 + side_w, 50.0 + side_h),
        score,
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

fn calibrate_args(frames: u32) -> CalibrateDistanceArgs {
    CalibrateDistanceArgs {
        frames,
        format: OutputFormat::Table,
    }
}

// PCAL1: the bounds mirror the daemon's `[presence] min_face_ratio` validation and the
// margin leaves room below the measured seat.
#[test]
fn test_pcal1_constants_mirror_the_daemon_gate() {
    assert_eq!(CALIBRATION_MIN_FACE_RATIO_FLOOR, 0.05);
    assert_eq!(CALIBRATION_MIN_FACE_RATIO_CEILING, 0.6);
    assert_eq!(DAEMON_DEFAULT_MIN_FACE_RATIO, 0.10);
    const {
        assert!(CALIBRATION_MARGIN > 0.0 && CALIBRATION_MARGIN < 1.0);
        assert!(MIN_CALIBRATION_USABLE_FRAMES >= 3);
        assert!(MIN_CALIBRATION_FRAMES as usize >= MIN_CALIBRATION_USABLE_FRAMES);
        assert!(MIN_CALIBRATION_FRAMES <= DEFAULT_CALIBRATION_FRAMES);
        assert!(DEFAULT_CALIBRATION_FRAMES <= MAX_CALIBRATION_FRAMES);
        // The capture loop must stay short and bounded.
        assert!(MAX_CALIBRATION_FRAMES <= 120);
    }
}

// PCAL2: the suggestion is the median seat ratio times the margin, rounded down to 0.01.
#[test]
fn test_pcal2_suggestion_is_the_floored_median_times_the_margin() {
    let ratios = vec![0.20_f32; 10];
    let cal = suggest_min_face_ratio(&ratios, 10).unwrap();
    let expected = (0.20 * CALIBRATION_MARGIN * 100.0).floor() / 100.0;
    assert!((cal.suggested_min_face_ratio - expected).abs() < 1e-6);
    assert!(
        cal.suggested_min_face_ratio < 0.20,
        "the suggestion stays below the seat"
    );
    assert_eq!(cal.usable_frames, 10);
    assert_eq!(cal.evaluated_frames, 10);
}

// PCAL3: outliers (a frame leaning in, a frame turned away) do not move the median.
#[test]
fn test_pcal3_median_resists_outliers() {
    let mut ratios = vec![0.20_f32; 7];
    ratios.extend([0.9, 0.06, 0.06]);
    let cal = suggest_min_face_ratio(&ratios, 12).unwrap();
    let expected = (0.20 * CALIBRATION_MARGIN * 100.0).floor() / 100.0;
    assert!((cal.suggested_min_face_ratio - expected).abs() < 1e-6);
    assert_eq!(cal.usable_frames, 10);
    assert_eq!(cal.evaluated_frames, 12);
}

// PCAL4: too few usable frames is an error, never a guess.
#[test]
fn test_pcal4_too_few_usable_frames_fail_closed() {
    let ratios = vec![0.2_f32; MIN_CALIBRATION_USABLE_FRAMES - 1];
    match suggest_min_face_ratio(&ratios, 15) {
        Err(EnrollmentCliError::CalibrationInsufficientFrames { evaluated, usable }) => {
            assert_eq!(evaluated, 15);
            assert_eq!(usable, MIN_CALIBRATION_USABLE_FRAMES - 1);
        }
        other => panic!("expected CalibrationInsufficientFrames, got {other:?}"),
    }
    assert!(matches!(
        suggest_min_face_ratio(&[], 0),
        Err(EnrollmentCliError::CalibrationInsufficientFrames {
            evaluated: 0,
            usable: 0
        })
    ));
}

// PCAL5: non-finite, zero and negative ratios are never usable samples.
#[test]
fn test_pcal5_invalid_ratios_are_not_samples() {
    let mut ratios = vec![f32::NAN, f32::INFINITY, -0.2, 0.0, f32::NEG_INFINITY];
    ratios.extend([0.3_f32; 4]);
    assert!(matches!(
        suggest_min_face_ratio(&ratios, 9),
        Err(EnrollmentCliError::CalibrationInsufficientFrames { usable: 4, .. })
    ));
    ratios.push(0.3);
    let cal = suggest_min_face_ratio(&ratios, 10).unwrap();
    assert_eq!(cal.usable_frames, 5);
    assert!(cal.suggested_min_face_ratio.is_finite());
}

// PCAL6: a seat so far that the suggestion would fall below the smallest enabled value is
// refused (move closer), never answered with "disable the gate"; a very close seat is capped.
#[test]
fn test_pcal6_out_of_range_seats() {
    let far = vec![0.06_f32; 8];
    assert!(matches!(
        suggest_min_face_ratio(&far, 8),
        Err(EnrollmentCliError::CalibrationFaceTooFar)
    ));
    let close = vec![0.95_f32; 8];
    let cal = suggest_min_face_ratio(&close, 8).unwrap();
    assert_eq!(
        cal.suggested_min_face_ratio,
        CALIBRATION_MIN_FACE_RATIO_CEILING
    );
}

// PCAL7: every suggestion is a value the daemon accepts and is not above the median seat.
#[test]
fn test_pcal7_every_suggestion_is_valid_and_below_the_seat() {
    for step in 1..=200 {
        let seat = step as f32 * 0.005;
        let ratios = vec![seat; MIN_CALIBRATION_USABLE_FRAMES];
        match suggest_min_face_ratio(&ratios, ratios.len()) {
            Ok(cal) => {
                let s = cal.suggested_min_face_ratio;
                assert!(
                    (CALIBRATION_MIN_FACE_RATIO_FLOOR..=CALIBRATION_MIN_FACE_RATIO_CEILING)
                        .contains(&s),
                    "suggestion {s} for seat {seat} out of the daemon range"
                );
                assert!(s <= seat, "suggestion {s} above seat {seat}");
                assert_eq!(s, (s * 100.0).round() / 100.0, "two decimals at most");
            }
            Err(EnrollmentCliError::CalibrationFaceTooFar) => {
                assert!(seat * CALIBRATION_MARGIN < CALIBRATION_MIN_FACE_RATIO_FLOOR + 0.01);
            }
            Err(e) => panic!("unexpected error {e:?} for seat {seat}"),
        }
    }
}

// PCAL8: the report says whether the shipped default would refuse the owner at that seat.
#[test]
fn test_pcal8_default_rejects_seat_flag() {
    let near = suggest_min_face_ratio(&[0.25_f32; 6], 6).unwrap();
    assert!(!near.default_rejects_seat);
    let back = suggest_min_face_ratio(&[0.08_f32; 6], 6).unwrap();
    assert!(back.default_rejects_seat);
}

// PCAL9: a frame is a sample only with exactly one face at or above the confidence floor.
#[test]
fn test_pcal9_frame_face_ratio_requires_one_confident_face() {
    assert_eq!(frame_face_ratio(&[], FRAME_WIDTH, 0.5), None);
    let one = detection(128.0, 160.0, 0.9);
    let ratio = frame_face_ratio(std::slice::from_ref(&one), FRAME_WIDTH, 0.5).unwrap();
    assert!((ratio - 0.2).abs() < 1e-6, "smaller side over frame width");
    assert_eq!(
        frame_face_ratio(&[one.clone(), one.clone()], FRAME_WIDTH, 0.5),
        None,
        "two faces are ambiguous"
    );
    assert_eq!(
        frame_face_ratio(&[detection(128.0, 160.0, 0.3)], FRAME_WIDTH, 0.5),
        None
    );
    assert_eq!(
        frame_face_ratio(&[detection(128.0, 160.0, f32::NAN)], FRAME_WIDTH, 0.5),
        None
    );
    assert_eq!(frame_face_ratio(&[one], 0, 0.5), None);
}

// PCAL10: the service measures distinct camera frames through the loaded detector.
#[test]
fn test_pcal10_service_measures_the_seat() {
    let temp = TempDir::new().unwrap();
    let detector = Arc::new(MockFaceDetector::new_with_detections(vec![detection(
        128.0, 160.0, 0.95,
    )]));
    let service = service_with(&temp, detector, false);
    let cal = service
        .calibrate_distance(&calibrate_args(MIN_CALIBRATION_FRAMES))
        .unwrap();
    assert_eq!(cal.evaluated_frames, MIN_CALIBRATION_FRAMES as usize);
    assert_eq!(cal.usable_frames, MIN_CALIBRATION_FRAMES as usize);
    let expected = (0.20 * CALIBRATION_MARGIN * 100.0).floor() / 100.0;
    assert!((cal.suggested_min_face_ratio - expected).abs() < 1e-6);
}

// PCAL11: no face, a detector failure, a bad frame count, a missing pipeline or a missing
// root privilege are errors, never a suggestion.
#[test]
fn test_pcal11_service_fails_closed() {
    let temp = TempDir::new().unwrap();
    let empty = service_with(&temp, Arc::new(MockFaceDetector::new_empty()), false);
    assert!(matches!(
        empty.calibrate_distance(&calibrate_args(MIN_CALIBRATION_FRAMES)),
        Err(EnrollmentCliError::CalibrationInsufficientFrames { usable: 0, .. })
    ));

    let failing = Arc::new(MockFaceDetector::new_with_detections(vec![detection(
        128.0, 160.0, 0.95,
    )]));
    failing.set_fail_next(true);
    let temp2 = TempDir::new().unwrap();
    let svc = service_with(&temp2, failing, false);
    assert!(
        svc.calibrate_distance(&calibrate_args(MIN_CALIBRATION_FRAMES))
            .is_err(),
        "a detector failure must not be read as a missing face"
    );

    let temp3 = TempDir::new().unwrap();
    let ok = service_with(
        &temp3,
        Arc::new(MockFaceDetector::new_with_detections(vec![detection(
            128.0, 160.0, 0.95,
        )])),
        false,
    );
    for frames in [0, MIN_CALIBRATION_FRAMES - 1, MAX_CALIBRATION_FRAMES + 1] {
        assert!(matches!(
            ok.calibrate_distance(&calibrate_args(frames)),
            Err(EnrollmentCliError::InvalidCalibrationFrames)
        ));
    }

    let key = MasterKey::generate().unwrap();
    let store = Arc::new(BiometricStore::new(temp3.path().join("store-only"), key).unwrap());
    let store_only = EnrollmentService::new_store_only(store, false);
    assert!(matches!(
        store_only.calibrate_distance(&calibrate_args(MIN_CALIBRATION_FRAMES)),
        Err(EnrollmentCliError::PipelineNotInitialized)
    ));

    if !nix::unistd::geteuid().is_root() {
        let temp4 = TempDir::new().unwrap();
        let rooted = service_with(&temp4, Arc::new(MockFaceDetector::new_empty()), true);
        assert!(matches!(
            rooted.calibrate_distance(&calibrate_args(MIN_CALIBRATION_FRAMES)),
            Err(EnrollmentCliError::RootRequired)
        ));
    }
}

// PCAL12: the command line is bounded and the JSON report carries no measured size.
#[test]
fn test_pcal12_cli_bounds_and_value_free_report() {
    let cli = Cli::try_parse_from(["soos-enroll", "presence", "calibrate-distance"]).unwrap();
    match cli.command {
        Commands::Presence(cmd) => match cmd.command {
            PresenceSubcommand::CalibrateDistance(args) => {
                assert_eq!(args.frames, DEFAULT_CALIBRATION_FRAMES);
                assert_eq!(args.format, OutputFormat::Table);
            }
            other => panic!("unexpected subcommand {other:?}"),
        },
        other => panic!("unexpected command {other:?}"),
    }
    for bad in [
        (MIN_CALIBRATION_FRAMES - 1).to_string(),
        (MAX_CALIBRATION_FRAMES + 1).to_string(),
    ] {
        assert!(
            Cli::try_parse_from([
                "soos-enroll",
                "presence",
                "calibrate-distance",
                "--frames",
                &bad
            ])
            .is_err(),
            "--frames {bad} must be refused"
        );
    }
    assert!(Cli::try_parse_from([
        "soos-enroll",
        "presence",
        "calibrate-distance",
        "--frames",
        "20",
        "--format",
        "json"
    ])
    .is_ok());

    let cal = suggest_min_face_ratio(&[0.2_f32; 6], 7).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&format_distance_calibration_json(&cal)).unwrap();
    let obj = json.as_object().unwrap();
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "default_rejects_seat",
            "evaluated_frames",
            "suggested_min_face_ratio",
            "usable_frames"
        ]
    );
    assert_eq!(obj["usable_frames"], 6);
    assert_eq!(obj["evaluated_frames"], 7);
    assert_eq!(obj["default_rejects_seat"], false);
    let s = obj["suggested_min_face_ratio"].as_f64().unwrap();
    assert!((s - 0.15).abs() < 1e-6, "two-decimal suggestion, got {s}");

    // The refusal of a far seat names no measured value.
    let msg = EnrollmentCliError::CalibrationFaceTooFar.to_string();
    assert!(!msg.contains("0.0") && !msg.contains("0.1"), "{msg}");
}
