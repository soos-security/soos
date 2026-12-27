//! Full pipeline subsystem integrating camera, neural vision, biometric store,
//! evidence store, and authorization policy engine.

use std::sync::Arc;
use tokio::sync::RwLock;

use soos_biometric_store::BiometricStore;
use soos_camera_v4l::CameraManager;
use soos_evidence_store::EvidenceStore;
use soos_policy::AuthorizationEngine;
use soos_vision::VisionPipeline;

use crate::error::DaemonError;

/// Maximum allowed age for a captured camera frame before it is considered stale (150ms).
pub const MAX_FRAME_AGE_NS: u64 = 150_000_000;

/// Total decision latency budget per PAM authentication request (900ms, within 1000ms PAM deadline).
pub const DECISION_BUDGET_MS: u64 = 900;

/// Polling interval of the multi-frame consensus loop between camera snapshot checks (10ms).
///
/// Short enough to pick up every new capture at 30 fps (33ms interval) so the `k` consecutive
/// passing captures required by `soos_policy::PadAggregator` are reached with minimal latency.
pub const FRAME_POLL_INTERVAL_MS: u64 = 10;

/// Attested manifest identifier of the embedding extractor loaded by the daemon
/// (`sface_2021dec`, derived from `soos_inference_ort::SHIPPED_EMBEDDING_MODEL`, GitHub #278).
///
/// Enrolled templates recorded with a different `model_id` are refused
/// (GitHub #182 / STO-09): their vectors live in another embedding space.
pub const EMBEDDING_MODEL_ID: &str = soos_inference_ort::SHIPPED_EMBEDDING_MODEL.model_id;

/// Attested manifest identifier of the Presentation Attack Detection model.
pub const PAD_MODEL_ID: &str = "minifasnet_v2_pad";

/// Manifest identifier of the optional second PAD ensemble member (GitHub #212, PAD-07):
/// upstream Silent-Face-Anti-Spoofing's 4.0-scale MiniFASNetV1SE.
///
/// The repository manifest does not attest this model yet, so the daemon is single-model by
/// default; the member is wired only when the deployed manifest declares this id
/// (ADR 2026-09-30 "Optional Manifest-Gated Second PAD Member").
pub const SECONDARY_PAD_MODEL_ID: &str = "minifasnet_v1se_pad";

/// Context crop scale of [`SECONDARY_PAD_MODEL_ID`] (upstream `4_0_0_80x80_MiniFASNetV1SE`).
pub const SECONDARY_PAD_BBOX_SCALE: f32 = 4.0;

/// Optional PAD ensemble members `(manifest id, crop scale)`, in fusion order.
const OPTIONAL_PAD_MEMBERS: [(&str, f32); 1] = [(SECONDARY_PAD_MODEL_ID, SECONDARY_PAD_BBOX_SCALE)];

/// Compatibility of an enrolled template with the loaded embedding model.
///
/// The legacy `mobilefacenet` / `1.0.0` alias of the retired ArcFace extractor was removed with
/// the SFace switch (owner decision 2026-10-01, GitHub #278): such templates are `Foreign`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateModelBinding {
    /// The template records the loaded embedding model.
    Current,
    /// The template belongs to another embedding space and must be refused.
    Foreign,
}

/// Classifies a template's recorded model id against the loaded embedding model: `Current`
/// only for the exact id (no alias, no trimming, no case folding). `template_model_version` is
/// ignored: the binding is by model id (and by dimension in [`classify_template`]).
#[must_use]
pub fn classify_template_model(
    loaded_model_id: &str,
    template_model_id: &str,
    template_model_version: &str,
) -> TemplateModelBinding {
    let _ = template_model_version;
    if template_model_id == loaded_model_id {
        TemplateModelBinding::Current
    } else {
        TemplateModelBinding::Foreign
    }
}

/// Classifies a template by model id **and** vector length (GitHub #278): `Foreign` when the
/// ids differ or when the loaded extractor reports a dimension the template does not have.
#[must_use]
pub fn classify_template(
    loaded_model_id: &str,
    loaded_dimension: Option<usize>,
    template_model_id: &str,
    template_dimension: usize,
) -> TemplateModelBinding {
    if soos_inference_ort::template_matches_model(
        loaded_model_id,
        loaded_dimension,
        template_model_id,
        template_dimension,
    ) {
        TemplateModelBinding::Current
    } else {
        TemplateModelBinding::Foreign
    }
}

/// Composite runtime container holding all operational pipeline components.
///
/// Every field is an `Arc`, so clones share the same subsystems (GitHub #323: the presence
/// worker shares the camera, vision, store and policy with the dispatcher).
#[derive(Clone)]
pub struct PipelineComponents {
    /// Warm camera capture manager.
    pub camera: Arc<dyn CameraManager>,
    /// Neural vision preprocessing and verification orchestrator.
    pub vision: Arc<VisionPipeline>,
    /// Secure encrypted biometric template store.
    pub biometric_store: Arc<BiometricStore>,
    /// Anti-intrusion evidence snapshot store.
    pub evidence_store: Arc<EvidenceStore>,
    /// Thread-safe authorization decision engine with per-UID rate limiting.
    pub policy: Arc<RwLock<AuthorizationEngine>>,
}

