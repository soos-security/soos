//! Contract tests of the colour-only rule in `soos-daemon` (matrix CCO4, CCO11–CCO14, ADR
//! 2026-12-26 "Colour Cameras Only Until Infrared Is Proven"): settings, camera choice, how a
//! picture without colour counts, and the absence lock on a machine whose only camera is refused.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use crate::common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{
    build_worker, fast_presence_config, session, PipelineOptions, ScriptedAccountGuard, MS_NS,
};
use soos_camera_v4l::{
    CameraConfigBuilder, CameraDeviceInfo, CameraEnumerator, CameraManager, CameraRefusal,
    MockCameraManager, PixelFormat, SensorPreference, AUTO_CAMERA_DEVICE,
};
use soos_daemon::config::DaemonConfig;
use soos_daemon::consensus::{run_face_consensus, ConsensusContext, ConsensusRun};
use soos_daemon::inference::{
    InferenceGate, InferencePriority, RequestDeadline, RESPONSE_WRITE_MARGIN_MS,
};
use soos_daemon::pipeline::{
    current_monotonic_nanos, pipeline_camera_refusal, resolve_pipeline_camera, DECISION_BUDGET_MS,
};
use soos_daemon::presence::absence_lock::{AbsenceLockConfig, AbsenceLockMode, MissCause};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::worker::{AbsenceOutcome, CameraRefusedCheck, PresenceTick, SkipReason};
use soos_inference_ort::{MockEmbeddingExtractor, MockFaceDetector, MockPadDetector};
use soos_policy::{ConsensusDecision, FrameClass, ThresholdConfig};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

struct Machine {
    colour: bool,
    infrared: bool,
}

