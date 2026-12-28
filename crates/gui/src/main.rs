//! `soos` (package `soos-gui`) — Main application entry point (GitHub #832).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Parser;
use eframe::egui;
use soos_camera_v4l::{CameraConfigBuilder, CameraManager, MockCameraManager};
use soos_enrollment_cli::service::{MODEL_ID_EMBEDDING, MODEL_ID_FACE_DETECTOR, MODEL_ID_PAD};
use soos_gui::app::{Drawings, SoosApp};
use soos_gui::args::GuiArgs;
use soos_gui::camera_source::{CameraSourceBackend, SwitchableCamera, SystemCameraSourceBackend};
use soos_gui::feature_control::DAEMON_CONFIG_PATH;
use soos_gui::store_mode::resolve_gui_store;
use soos_gui::thresholds::daemon_pipeline_config;
use soos_inference_ort::{
    MockEmbeddingExtractor, MockFaceDetector, MockPadDetector, ModelRegistry,
    OrtEmbeddingExtractor, OrtPadDetector, OrtScrfdDetector, RegistryConfig,
};
use soos_vision::{VisionPipeline, VisionPipelineConfig};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // GitHub #552 (GUI-07): rendered face frames are copied into egui buffers and GPU textures
    // that cannot be zeroized, so no crash may write a core dump: RLIMIT_CORE 0 and not dumpable,
    // before anything else runs.
    let core_dumps = soos_gui::process_guard::disable_core_dumps();
    // GitHub #155: install the stderr subscriber before anything logs (RUST_LOG honored).
    soos_gui::logging::init();
    if !core_dumps.is_complete() {
        tracing::warn!(
            core_limit_zero = core_dumps.core_limit_zero,
            non_dumpable = core_dumps.non_dumpable,
            "Core dump protection incomplete: a crash may write camera frames to disk"
        );
    }
    // GitHub #832: `soos-gui` is a deprecated alias (a symbolic link) of `soos`.
    if std::env::args_os()
        .next()
        .is_some_and(|argv0| soos_gui::entry_point::started_through_deprecated_alias(&argv0))
    {
        tracing::warn!("{}", soos_gui::entry_point::DEPRECATED_ALIAS_NOTICE);
    }
    let args = GuiArgs::parse();

    // 1. Select the biometric store explicitly (GitHub #156): system store, Polkit mode
    //    (no local store), or the opt-in `--dev-store` developer mode. No implicit fallback.
    let gui_store = resolve_gui_store(
        &args.key_file,
        &args.biometrics_dir,
        args.dev_store.as_deref(),
    )?;
    if let Some(banner) = gui_store.banner() {
        tracing::warn!("{banner}");
    }

    // 2. Initialize Camera and Neural Models
    let mut camera_source: Option<(Arc<SwitchableCamera>, Arc<dyn CameraSourceBackend>)> = None;
    let mut thresholds_known = true;
    let mut models_verified = false;
    let (camera, pipeline): (Arc<dyn CameraManager>, Arc<VisionPipeline>) = if args.mock {
        let camera_config = CameraConfigBuilder::new().build();
        let cam: Arc<dyn CameraManager> = Arc::new(MockCameraManager::new(camera_config));
        let detector = Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95));
        let pad = Arc::new(MockPadDetector::new_live());
        let extractor = Arc::new(MockEmbeddingExtractor::new(
            soos_inference_ort::EMBEDDING_DIMENSION,
        ));
        let pipe = Arc::new(VisionPipeline::new(
            detector,
            pad,
            extractor,
            VisionPipelineConfig::default(),
        ));
        (cam, pipe)
    } else {
        // GitHub #150 / #154: the root daemon is the exclusive owner of /dev/video*. The camera
        // source is decided at runtime by the camera-source supervisor (attached below), which
        // follows the daemon state: IPC preview while the daemon runs, direct V4L2 through the
        // shared resolver (GitHub #152) only while it is paused, a blocked notice otherwise.
        let switchable = Arc::new(SwitchableCamera::new());
        let backend: Arc<dyn CameraSourceBackend> = Arc::new(SystemCameraSourceBackend::new(
            PathBuf::from("/run/soos/daemon.sock"),
            args.camera_device.clone(),
            PathBuf::from(DAEMON_CONFIG_PATH),
        ));
        tracing::info!(
            "Camera source follows the soos-daemon state (IPC preview while active, direct V4L2 \
             while paused)"
        );
        camera_source = Some((Arc::clone(&switchable), backend));
        let cam: Arc<dyn CameraManager> = switchable;

        // Linked ONNX Runtime (GitHub #375): fail before any session is built.
        soos_inference_ort::verify_cpu_execution_provider()?;
        let mut registry = ModelRegistry::new(RegistryConfig::new(&args.models_dir))?;
        // Compiled model hashes only (GitHub #555), before any model read.
        registry.verify_pinned()?;
        // Root-owned store under euid 0 (GitHub #555), before any model read.
        registry.verify_store_owner_for_euid(nix::unistd::geteuid().as_raw())?;
        registry.verify_integrity()?;
        models_verified = true;

        let det_session = registry.get_or_load_session(MODEL_ID_FACE_DETECTOR)?;
        let pad_session = registry.get_or_load_session(MODEL_ID_PAD)?;
        let emb_session = registry.get_or_load_session(MODEL_ID_EMBEDDING)?;

        // The preview shows exactly what the daemon decides (GitHub #251, #215, #920): every
        // detector, PAD and match threshold comes from the shared `VisionPipelineConfig`, with the
        // values of the daemon configuration.
        let (vision_config, known) = daemon_pipeline_config(Path::new(DAEMON_CONFIG_PATH));
        thresholds_known = known;
        let detector = Arc::new(OrtScrfdDetector::new(
            det_session,
            vision_config.min_face_confidence,
            vision_config.nms_iou_threshold,
        )?);
        let pad = Arc::new(OrtPadDetector::new(
            pad_session,
            vision_config.pad_threshold,
        ));
        let extractor = Arc::new(OrtEmbeddingExtractor::new(emb_session));

        let pipe = Arc::new(VisionPipeline::new(detector, pad, extractor, vision_config));
        (cam, pipe)
    };

    // 3. Launch Native Desktop Window
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 780.0])
            .with_min_inner_size([900.0, 600.0])
            .with_icon(Arc::new(soos_gui::brand::window_icon(128)))
            // Matches the window to packaging/desktop/<APP_ID>.desktop and its icon.
            .with_app_id(soos_gui::brand::APP_ID)
            .with_active(true)
            .with_title("SOOS — Linux Biometric PAM"),
        ..Default::default()
    };

    // Without the thread they are made when the window is there.
    let drawings = std::thread::Builder::new().spawn(Drawings::default).ok();
    eframe::run_native(
        "SOOS — Biometric Management & Live Analysis",
        native_options,
        Box::new(move |cc| {
            let drawings = drawings
                .and_then(|made| made.join().ok())
                .unwrap_or_default();
            let mut app = SoosApp::new(cc, gui_store, camera, pipeline, drawings);
            if models_verified {
                app.note_models_verified();
            }
            if !thresholds_known {
                app.note_default_thresholds();
            }
            if let Some((switchable, backend)) = camera_source {
                app.attach_camera_source(switchable, backend);
            }
            // Reduced motion (Docs/UI_MOTION.md §8): the switch, then SOOS_REDUCE_MOTION, then
            // the desktop portal, read once off the UI thread.
            app.configure_motion(
                args.reduce_motion,
                std::env::var_os(soos_gui::motion::REDUCE_MOTION_ENV).as_deref(),
            );
            Ok(Box::new(app))
        }),
    )?;

    Ok(())
}