impl PipelineComponents {
    /// Creates a new `PipelineComponents` container wrapping active subsystem instances.
    pub fn new(
        camera: Arc<dyn CameraManager>,
        vision: Arc<VisionPipeline>,
        biometric_store: Arc<BiometricStore>,
        evidence_store: Arc<EvidenceStore>,
        policy: Arc<RwLock<AuthorizationEngine>>,
    ) -> Self {
        Self {
            camera,
            vision,
            biometric_store,
            evidence_store,
            policy,
        }
    }
}

impl std::fmt::Debug for PipelineComponents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipelineComponents")
            .field("camera", &"<dyn CameraManager>")
            .field("vision", &"<VisionPipeline>")
            .field("biometric_store", &"<BiometricStore>")
            .field("evidence_store", &"<EvidenceStore>")
            .field("policy", &"<AuthorizationEngine>")
            .finish()
    }
}

/// Retrieves the current monotonic timestamp in nanoseconds safely without `unsafe`.
///
/// Uses kernel `CLOCK_MONOTONIC` via `nix::time::clock_gettime`.
///
/// # Errors
///
/// Returns [`DaemonError::Clock`] if `clock_gettime` fails or reports negative values.
pub fn current_monotonic_nanos() -> Result<u64, DaemonError> {
    current_monotonic_nanos_from_clock(nix::time::ClockId::CLOCK_MONOTONIC)
}

/// Retrieves the current `CLOCK_REALTIME` timestamp in nanoseconds (GitHub #507): the clock
/// domain of the persisted escalating face back-off, because its state must survive a
/// reboot, which `CLOCK_MONOTONIC` cannot express.
///
/// # Errors
///
/// Returns [`DaemonError::Clock`] if `clock_gettime` fails or reports negative values.
pub fn current_unix_nanos() -> Result<u64, DaemonError> {
    current_monotonic_nanos_from_clock(nix::time::ClockId::CLOCK_REALTIME)
}

/// Retrieves the current `CLOCK_BOOTTIME` timestamp in nanoseconds (GitHub #532): unlike
/// `CLOCK_MONOTONIC` it keeps counting while the system is suspended, so the difference
/// between the two clocks reveals a suspend in between two readings.
///
/// # Errors
///
/// Returns [`DaemonError::Clock`] if `clock_gettime` fails or reports negative values.
pub fn current_boot_nanos() -> Result<u64, DaemonError> {
    current_monotonic_nanos_from_clock(nix::time::ClockId::CLOCK_BOOTTIME)
}

/// Builds the escalating face back-off store over [`crate::backoff_store::DEFAULT_STATE_DIR`]
/// with the configured `[pipeline.face_backoff]` tuning (GitHub #507). Shared by the
/// dispatcher and the presence worker through
/// `ConnectionDispatcher::with_face_backoff_store` / `PresenceWorker::with_face_backoff_store`
/// so a spoof veto on either path escalates the same per-UID cool-down. A rejected or
/// uncreatable state directory degrades gracefully to a non-persisted, in-process-only
/// back-off (caveat `G202-01`); `main.rs` never fails to start because of it.
pub fn build_face_backoff_store(
    config: &crate::config::PipelineConfig,
) -> std::sync::Arc<crate::backoff_store::FaceBackoffStore> {
    std::sync::Arc::new(
        crate::backoff_store::FaceBackoffStore::open(
            std::path::Path::new(crate::backoff_store::DEFAULT_STATE_DIR),
            config.face_backoff,
            current_unix_nanos().unwrap_or(0),
        )
        .with_password_required_after(config.face_backoff_password_required_vetoes),
    )
}

/// Retrieves monotonic nanoseconds from the specified POSIX clock identifier.
///
/// The reading lives in `soos_presence_core::clock::nanos_from_clock` (GitHub #671, PR 10);
/// its `PresenceError::Clock` maps to [`DaemonError::Clock`] with the same message.
///
/// # Errors
///
/// Returns [`DaemonError::Clock`] if `clock_gettime` fails or returns negative components.
pub fn current_monotonic_nanos_from_clock(
    clock_id: nix::time::ClockId,
) -> Result<u64, DaemonError> {
    soos_presence_core::clock::nanos_from_clock(clock_id).map_err(DaemonError::from)
}