impl CameraEnumerator for Machine {
    fn capture_devices(&self) -> Vec<CameraDeviceInfo> {
        let mut out = Vec::new();
        if self.infrared {
            out.push(CameraDeviceInfo {
                path: PathBuf::from("/dev/video2"),
                card_name: "Integrated Camera: Integrated I".to_string(),
                supported_formats: vec![PixelFormat::Grey],
            });
        }
        if self.colour {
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

const LAPTOP: Machine = Machine {
    colour: true,
    infrared: true,
};
const INFRARED_ONLY: Machine = Machine {
    colour: false,
    infrared: true,
};
const NO_CAMERA: Machine = Machine {
    colour: false,
    infrared: false,
};

fn config(toml: &str) -> DaemonConfig {
    DaemonConfig::from_toml_str(toml).unwrap()
}

/// CCO4: infrared written in the settings is not applied and not fatal; one warning says so.
#[test]
fn test_cco4_infrared_settings_are_ignored_with_one_warning() {
    for value in ["prefer_ir", "ir", "any"] {
        let config = config(&format!("[pipeline]\nsensor_preference = \"{value}\"\n"));
        assert_eq!(
            config.pipeline.camera.sensor_preference,
            SensorPreference::RgbOnly
        );
        assert!(!config.pipeline.vision.allow_monochrome);
        assert_eq!(config.warnings.len(), 1, "{value}: {:?}", config.warnings);
        assert!(config.warnings[0].contains("infrared"), "{value}");
    }
    for quiet in ["", "[pipeline]\nsensor_preference = \"prefer_rgb\"\n"] {
        let config = config(quiet);
        assert_eq!(
            config.pipeline.camera.sensor_preference,
            SensorPreference::RgbOnly
        );
        assert!(config.warnings.is_empty(), "{:?}", config.warnings);
    }
    assert!(!DaemonConfig::default().pipeline.vision.allow_monochrome);
}

/// CCO4: the developer opt-in switches the camera choice and the picture check together, and
/// never silently.
#[test]
fn test_cco4_developer_opt_in_switches_both_barriers() {
    let config = config("[pipeline]\nallow_infrared = true\n");
    let allowed = config.pipeline.camera.sensor_preference.allows_infrared();
    assert_eq!(config.pipeline.vision.allow_monochrome, allowed);
    assert_eq!(config.warnings.len(), 1, "{:?}", config.warnings);
    assert!(config.warnings[0].contains("allow_infrared"));
}

/// CCO12: the daemon takes the colour camera, and nothing at all on an infrared-only machine.
#[test]
fn test_cco12_camera_choice_on_each_machine() {
    for toml in ["", "[pipeline]\nsensor_preference = \"prefer_ir\"\n"] {
        let pipeline = config(toml).pipeline;
        assert_eq!(
            resolve_pipeline_camera(&pipeline, &LAPTOP).device_path,
            PathBuf::from("/dev/video0")
        );
        assert_eq!(
            resolve_pipeline_camera(&pipeline, &INFRARED_ONLY).device_path,
            PathBuf::from(AUTO_CAMERA_DEVICE)
        );
        assert_eq!(pipeline_camera_refusal(&pipeline, &LAPTOP), None);
        assert_eq!(pipeline_camera_refusal(&pipeline, &NO_CAMERA), None);
        assert_eq!(
            pipeline_camera_refusal(&pipeline, &INFRARED_ONLY),
            Some(CameraRefusal::NoColourCamera)
        );
    }
    let explicit = config("[pipeline]\ncamera_device = \"/dev/video2\"\n").pipeline;
    assert_eq!(
        resolve_pipeline_camera(&explicit, &LAPTOP).device_path,
        PathBuf::from("/dev/video2"),
        "an explicit device is refused later, never replaced"
    );
    assert!(matches!(
        pipeline_camera_refusal(&explicit, &LAPTOP),
        Some(CameraRefusal::ExplicitNotColour { .. })
    ));
    let mut mock = config("").pipeline;
    mock.use_mock_camera = true;
    assert_eq!(pipeline_camera_refusal(&mock, &INFRARED_ONLY), None);
}

/// CCO11: a live, matching face in a picture without colour is unusable: never `Allow`, never a
/// presentation-attack veto, nothing kept as evidence (audit 2026-12-24, F-040).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_cco11_a_picture_without_colour_is_neither_a_pass_nor_an_attack() {
    let mock = Arc::new(MockCameraManager::new(
        CameraConfigBuilder::new()
            .device_path("/dev/null")
            .resolution(640, 480)
            .fps(30)
            .idle_timeout(Duration::from_secs(60))
            .format(PixelFormat::Grey)
            .warmup_frames(0)
            .build(),
    ));
    let mut frame = None;
    for _ in 0..200 {
        frame = mock.latest_frame();
        if frame.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let frame = frame.expect("mock camera frame");
    let pipeline = |allow_monochrome| {
        VisionPipeline::new(
            Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95)),
            Arc::new(MockPadDetector::new_live()),
            Arc::new(MockEmbeddingExtractor::new(128)),
            VisionPipelineConfig {
                allow_monochrome,
                ..VisionPipelineConfig::default()
            },
        )
    };
    // The template matches this very scene, so only the colour rule can refuse it. The mock
    // extractor needs no liveness, so the template does not depend on the infrared gate.
    let template = match pipeline(true).process_frame(&frame) {
        Ok(output) => output.embedding.as_slice().to_vec(),
        Err(_) => vec![1.0 / 128f32.sqrt(); 128],
    };
    let camera: Arc<dyn CameraManager> = mock.clone();
    let vision = Arc::new(pipeline(false));
    let gate = InferenceGate::new(1, Duration::from_millis(80));
    let ctx = ConsensusContext {
        camera: &camera,
        vision: &vision,
        inference: &gate,
        thresholds: ThresholdConfig::default(),
        clock: current_monotonic_nanos,
        boot_clock: soos_daemon::pipeline::current_boot_nanos,
        priority: InferencePriority::Interactive,
        uid: 1000,
        min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF,
    };
    let deadline = RequestDeadline::compute(
        current_monotonic_nanos().unwrap(),
        0,
        Instant::now(),
        Duration::from_millis(DECISION_BUDGET_MS + RESPONSE_WRITE_MARGIN_MS),
    );
    let run = run_face_consensus(&ctx, &template, deadline).await;
    mock.stop();
    let ConsensusRun::Decided {
        decision,
        spoof_capture,
        frames_evaluated,
        ..
    } = run
    else {
        panic!("a picture without colour must not abort the request");
    };
    assert_eq!(
        decision,
        ConsensusDecision::Pending(Some(FrameClass::NoFace))
    );
    assert!(frames_evaluated > 0);
    assert!(spoof_capture.is_none());
}

fn absence_on() -> AbsenceLockConfig {
    AbsenceLockConfig {
        mode: AbsenceLockMode::On,
        delay_s: 8,
    }
}

/// CCO14: the infrared camera may appear only after the daemon started (USB, boot): the first
/// checks see no camera at all, which counts as absence, then the watch is held.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_cco14_a_refused_camera_that_appears_late_holds_the_watch() {
    test_clock!(OFFSET, clock);
    let fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.logind
        .set_sessions(vec![session("2", 1000, "alice", false)]);
    fx.parts.camera.never_ready.store(true, Ordering::SeqCst);
    let refused = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&refused);
    let mut worker = fx
        .worker
        .with_absence_lock(absence_on())
        .with_camera_refusal_check(Arc::new(move || seen.load(Ordering::SeqCst)));

    OFFSET.fetch_add(3000 * MS_NS, Ordering::SeqCst);
    assert_eq!(
        worker.tick().await,
        PresenceTick::Watched(AbsenceOutcome::Missed(MissCause::CameraUnavailable)),
        "a missing camera counts as absence"
    );
    refused.store(true, Ordering::SeqCst);
    for _ in 0..6 {
        OFFSET.fetch_add(3000 * MS_NS, Ordering::SeqCst);
        assert_eq!(
            worker.tick().await,
            PresenceTick::Skipped(SkipReason::NoLockedSession)
        );
    }
}