/// Builds the daemon's production Presentation Attack Detector.
///
/// Sole PAD construction site of the daemon. The live class index is never overridden here:
/// `soos_inference_ort::pad::DEFAULT_MINIFASNET_LIVE_CLASS_INDEX` is the single source of
/// truth shared with `soos-enroll` and `soos-gui` (GitHub #146, enforced by the
/// `test_no_pad_live_class_index_override_outside_tests` invariant).
pub fn build_pad_detector(
    pad_session: soos_inference_ort::SharedSession,
    pad_threshold: f32,
) -> soos_inference_ort::OrtPadDetector {
    soos_inference_ort::OrtPadDetector::new(pad_session, pad_threshold)
}

/// Startup validation of the daemon's PAD detector (GitHub #214, PAD-09).
///
/// Derives the expected class count from the manifest `output_shapes` of [`PAD_MODEL_ID`],
/// runs [`soos_inference_ort::OrtPadDetector::self_test`] on a fixed synthetic fixture and
/// logs the live class index and threshold at info level. Any mismatch (missing manifest
/// entry, wrong output length, out-of-range live class index) fails closed: the daemon does
/// not start rather than silently denying or accepting every presentation.
pub fn validate_pad_detector(
    pad: &soos_inference_ort::OrtPadDetector,
    manifest: &soos_inference_ort::ModelManifest,
) -> Result<soos_inference_ort::PadSelfTestReport, DaemonError> {
    let meta = pad_model_metadata(manifest, PAD_MODEL_ID)?;
    let expected_classes =
        soos_inference_ort::pad::pad_class_count_from_manifest(&meta.output_shapes)?;
    let report = pad
        .self_test(expected_classes)
        .inspect_err(|err| log_pad_self_test_failure(PAD_MODEL_ID, err))?;
    log_pad_self_test_success(PAD_MODEL_ID, &report);
    Ok(report)
}

/// [`validate_pad_detector`] for the PAD model attested under `model_id` (primary or optional
/// ensemble member, GitHub #212). Same fail-closed contract.
pub fn validate_pad_detector_for(
    pad: &soos_inference_ort::OrtPadDetector,
    manifest: &soos_inference_ort::ModelManifest,
    model_id: &str,
) -> Result<soos_inference_ort::PadSelfTestReport, DaemonError> {
    let meta = pad_model_metadata(manifest, model_id)?;
    let expected_classes =
        soos_inference_ort::pad::pad_class_count_from_manifest(&meta.output_shapes)?;
    let report = pad
        .self_test(expected_classes)
        .inspect_err(|err| log_pad_self_test_failure(model_id, err))?;
    log_pad_self_test_success(model_id, &report);
    Ok(report)
}

/// Manifest entry of the PAD model `model_id`; a missing entry fails closed.
fn pad_model_metadata<'a>(
    manifest: &'a soos_inference_ort::ModelManifest,
    model_id: &str,
) -> Result<&'a soos_inference_ort::ModelMetadata, DaemonError> {
    manifest.get_model(model_id).ok_or_else(|| {
        soos_inference_ort::InferenceError::ModelNotFound {
            id: model_id.to_string(),
            path: std::path::PathBuf::from("manifest.toml"),
        }
        .into()
    })
}

fn log_pad_self_test_failure(model_id: &str, err: &soos_inference_ort::InferenceError) {
    tracing::error!(
        model_id,
        error = %err,
        "PAD startup self-test failed; refusing to start"
    );
}

fn log_pad_self_test_success(model_id: &str, report: &soos_inference_ort::PadSelfTestReport) {
    tracing::info!(
        model_id,
        class_count = report.class_count,
        live_class_index = report.live_class_index,
        liveness_threshold = report.liveness_threshold,
        "PAD startup self-test passed"
    );
}

/// Optional PAD ensemble members attested by `manifest`, as `(manifest id, crop scale)`
/// (GitHub #212). Empty for the repository manifest: single-model PAD by default.
pub fn optional_pad_members(
    manifest: &soos_inference_ort::ModelManifest,
) -> Vec<(&'static str, f32)> {
    OPTIONAL_PAD_MEMBERS
        .iter()
        .copied()
        .filter(|(id, _)| manifest.get_model(id).is_some())
        .collect()
}

/// Adds every optional PAD ensemble member attested by the registry's manifest to `vision`
/// (GitHub #212, PAD-07).
///
/// Each member is loaded through the attested registry (SHA-256 and I/O shape checks), built by
/// [`build_pad_detector`] with `pad_threshold` (default live class index, never overridden),
/// self-tested by [`validate_pad_detector_for`] and added at its upstream crop scale. Any
/// failure is returned: the daemon refuses to start rather than silently dropping a member the
/// deployed manifest attests. Without an optional entry `vision` is returned unchanged.
pub fn attach_optional_pad_members(
    mut vision: VisionPipeline,
    registry: &mut soos_inference_ort::ModelRegistry,
    pad_threshold: f32,
) -> Result<VisionPipeline, DaemonError> {
    for (model_id, scale) in optional_pad_members(registry.manifest()) {
        let session = registry.get_or_load_session(model_id)?;
        let member = build_pad_detector(session, pad_threshold);
        validate_pad_detector_for(&member, registry.manifest(), model_id)?;
        vision = vision.with_additional_pad_model(scale, Arc::new(member))?;
        tracing::info!(
            model_id,
            bbox_scale = scale,
            "Optional PAD ensemble member attached"
        );
    }
    Ok(vision)
}

/// Returns the camera configuration with its device resolved by the single shared resolver
/// [`soos_camera_v4l::resolve_camera_device`] (GitHub #152), exactly like `soos-enroll` and
/// `soos-gui`: an explicit `camera_device` is honored verbatim, the auto sentinel triggers
/// sensor-preference auto-detection (stable by-id alias). The mock camera never enumerates.
///
/// This is the daemon's production resolution path ([`initialize_pipeline`] calls it with the
/// system enumerator); it is built on [`plan_camera_device`], so the parity tests and the
/// shipped code exercise the same function.
pub fn resolve_pipeline_camera(
    config: &crate::config::PipelineConfig,
    enumerator: &dyn soos_camera_v4l::CameraEnumerator,
) -> soos_camera_v4l::CameraConfig {
    if config.use_mock_camera {
        return config.camera.clone();
    }
    plan_camera_device(&config.camera, |preference| {
        auto_detect_with(preference, enumerator)
    })
}

/// Why the colour-only rule leaves the daemon without a camera on this machine (ADR 2026-12-26
/// "Colour Cameras Only Until Infrared Is Proven"), `None` for the mock camera and whenever a
/// camera may be used or none is present. Enumerates the capture nodes once.
#[must_use]
pub fn pipeline_camera_refusal(
    config: &crate::config::PipelineConfig,
    enumerator: &dyn soos_camera_v4l::CameraEnumerator,
) -> Option<soos_camera_v4l::CameraRefusal> {
    if config.use_mock_camera {
        return None;
    }
    soos_camera_v4l::camera_refusal(
        config.camera.explicit_device(),
        config.camera.sensor_preference,
        enumerator,
    )
}

/// Runs the shared resolver in auto mode and returns the selected path, if a node was found.
fn auto_detect_with(
    preference: soos_camera_v4l::SensorPreference,
    enumerator: &dyn soos_camera_v4l::CameraEnumerator,
) -> Option<std::path::PathBuf> {
    let resolution = soos_camera_v4l::resolve_camera_device(None, preference, enumerator);
    (resolution.source == soos_camera_v4l::CameraResolutionSource::AutoDetected)
        .then_some(resolution.path)
}

/// Sentinel `device_path` meaning "auto-select a camera matching `sensor_preference`".
///
/// Alias of the shared [`soos_camera_v4l::AUTO_CAMERA_DEVICE`]; any other configured path is
/// explicit.
pub const AUTO_SELECT_DEVICE_SENTINEL: &str = soos_camera_v4l::AUTO_CAMERA_DEVICE;

/// Returns whether the camera configuration requests automatic device selection.
fn is_auto_select(camera: &soos_camera_v4l::CameraConfig) -> bool {
    camera.explicit_device().is_none()
}

/// Enumerates capture devices through the shared resolver (GitHub #152) and returns the one
/// matching `preference`, if any, addressed by its persistent `/dev/v4l/by-id/...` link when
/// udev provides one (GitHub #151).
pub fn auto_select_camera_device(
    preference: soos_camera_v4l::SensorPreference,
) -> Option<std::path::PathBuf> {
    auto_detect_with(
        preference,
        &soos_camera_v4l::SystemCameraEnumerator::default(),
    )
}

/// Computes the startup camera configuration (GitHub #151).
///
/// - Auto-selection mode ([`AUTO_SELECT_DEVICE_SENTINEL`]): the device returned by
///   `auto_select` is used; when none is found the sentinel is kept and the supervisor keeps
///   re-resolving through [`camera_device_resolver`] until a camera appears.
/// - Explicit path: kept as-is even when it does not exist yet (by-id link not yet created by
///   udev at boot). It is never silently replaced by a different camera.
///
/// `auto_select` is the enumeration seam (production: [`auto_select_camera_device`]).
pub fn plan_camera_device<F>(
    camera: &soos_camera_v4l::CameraConfig,
    auto_select: F,
) -> soos_camera_v4l::CameraConfig
where
    F: Fn(soos_camera_v4l::SensorPreference) -> Option<std::path::PathBuf>,
{
    let mut camera_cfg = camera.clone();
    if is_auto_select(&camera_cfg) {
        match auto_select(camera_cfg.sensor_preference) {
            Some(selected) => camera_cfg.device_path = selected,
            None => {
                camera_cfg.device_path = std::path::PathBuf::from(AUTO_SELECT_DEVICE_SENTINEL);
                tracing::warn!(
                    preference = ?camera_cfg.sensor_preference,
                    "No capture device detected at startup; camera reported not ready until one appears"
                );
            }
        }
    }
    camera_cfg
}