/// CCO14: a webcam that worked at the login screen, then was unplugged before the session opened,
/// counts as a camera that worked: the infrared camera left behind does not hold the watch. Nor
/// does a check that never answers.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_cco14_unplugging_before_login_or_a_stuck_check_still_locks() {
    test_clock!(OFFSET, clock);
    let stuck: CameraRefusedCheck = Arc::new(|| {
        std::thread::sleep(Duration::from_secs(4));
        true
    });
    let refused: CameraRefusedCheck = Arc::new(|| true);
    for (label, check, worked_while_locked) in [
        ("unplugged before login", refused, true),
        ("stuck check", stuck, false),
    ] {
        let fx = build_worker(
            PipelineOptions::new(clock),
            fast_presence_config(),
            ScriptedAccountGuard::always(AccountState::Usable),
        )
        .await;
        let camera = Arc::clone(&fx.parts.camera);
        let logind = fx.logind.clone();
        let mut worker = fx
            .worker
            .with_absence_lock(absence_on())
            .with_camera_refusal_check(check);
        if worked_while_locked {
            logind.set_sessions(Vec::new());
            camera.never_ready.store(false, Ordering::SeqCst);
            camera.notify_activity();
            assert!(camera.health().is_operational(), "{label}");
            let _ = worker.tick().await;
        }
        camera.never_ready.store(true, Ordering::SeqCst);
        logind.set_sessions(vec![session("2", 1000, "alice", false)]);
        let mut locked = false;
        for _ in 0..5 {
            OFFSET.fetch_add(3000 * MS_NS, Ordering::SeqCst);
            locked |= matches!(
                worker.tick().await,
                PresenceTick::Watched(AbsenceOutcome::Locked {
                    cause: MissCause::CameraUnavailable,
                    ..
                })
            );
        }
        assert!(locked, "{label}");
    }
}

/// CCO14: on a machine whose only camera is refused, the absence lock never locks the session it
/// could never see; once a colour camera has worked, it is as strict as before, unplugging
/// included.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_cco14_absence_lock_waits_for_the_first_working_colour_camera() {
    test_clock!(OFFSET, clock);
    let fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.logind
        .set_sessions(vec![session("2", 1000, "alice", false)]);
    let camera = Arc::clone(&fx.parts.camera);
    let mut worker = fx
        .worker
        .with_absence_lock(absence_on())
        .with_camera_refusal_check(Arc::new(|| true));

    camera.never_ready.store(true, Ordering::SeqCst);
    for _ in 0..6 {
        OFFSET.fetch_add(3000 * MS_NS, Ordering::SeqCst);
        assert_eq!(
            worker.tick().await,
            PresenceTick::Skipped(SkipReason::NoLockedSession)
        );
    }
    assert_eq!(camera.wakes(), 0, "a refused camera is not woken");

    camera.never_ready.store(false, Ordering::SeqCst);
    OFFSET.fetch_add(3000 * MS_NS, Ordering::SeqCst);
    assert_eq!(
        worker.tick().await,
        PresenceTick::Watched(AbsenceOutcome::Seen)
    );

    camera.never_ready.store(true, Ordering::SeqCst);
    let mut locked = false;
    for _ in 0..5 {
        OFFSET.fetch_add(3000 * MS_NS, Ordering::SeqCst);
        locked |= matches!(
            worker.tick().await,
            PresenceTick::Watched(AbsenceOutcome::Locked {
                cause: MissCause::CameraUnavailable,
                ..
            })
        );
    }
    assert!(locked, "an unplugged colour camera still locks");
}