/// Returns the device resolver the capture supervisor consults after device loss.
///
/// Only auto-selection mode re-enumerates; an explicitly configured device is retried as-is.
/// The resolver is an [`AutoCameraResolver`] over the system enumerator: once the supervisor
/// pinned a sensor type it never returns a node of another type (GitHub #502).
pub fn camera_device_resolver(
    camera: &soos_camera_v4l::CameraConfig,
) -> Option<Arc<dyn soos_camera_v4l::DevicePathResolver>> {
    if !is_auto_select(camera) {
        return None;
    }
    Some(Arc::new(AutoCameraResolver::with_enumerator(
        camera.sensor_preference,
        soos_camera_v4l::SystemCameraEnumerator::default(),
    )))
}

/// Auto-selection resolver of the capture supervisor (GitHub #151, #502).
///
/// - [`DevicePathResolver::resolve`] and `resolve_for(None)` (no node accepted yet: boot race,
///   nothing at start-up) run the shared auto resolution with its fallback order, unchanged.
/// - `resolve_for(Some(pinned))` returns only a node classified `pinned`
///   ([`soos_camera_v4l::resolve_camera_device_matching`]), never the `Unknown` or first-node
///   fallback; `None` keeps the supervisor on its current path, camera not ready (password
///   fallback). The first refusal of a period is logged at `warn`, the end of it at `info`.
///
/// [`DevicePathResolver::resolve`]: soos_camera_v4l::DevicePathResolver::resolve
pub struct AutoCameraResolver<E> {
    preference: soos_camera_v4l::SensorPreference,
    enumerator: E,
    refusing: std::sync::atomic::AtomicBool,
}

impl<E> AutoCameraResolver<E>
where
    E: soos_camera_v4l::CameraEnumerator + Send + Sync,
{
    /// A resolver over `enumerator` for the configured sensor preference.
    pub fn with_enumerator(preference: soos_camera_v4l::SensorPreference, enumerator: E) -> Self {
        Self {
            preference,
            enumerator,
            refusing: std::sync::atomic::AtomicBool::new(false),
        }
    }
}

impl<E> soos_camera_v4l::DevicePathResolver for AutoCameraResolver<E>
where
    E: soos_camera_v4l::CameraEnumerator + Send + Sync,
{
    fn resolve(&self) -> Option<std::path::PathBuf> {
        auto_detect_with(self.preference, &self.enumerator)
    }

    fn resolve_for(
        &self,
        pinned: Option<soos_camera_v4l::SensorType>,
    ) -> Option<std::path::PathBuf> {
        let Some(pinned) = pinned else {
            return self.resolve();
        };
        let found = soos_camera_v4l::resolve_camera_device_matching(
            self.preference,
            pinned,
            &self.enumerator,
        );
        let was_refusing = self
            .refusing
            .swap(found.is_none(), std::sync::atomic::Ordering::AcqRel);
        match (&found, was_refusing) {
            (None, false) => tracing::warn!(
                pinned = ?pinned,
                "No capture node of the pinned sensor type; another type is never adopted at \
                 runtime (camera not ready, password fallback; restart soos-daemon to select \
                 another camera)"
            ),
            (Some(path), true) => tracing::info!(
                pinned = ?pinned,
                device = %path.display(),
                "A capture node of the pinned sensor type is present again"
            ),
            _ => {}
        }
        found
    }
}

/// Largest synthetic frame side used by [`warm_up_vision_stages`] (1920 pixels).
///
/// Bounds the warm-up allocation (at most 1920 x 1920 x 3 bytes) whatever the configured
/// camera resolution; SCRFD letterboxes every frame to 640 x 640 anyway.
pub const MAX_WARMUP_DIMENSION: u32 = 1920;

/// Runs every vision inference stage once on blank (all-zero) synthetic inputs (GitHub #276).
///
/// A blank frame contains no face, so [`VisionPipeline::process_frame`] would stop after
/// detection; the stages are therefore called directly: the face detector on a
/// `frame_width x frame_height` RGB frame (each side clamped to `1..=`[`MAX_WARMUP_DIMENSION`]),
/// the PAD model on a blank crop of the configured PAD size and the embedding extractor on a
/// blank aligned crop of the configured recognition size. Stage results and errors are
/// discarded unseen: warm-up only measures latency and never influences a decision. The
/// inputs contain no camera data, so nothing sensitive is ever produced or logged.
pub fn warm_up_vision_stages(vision: &VisionPipeline, frame_width: u32, frame_height: u32) {
    let width = frame_width.clamp(1, MAX_WARMUP_DIMENSION);
    let height = frame_height.clamp(1, MAX_WARMUP_DIMENSION);
    let _ = vision
        .detector()
        .detect(&blank_rgb(width, height), width, height);

    let config = vision.config();
    let pad_width = config.pad_target_width.clamp(1, MAX_WARMUP_DIMENSION);
    let pad_height = config.pad_target_height.clamp(1, MAX_WARMUP_DIMENSION);
    let _ =
        vision
            .pad()
            .evaluate_liveness(&blank_rgb(pad_width, pad_height), pad_width, pad_height);

    let aligned_width = config.target_width.clamp(1, MAX_WARMUP_DIMENSION);
    let aligned_height = config.target_height.clamp(1, MAX_WARMUP_DIMENSION);
    let _ = vision.extractor().extract_embedding(
        &blank_rgb(aligned_width, aligned_height),
        aligned_width,
        aligned_height,
    );
}

/// Allocates a blank packed RGB888 buffer; both sides are already clamped by the caller.
fn blank_rgb(width: u32, height: u32) -> Vec<u8> {
    let len = usize::try_from(width)
        .unwrap_or(0)
        .saturating_mul(usize::try_from(height).unwrap_or(0))
        .saturating_mul(3);
    vec![0u8; len]
}

/// Builds the daemon's inference gate with its latency estimate seeded by a warm-up run of
/// every vision stage (GitHub #276, walkthrough 96 follow-up).
///
/// When the warm-up fails (a stage panicked), the gate keeps
/// [`crate::inference::DEFAULT_INFERENCE_ESTIMATE_MS`] and a warning is logged: warm-up is
/// best effort and never prevents the daemon from starting.
pub async fn warmed_inference_gate(
    vision: Arc<VisionPipeline>,
    frame_width: u32,
    frame_height: u32,
) -> crate::inference::InferenceGate {
    let gate = crate::inference::InferenceGate::default();
    match gate
        .warm_up(move || warm_up_vision_stages(&vision, frame_width, frame_height))
        .await
    {
        Ok(measured) => tracing::info!(
            measured_ms = measured.as_millis(),
            estimate_ms = gate.estimate().as_millis(),
            "Vision inference warm-up complete; latency estimate seeded"
        ),
        Err(err) => tracing::warn!(
            error = %err,
            estimate_ms = gate.estimate().as_millis(),
            "Vision inference warm-up failed; keeping the default latency estimate"
        ),
    }
    gate
}

/// Model registry configuration derived from the pipeline configuration: models directory,
/// its `manifest.toml`, and the operator-configured ORT intra-op thread count (GitHub #252;
/// ORT spin-waiting stays disabled).
pub fn registry_config_for(
    config: &crate::config::PipelineConfig,
) -> soos_inference_ort::RegistryConfig {
    soos_inference_ort::RegistryConfig::new(&config.models_dir)
        .with_intra_threads(config.inference_intra_threads)
}

/// Period of the daemon's evidence retention task (GitHub #528): snapshots expire by calendar
/// day, so an hourly pass deletes an expired partition at most one hour late.
pub const EVIDENCE_RETENTION_INTERVAL: std::time::Duration = std::time::Duration::from_secs(3600);

/// Enforces evidence retention against the current date (GitHub #528), independently of any
/// new snapshot and whether or not capture is enabled. Called once at startup, on the
/// [`EVIDENCE_RETENTION_INTERVAL`] timer and after a refused evidence write. Housekeeping: a
/// failure is logged and never propagates. Only counts are logged, never file content.
pub fn enforce_evidence_retention(evidence: &soos_evidence_store::EvidenceStore) {
    match evidence.rotate_retention_today() {
        Ok(report) if report.directories_pruned > 0 => {
            tracing::info!(
                partitions_pruned = report.directories_pruned,
                "Evidence retention pruned expired partitions"
            );
        }
        Ok(_) => {}
        Err(err) => {
            tracing::warn!(error = %err, "Evidence retention pass failed");
        }
    }
}

/// Sweeps the temporary files an interrupted store write left behind (GitHub #291), once at
/// startup: a blocking evidence write abandoned at the previous shutdown is never awaited, and
/// an interrupted `soos-enroll` can leave a template temporary file.
///
/// Runs `BiometricStore::sweep_orphaned_temp_files` and
/// `EvidenceStore::sweep_orphaned_temp_files`, which remove only the stores' own temporary
/// file names (regular, single-link files owned by root, older than one minute, bounded per
/// call) and never follow a symlink. The sweep is housekeeping: a failure is logged and never
/// prevents the startup. Only counts are logged, never file content.
pub fn sweep_orphaned_store_temp_files(
    biometric: &soos_biometric_store::BiometricStore,
    evidence: &soos_evidence_store::EvidenceStore,
) {
    match biometric.sweep_orphaned_temp_files() {
        Ok(report) => log_temp_sweep(
            "templates",
            report.removed,
            report.kept_recent,
            report.limit_reached,
            report.lock_busy,
        ),
        Err(err) => {
            tracing::warn!(error = %err, store = "templates", "Orphaned temporary file sweep failed");
        }
    }
    match evidence.sweep_orphaned_temp_files() {
        Ok(report) => log_temp_sweep(
            "evidence",
            report.removed,
            report.kept_recent,
            report.limit_reached,
            report.lock_busy,
        ),
        Err(err) => {
            tracing::warn!(error = %err, store = "evidence", "Orphaned temporary file sweep failed");
        }
    }
}

/// Logs the counts of one store sweep (only when something happened).
fn log_temp_sweep(
    store: &'static str,
    removed: usize,
    kept_recent: usize,
    limit_reached: bool,
    lock_busy: bool,
) {
    if lock_busy {
        tracing::info!(
            store,
            "Store busy at startup; orphaned temporary file sweep skipped"
        );
    } else if removed > 0 || kept_recent > 0 || limit_reached {
        tracing::info!(
            store,
            removed,
            kept_recent,
            limit_reached,
            "Swept orphaned temporary files of an interrupted store write"
        );
    }
}

/// Bound on the wait for the shared key lock at daemon start (GitHub #635): a running
/// `soos-enroll rekey` holds it exclusively. Below `TimeoutStartSec=60` of the unit.
pub const DAEMON_KEY_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// Takes the shared key lock of the daemon (GitHub #635) and refuses an unfinished key
/// rotation of the master key or, when evidence is enabled, of the evidence key.
///
/// # Errors
///
/// [`crate::error::DaemonError::BiometricStore`] with `KeyRotationInProgress` while a rotation
/// holds the lock past [`DAEMON_KEY_LOCK_WAIT`] or a staged key exists; lock-file validation
/// and I/O errors otherwise. Every error stops the start (fail closed).
pub fn acquire_daemon_key_lock(
    config: &crate::config::PipelineConfig,
) -> Result<soos_biometric_store::KeyLock, crate::error::DaemonError> {
    let lock = soos_biometric_store::KeyLock::acquire_shared(
        &soos_biometric_store::key_lock_path(&config.master_key_path),
        DAEMON_KEY_LOCK_WAIT,
    )?;
    let evidence_pending = config.evidence.enabled
        && soos_biometric_store::rotation_pending(&config.evidence.key_path);
    if soos_biometric_store::rotation_pending(&config.master_key_path) || evidence_pending {
        return Err(soos_biometric_store::BiometricStoreError::KeyRotationInProgress.into());
    }
    Ok(lock)
}

/// Initializes all production pipeline components from a strongly-typed [`PipelineConfig`].
///
/// This includes:
/// 0. Checking that the linked ONNX Runtime lists the CPU execution provider (GitHub #375).
/// 1. Spawning the V4L2 camera capture supervisor (or instantiating the mock generator if configured).
/// 2. Taking the shared key lock, then loading the master keys (minted only over empty stores).
/// 3. Instantiating the encrypted biometric template store and evidence snapshot store.
/// 4. Configuring the authorization policy engine and per-UID rate limiter.
/// 5. Verifying the cryptographic SHA-256 integrity of all local ONNX models via `manifest.toml`.
/// 6. Creating isolated CPU ONNX Runtime sessions for face detection, landmarks, PAD, and feature extraction.
/// 7. Assembling the verified high-level [`VisionPipeline`].
///
/// Fails closed if any single component, key, or model cannot be verified or loaded.
pub fn initialize_pipeline(
    config: &crate::config::PipelineConfig,
) -> Result<PipelineComponents, crate::error::DaemonError> {
    // 0. Linked ONNX Runtime (GitHub #375): the C API handshake must succeed and the CPU
    // execution provider must be listed before the camera, keys, stores or models are touched.
    soos_inference_ort::verify_cpu_execution_provider()?;
    tracing::info!("ONNX Runtime CPU execution provider available");

    // 1. Camera Manager
    // Single resolution path shared with the parity tests (GitHub #152); the mock camera
    // never enumerates hardware.
    let camera_cfg =
        resolve_pipeline_camera(config, &soos_camera_v4l::SystemCameraEnumerator::default());
    let camera: Arc<dyn CameraManager> = if config.use_mock_camera {
        // GitHub #540: never start silently in this test-harness mode.
        tracing::warn!(
            "[pipeline] use_mock_camera = true: no real camera is used and face authentication \
             cannot succeed (test harnesses only)"
        );
        Arc::new(soos_camera_v4l::MockCameraManager::new(camera_cfg))
    } else {
        tracing::info!(
            device = %camera_cfg.device_path.display(),
            "Spawning production V4L2 camera manager"
        );
        match camera_device_resolver(&config.camera) {
            Some(resolver) => Arc::new(soos_camera_v4l::V4lCameraManager::spawn_with_resolver(
                camera_cfg, resolver,
            )?),
            None => Arc::new(soos_camera_v4l::V4lCameraManager::spawn(camera_cfg)?),
        }
    };

    // 2. Key lock, Biometric Store & Master Key (GitHub #635): the shared key lock is taken
    // before any key is read and held for the daemon's lifetime (attached to the store), an
    // unfinished rotation stops the start, and no key is minted over existing templates.
    // GitHub #501: a store sealed with `soos-enroll keys seal --tpm2` holds `<key>.cred` and
    // no plain key; it is decrypted by `systemd-creds decrypt` (bounded child, host key plus
    // TPM2). Any failure stops the start (fail closed: PAM falls back to the password), and a
    // sealed store never reaches the minting path below.
    let key_lock = acquire_daemon_key_lock(config)?;
    let sealer = soos_biometric_store::SystemdCreds::system();
    let bio_key =
        match soos_biometric_store::unseal_key_if_sealed(&config.master_key_path, &sealer)? {
            Some(bytes) => soos_biometric_store::MasterKey::from_bytes(*bytes),
            None => {
                soos_biometric_store::MasterKey::refuse_mint_over_data(
                    &config.master_key_path,
                    &config.biometrics_dir,
                )?;
                soos_biometric_store::MasterKey::load_or_create(&config.master_key_path)?
            }
        };
    let biometric_store = Arc::new(
        soos_biometric_store::BiometricStore::new(&config.biometrics_dir, bio_key)?
            .with_key_lock(key_lock),
    );

    // 3. Evidence Store & Master Key. The evidence key is loaded or created only when
    // `[pipeline.evidence] enabled` is set (GitHub #312, STO-NEW-5), like
    // `EvidenceStore::open`: a disabled store never touches `key_path` (a missing key keeps
    // meaning "never enabled") and holds an ephemeral in-memory key it never uses.
    let ev_key = if config.evidence.enabled {
        match soos_biometric_store::unseal_key_if_sealed(&config.evidence.key_path, &sealer)? {
            Some(bytes) => soos_evidence_store::MasterKey::from_bytes(*bytes),
            None => {
                soos_evidence_store::MasterKey::refuse_mint_over_data(
                    &config.evidence.key_path,
                    &config.evidence.base_dir,
                )?;
                soos_evidence_store::MasterKey::load_or_create(&config.evidence.key_path)?
            }
        }
    } else {
        soos_evidence_store::MasterKey::generate()?
    };
    let evidence_store = Arc::new(
        soos_evidence_store::EvidenceStore::new(config.evidence.clone(), ev_key)
            .with_daily_cap_total(config.evidence_daily_cap_total),
    );
    sweep_orphaned_store_temp_files(&biometric_store, &evidence_store);
    enforce_evidence_retention(&evidence_store);

    // 4. Policy Engine & Rate Limiter
    let rate_limiter = soos_policy::RateLimiter::new(config.rate_limit);
    let policy = Arc::new(RwLock::new(
        soos_policy::AuthorizationEngine::with_rate_limiter(config.thresholds, rate_limiter),
    ));

    // 5. Machine Learning Models & Vision Pipeline
    let reg_config = registry_config_for(config);
    let mut registry = soos_inference_ort::ModelRegistry::new(reg_config)?;
    // The deployed manifest only selects among the model hashes compiled into this binary
    // (GitHub #555): a rewritten manifest.toml is refused before any model is read.
    registry.verify_pinned()?;
    // Root-owned store (GitHub #555, owner decision Q3): running as root, the models directory,
    // the manifest and every model file must be root-owned and not group- or world-writable.
    registry.verify_store_owner_for_euid(nix::unistd::geteuid().as_raw())?;

    // Cryptographic attestation: hash every model once; the verified in-memory bytes are what
    // get_or_load_session hands to ONNX Runtime (no re-open, no second hash, GitHub #246).
    registry.verify_integrity()?;

    let det_session = registry.get_or_load_session("scrfd_500m_kps")?;
    let pad_session = registry.get_or_load_session(PAD_MODEL_ID)?;
    let ext_session = registry.get_or_load_session(EMBEDDING_MODEL_ID)?;

    let detector = Arc::new(soos_inference_ort::OrtScrfdDetector::new(
        det_session,
        config.vision.min_face_confidence,
        config.vision.nms_iou_threshold,
    )?);
    let pad = build_pad_detector(pad_session, config.vision.pad_threshold);
    // PAD output contract self-test (GitHub #214): fail closed before serving any request.
    validate_pad_detector(&pad, registry.manifest())?;
    let pad = Arc::new(pad);
    let extractor = Arc::new(soos_inference_ort::OrtEmbeddingExtractor::new(ext_session));

    let vision = soos_vision::VisionPipeline::new(detector, pad, extractor, config.vision.clone());
    // Optional multi-scale PAD member (GitHub #212): only when the deployed manifest attests it.
    let vision = Arc::new(attach_optional_pad_members(
        vision,
        &mut registry,
        config.vision.pad_threshold,
    )?);

    Ok(PipelineComponents::new(
        camera,
        vision,
        biometric_store,
        evidence_store,
        policy,
    ))
}
