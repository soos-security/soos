//! Core business logic and service orchestration for enrollment CLI.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nix::unistd::{Uid, User};
use zeroize::Zeroizing;

use soos_biometric_store::{
    classify_account_binding, key_lock_path, rotation_pending, unseal_key_if_sealed,
    AccountBinding, BiometricStore, BiometricStoreError, BiometricTemplate, CredentialSealer,
    KeyLock, MasterKey, SystemdCreds, DEFAULT_BIOMETRICS_DIR, STORE_LOCK_TIMEOUT,
};
use soos_camera_v4l::{
    CameraConfigBuilder, CameraErrorKind, CameraManager, CameraStatus, Frame, MockCameraManager,
    V4lCameraManager,
};
use soos_inference_ort::{
    BoundingBox, FaceDetection, MockEmbeddingExtractor, MockFaceDetector, MockPadDetector,
    ModelRegistry, OrtEmbeddingExtractor, OrtPadDetector, OrtScrfdDetector, RegistryConfig,
};
use soos_protocol::Verdict;
use soos_vision::{
    cosine_similarity, PadInputModality, PipelineOutput, VisionError, VisionPipeline,
    VisionPipelineConfig,
};

use soos_evidence_store::{
    EvidenceConfig, EvidenceStore, EvidenceStoreError, DEFAULT_EVIDENCE_DIR,
    DEFAULT_KEY_PATH as DEFAULT_EVIDENCE_KEY_PATH,
};

use crate::args::{
    resolve_target_uid, validate_camera_device_path, validate_fhs_path, CalibrateAttentionArgs,
    CalibrateDistanceArgs, Cli, DebugVisionArgs, DeleteArgs, EnrollArgs, ImportArgs, ListArgs,
    MigrateArgs, PresenceTargetArgs, VerifyArgs,
};
use crate::attention_calibration::{frame_head_pose, AttentionWindowCalibration};
use crate::audit::{emit, invoker_uid, AuditSink, TemplateAuditOp, TemplateAuditRecord};
use crate::distance_calibration::{
    frame_face_ratio, suggest_min_face_ratio, DistanceCalibration, MAX_CALIBRATION_FRAMES,
    MIN_CALIBRATION_FRAMES,
};
use crate::error::EnrollmentCliError;
use crate::html_report::{base64_encode, generate_html_report};
use crate::quality::{select_best_frame, CandidateEvaluation};
use crate::thresholds::{
    enrollment_pipeline_config, enrollment_thresholds_from_read, ThresholdSource,
};

/// Default master key path for biometric encryption.
pub const DEFAULT_KEY_PATH: &str = "/var/lib/soos/master.key";

/// Success line of `soos-enroll delete` (GitHub #501, BSTO-03): the overwrite is best effort
/// and residual copies stay decryptable while the master key that encrypted them exists.
pub const DELETE_SUCCESS_MESSAGE: &str = "[OK] Biometric template overwritten (best effort) and \
removed. Residual copies (snapshots, backups, flash spare blocks) stay decryptable while the \
current master key exists; run 'soos-enroll rekey' to retire that key, and use full-disk \
encryption for a hard guarantee.";

/// Default neural models directory containing `manifest.toml`.
pub const DEFAULT_MODELS_DIR: &str = "/var/lib/soos/models";

/// Default stable camera device identifier per Criterion C4.
pub const DEFAULT_CAMERA_DEVICE: &str = soos_camera_v4l::AUTO_CAMERA_DEVICE;

/// Attested model registry ID for SCRFD 500M KPS face detector with 5-point landmarks.
pub const MODEL_ID_FACE_DETECTOR: &str = "scrfd_500m_kps";

/// Attested model registry ID for MiniFASNetV2 presentation attack detector.
pub const MODEL_ID_PAD: &str = "minifasnet_v2_pad";

/// Attested model registry ID of the 128-D SFace embedding extractor (OpenCV Zoo SFace
/// 2021dec, NCHW RGB raw input; `soos_inference_ort::SHIPPED_EMBEDDING_MODEL`, GitHub #278).
pub const MODEL_ID_EMBEDDING: &str = soos_inference_ort::SHIPPED_EMBEDDING_MODEL.model_id;

/// Attested `models/manifest.toml` version of the embedding model recorded in enrolled
/// template metadata (GitHub #182 / STO-09). Pinned to the manifest by
/// `test_embedding_model_constants_match_attested_manifest`.
pub const EMBEDDING_MODEL_VERSION: &str = "2.0.0";

/// Model identifier recorded in templates computed by `soos-enroll --mock` (GitHub #524,
/// ENRL-01). `soos-daemon` never loads a model of that name, so such a template is refused
/// as a foreign model and never authenticates anyone; only `--mock verify` accepts it.
pub const MOCK_EMBEDDING_MODEL_ID: &str = "soos_mock_embedding";

/// Resolves a UID to the name of the account that owns it (`Ok(None)`: no account).
pub type AccountLookupFn = fn(u32) -> Result<Option<String>, String>;

/// Production account lookup: the system account database (`getpwuid_r` through NSS).
///
/// # Errors
/// A message when the account database cannot answer.
pub fn system_account_name(uid: u32) -> Result<Option<String>, String> {
    User::from_uid(Uid::from_raw(uid))
        .map(|user| user.map(|u| u.name))
        .map_err(|e| format!("account lookup failed: {e}"))
}

/// Account binding of one stored template, reported by
/// [`EnrollmentService::list_account_bindings`] (GitHub #499, BSTO-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateAccountStatus {
    /// Template UID.
    pub uid: u32,
    /// Recorded account against the current owner of the UID.
    pub binding: AccountBinding,
}

/// Operator lines for the templates whose binding needs attention (`soos-enroll list`).
///
/// `Mismatch` and `NoAccount` give a `[WARN]` line with the delete command; `Unbound` an
/// `[INFO]` line asking for a re-enrollment; `Bound` nothing. Recorded names are never
/// printed (the UID identifies the template).
#[must_use]
pub fn format_account_warnings(statuses: &[TemplateAccountStatus]) -> Vec<String> {
    statuses
        .iter()
        .filter_map(|status| {
            let uid = status.uid;
            match status.binding {
                AccountBinding::Bound => None,
                AccountBinding::Mismatch => Some(format!(
                    "[WARN] UID {uid}: the template was enrolled for another account than the \
                     one that owns this UID now; soos-daemon refuses it. Remove it with: \
                     soos-enroll delete --uid {uid}"
                )),
                AccountBinding::NoAccount => Some(format!(
                    "[WARN] UID {uid}: no account owns this UID (deleted account?); \
                     soos-daemon refuses the template. Remove it with: \
                     soos-enroll delete --uid {uid}"
                )),
                AccountBinding::Unbound => Some(format!(
                    "[INFO] UID {uid}: the template records no account name (enrolled before \
                     the account binding); re-enroll to bind it to the account."
                )),
            }
        })
        .collect()
}

/// Operator lines for the templates that do not record a colour enrolment (`soos-enroll list`,
/// ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven"): they stay valid, but one made
/// with an infrared camera will often not match a colour picture.
#[must_use]
pub fn format_colour_camera_notes(uids: &[u32]) -> Vec<String> {
    uids.iter()
        .map(|uid| {
            format!(
                "[INFO] UID {uid}: this face was enrolled before soos used colour cameras only. If \
                 it is not recognized, enrol it again: sudo soos-enroll enroll --uid {uid}"
            )
        })
        .collect()
}

/// Maximum wait, in milliseconds, for the camera to publish a frame newer than the previous
/// enrollment candidate (GitHub #228). A camera that stalls longer fails the enrollment
/// with [`soos_camera_v4l::CameraError::Starved`] instead of re-evaluating a stale frame.
pub const ENROLL_FRESH_FRAME_TIMEOUT_MS: u64 = 500;

/// Maximum wait, in milliseconds, for the first cached camera frame of an operation.
const FIRST_FRAME_TIMEOUT_MS: u64 = 2000;

/// Poll interval, in milliseconds, while waiting for a camera frame.
const FRAME_POLL_INTERVAL_MS: u64 = 10;

/// Set of all 3 neural model IDs required by the biometric vision pipeline.
pub const REQUIRED_MODEL_IDS: [&str; 3] =
    [MODEL_ID_FACE_DETECTOR, MODEL_ID_PAD, MODEL_ID_EMBEDDING];

/// Resolves the camera device path exactly like `soos-daemon` (GitHub #152).
///
/// Explicit sources are considered in order: the CLI argument (`cli_device`), then
/// `[pipeline] camera_device` from the daemon configuration at `config_path`. Sentinels
/// (`""`, `"auto"`, `"default"`, `/dev/v4l/by-id/default-camera`) are ignored. Without an explicit
/// device the shared resolver [`soos_camera_v4l::resolve_camera_device`] auto-detects the capture
/// node (a colour camera only, whatever `[pipeline] sensor_preference` says) and returns its stable
/// `/dev/v4l/by-id/` alias (Criterion C4). The notes about the configuration are dropped here;
/// use [`resolve_camera_device_from_config_reported`] to obtain them.
pub fn resolve_camera_device_from_config(
    cli_device: Option<PathBuf>,
    config_path: Option<&Path>,
) -> PathBuf {
    resolve_camera_device_from_config_with(
        cli_device,
        config_path,
        &soos_camera_v4l::SystemCameraEnumerator::default(),
    )
}

/// Enumerator-injectable form of [`resolve_camera_device_from_config`] (hermetic tests).
pub fn resolve_camera_device_from_config_with(
    cli_device: Option<PathBuf>,
    config_path: Option<&Path>,
    enumerator: &dyn soos_camera_v4l::CameraEnumerator,
) -> PathBuf {
    resolve_camera_device_from_config_reported(cli_device, config_path, enumerator).path
}

/// Camera device chosen by [`resolve_camera_device_from_config_reported`] and the notes about
/// the daemon configuration it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraDeviceChoice {
    /// The resolved device path.
    pub path: PathBuf,
    /// Why some or all of `daemon.toml` was not applied (unusable file, or a key ignored
    /// because of its type or value). Names keys, never their values. Empty when the
    /// configuration was applied as written or no configuration path was given.
    pub notes: Vec<String>,
    /// `[pipeline] allow_virtual_camera` of the same read (GitHub #318): `true` only when the
    /// file says `true`; absent, mistyped or unusable configuration keeps it `false`.
    pub allow_virtual_camera: bool,
    /// The sensor preference this build applies for the same read (colour only in every
    /// installed build).
    pub sensor_preference: soos_camera_v4l::SensorPreference,
    /// Why no camera can be used under the colour-only rule, when that is the case.
    pub refusal: Option<soos_camera_v4l::CameraRefusal>,
}

/// Resolves the camera device like [`resolve_camera_device_from_config_with`] and also returns
/// the notes about the configuration (`soos-gui` logs them; `soos-enroll` prints the notes of
/// this same read through [`build_full_service_with_notes`] before it opens the camera).
///
/// `daemon.toml` is read by the shared reader [`soos_camera_v4l::daemon_config`] (GitHub #289):
/// symbolic links are followed like `soos-daemon` follows them; a missing, unreadable, oversized,
/// malformed or non-regular file yields the soos-daemon defaults with one note; a key of the wrong type falls back to its own default
/// with a note naming it, and the other key still applies.
pub fn resolve_camera_device_from_config_reported(
    cli_device: Option<PathBuf>,
    config_path: Option<&Path>,
    enumerator: &dyn soos_camera_v4l::CameraEnumerator,
) -> CameraDeviceChoice {
    let read = config_path
        .map(read_camera_settings_with_notes)
        .unwrap_or_default();
    resolve_camera_device_from_settings(cli_device, read, enumerator)
}

/// The device choice of [`resolve_camera_device_from_config_reported`] from settings already
/// read, so a caller that reads `daemon.toml` once (GitHub #525) resolves the camera from
/// that same read.
fn resolve_camera_device_from_settings(
    cli_device: Option<PathBuf>,
    read: CameraSettingsRead,
    enumerator: &dyn soos_camera_v4l::CameraEnumerator,
) -> CameraDeviceChoice {
    let CameraSettingsRead {
        settings,
        notes,
        allow_virtual_camera,
        sensor_preference,
    } = read;

    let explicit = cli_device
        .filter(|p| !soos_camera_v4l::is_auto_camera_device(p))
        .or_else(|| {
            settings
                .camera_device
                .filter(|p| !soos_camera_v4l::is_auto_camera_device(p))
        });

    CameraDeviceChoice {
        path: soos_camera_v4l::resolve_camera_device(
            explicit.as_deref(),
            sensor_preference,
            enumerator,
        )
        .path,
        notes,
        allow_virtual_camera,
        sensor_preference,
        refusal: soos_camera_v4l::camera_refusal(
            explicit.as_deref(),
            sensor_preference,
            enumerator,
        ),
    }
}

/// Camera configuration `soos-enroll` opens the hardware camera with (GitHub #318):
/// `device_path`, and the `[pipeline] allow_virtual_camera` opt-in of `daemon.toml`
/// ([`CameraDeviceChoice::allow_virtual_camera`]) as `CameraConfig::allow_virtual_device`.
#[must_use]
pub fn enrollment_camera_config(
    device_path: PathBuf,
    allow_virtual_device: bool,
) -> soos_camera_v4l::CameraConfig {
    CameraConfigBuilder::new()
        .device_path(device_path)
        .allow_virtual_device(allow_virtual_device)
        .build()
}

/// Notes about the daemon configuration at `config_path`, as
/// [`resolve_camera_device_from_config_reported`] reports them: empty when the file applies as
/// written, otherwise one line per problem naming the file (sanitized for display) and the key,
/// never a value.
pub fn camera_config_notes(config_path: &Path) -> Vec<String> {
    read_camera_settings_with_notes(config_path).notes
}

/// What one read of `daemon.toml` yields for the camera resolution.
#[derive(Debug, Default)]
struct CameraSettingsRead {
    settings: soos_camera_v4l::daemon_config::DaemonCameraSettings,
    notes: Vec<String>,
    /// `[pipeline] allow_virtual_camera` (`false` unless the usable file says `true`).
    allow_virtual_camera: bool,
    /// The sensor preference this build applies ([`DaemonCameraConfig::sensor_preference`]).
    ///
    /// [`DaemonCameraConfig::sensor_preference`]: soos_camera_v4l::daemon_config::DaemonCameraConfig::sensor_preference
    sensor_preference: soos_camera_v4l::SensorPreference,
}

/// Reads the camera settings through the shared reader and turns its outcome into notes.
fn read_camera_settings_with_notes(path: &Path) -> CameraSettingsRead {
    camera_settings_from(
        path,
        soos_camera_v4l::daemon_config::read_daemon_camera_config(path),
    )
}

/// Turns the outcome of one camera-settings read of `path` into settings and notes.
fn camera_settings_from(
    path: &Path,
    outcome: Result<
        soos_camera_v4l::daemon_config::DaemonCameraConfig,
        soos_camera_v4l::daemon_config::DaemonConfigError,
    >,
) -> CameraSettingsRead {
    // Same sanitizer as the `soos-admin camera list` note: control characters and
    // bidirectional overrides in the operator-supplied path become `?` (GitHub #289).
    let shown = soos_camera_v4l::diagnostics::sanitize_display_text(&path.to_string_lossy());
    match outcome {
        Ok(config) => {
            let notes = config
                .warnings()
                .into_iter()
                .map(|warning| format!("camera settings: {shown}: {warning}"))
                .collect();
            CameraSettingsRead {
                sensor_preference: config.sensor_preference(),
                settings: config.settings,
                notes,
                allow_virtual_camera: config.allow_virtual_camera,
            }
        }
        Err(err) => CameraSettingsRead {
            notes: vec![format!(
                "camera settings: {shown} {err}; using the soos-daemon defaults"
            )],
            ..CameraSettingsRead::default()
        },
    }
}

/// Resolves the camera device path from an optional CLI argument only (no daemon configuration),
/// through the shared resolver (see [`resolve_camera_device_from_config`]).
pub fn resolve_camera_device(cli_device: Option<PathBuf>) -> PathBuf {
    resolve_camera_device_from_config(cli_device, None)
}

/// Verifies that the process is running with root privileges (EUID 0) if required.
pub fn check_privileges(require_root: bool) -> Result<(), EnrollmentCliError> {
    if require_root && nix::unistd::geteuid().as_raw() != 0 {
        return Err(EnrollmentCliError::RootRequired);
    }
    Ok(())
}

/// Summary presented to the user during interactive enrollment confirmation.
#[derive(Debug, Clone)]
pub struct EnrollmentSummary {
    pub uid: u32,
    pub frames_evaluated: usize,
    pub valid_candidates: usize,
    /// Candidates rejected by presentation attack detection (counted as invalid, GitHub #228).
    pub pad_rejections: usize,
    pub best_score: f32,
    pub embedding_dim: usize,
    pub model_id: String,
    pub model_version: String,
    /// `true` when `--model-id`/`--model-version` differ from the loaded embedding
    /// model ([`MODEL_ID_EMBEDDING`] / [`EMBEDDING_MODEL_VERSION`]). The daemon refuses
    /// templates whose model identifier differs from its loaded extractor.
    pub model_overridden: bool,
    /// `true` when the target user already has a template that confirming will replace
    /// (GitHub #233): the confirmation prompt must say so.
    pub already_enrolled: bool,
    /// Cosine match threshold of the pipeline that captured the template (GitHub #525).
    pub match_threshold: f32,
    /// PAD liveness threshold the selected frame passed (GitHub #525).
    pub pad_threshold: f32,
    /// Where these thresholds come from (GitHub #525).
    pub threshold_source: ThresholdSource,
}

/// Outcome of a successfully completed enrollment.
#[derive(Debug, Clone)]
pub struct EnrollmentOutcome {
    pub uid: u32,
    pub frames_evaluated: usize,
    pub best_score: f32,
    pub embedding_dim: usize,
    pub model_id: String,
    pub model_version: String,
    /// `true` when an existing template of the same user was replaced.
    pub replaced_existing: bool,
}

/// Latency metrics breakdown measured during diagnostic verification.
#[derive(Debug, Clone, Default)]
pub struct LatencyBreakdown {
    pub capture_ms: f64,
    pub pipeline_ms: f64,
    pub matching_ms: f64,
    pub total_ms: f64,
}

/// Comprehensive diagnostic verification report.
#[derive(Debug, Clone)]
pub struct DiagnosticVerificationReport {
    pub uid: u32,
    pub verdict: Verdict,
    pub match_score: f32,
    pub match_threshold: f32,
    pub face_count: usize,
    /// PAD outcome class: `PASSED`, `SPOOF(score=.., threshold=..)`,
    /// `IR_GATE_REJECTED(..)`, `NO_FACE`, `MULTIPLE_FACES` or `LOW_CONFIDENCE(..)`.
    pub pad_result: String,
    /// Liveness score returned by the PAD model, when PAD scored the frame (GitHub #236).
    pub pad_score: Option<f32>,
    /// Effective PAD threshold applied to the frame modality, when PAD ran (GitHub #236).
    pub pad_threshold: Option<f32>,
    /// Where `match_threshold` and the PAD threshold come from (GitHub #525).
    pub threshold_source: ThresholdSource,
    pub latency: LatencyBreakdown,
}

impl DiagnosticVerificationReport {
    /// Operator-facing PAD line: the outcome class followed by the PAD score and
    /// threshold when the PAD model scored the frame and the class does not already
    /// carry them (GitHub #216, #236).
    #[must_use]
    pub fn pad_status(&self) -> String {
        match (self.pad_score, self.pad_threshold) {
            (Some(score), Some(threshold)) if !self.pad_result.contains("score=") => format!(
                "{} (score={score:.3}, threshold={threshold:.2})",
                self.pad_result
            ),
            _ => self.pad_result.clone(),
        }
    }
}

/// Metadata summary of an enrolled user.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EnrolledUserSummary {
    pub uid: u32,
    pub username: String,
    pub model_id: String,
    pub model_version: String,
    pub enrollment_timestamp: u64,
    pub embedding_dim: usize,
}

/// Longest `model_version` accepted from an imported template (GitHub #527).
pub const MAX_MODEL_VERSION_LEN: usize = 64;

/// Validates the `model_version` of an imported template (GitHub #527, ENRL-04): at most
/// [`MAX_MODEL_VERSION_LEN`] bytes and no control character, so no terminal escape sequence
/// is ever stored.
pub fn validate_model_version(model_version: &str) -> Result<(), EnrollmentCliError> {
    if model_version.len() > MAX_MODEL_VERSION_LEN {
        return Err(EnrollmentCliError::InvalidImport(format!(
            "template model_version is longer than {MAX_MODEL_VERSION_LEN} bytes"
        )));
    }
    if model_version.chars().any(char::is_control) {
        return Err(EnrollmentCliError::InvalidImport(
            "template model_version contains a control character".into(),
        ));
    }
    Ok(())
}

/// Formats one `soos-enroll list` table row (GitHub #527, ENRL-04): the username, model
/// identifier and model version go through `sanitize_display_text`, so a stored ANSI/OSC
/// escape sequence never reaches the administrator's terminal.
#[must_use]
pub fn format_enrolled_table_row(s: &EnrolledUserSummary) -> String {
    use soos_camera_v4l::diagnostics::sanitize_display_text;
    format!(
        "{:<8} {:<16} {:<16} {:<10} {:<12} {:<6}",
        s.uid,
        sanitize_display_text(&s.username),
        sanitize_display_text(&s.model_id),
        sanitize_display_text(&s.model_version),
        s.enrollment_timestamp,
        s.embedding_dim
    )
}

/// Formats `soos-enroll list --format json` output with `serde_json` (GitHub #232).
///
/// Every string field (username, model identifier and version) is escaped, so the output is
/// valid JSON whatever the stored metadata contains.
#[must_use]
pub fn format_enrolled_json(summaries: &[EnrolledUserSummary]) -> String {
    serde_json::to_string_pretty(summaries)
        .unwrap_or_else(|_| "{\"error\": \"list serialization failed\"}".to_string())
}

/// Reason reported when no evidence key exists (evidence was never enabled on the host).
const EVIDENCE_SKIPPED_NO_KEY: &str =
    "no evidence key found: evidence storage was never enabled, nothing to migrate";

/// A file (or a whole store) the migration could not process; it was left untouched.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MigrationFailureSummary {
    /// Template UID, snapshot path, or the store name when the store itself failed.
    pub item: String,
    /// Error message (UIDs and paths only, never embedding values, frames or key material).
    pub error: String,
}

/// Migration counts of one store for `soos-enroll migrate` (GitHub #287).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct StoreMigrationSummary {
    /// Why the store was not examined (`None` when it was).
    pub skipped: Option<String>,
    /// Legacy files re-encrypted (in a dry run: that would be re-encrypted).
    pub migrated: usize,
    /// Files already in the AAD-bound v2 envelope, left untouched.
    pub already_current: usize,
    /// Number of files (or stores) that could not be processed.
    pub failed: usize,
    /// One entry per failure.
    pub failures: Vec<MigrationFailureSummary>,
}

impl StoreMigrationSummary {
    fn skipped(reason: &str) -> Self {
        Self {
            skipped: Some(reason.to_string()),
            ..Self::default()
        }
    }

    fn store_failed(item: &str, error: String) -> Self {
        Self {
            failed: 1,
            failures: vec![MigrationFailureSummary {
                item: item.to_string(),
                error,
            }],
            ..Self::default()
        }
    }
}

impl From<soos_biometric_store::TemplateMigrationReport> for StoreMigrationSummary {
    fn from(report: soos_biometric_store::TemplateMigrationReport) -> Self {
        let failures: Vec<MigrationFailureSummary> = report
            .failed
            .into_iter()
            .map(|f| MigrationFailureSummary {
                item: f.uid.to_string(),
                error: f.error,
            })
            .collect();
        Self {
            skipped: None,
            migrated: report.migrated.len(),
            already_current: report.already_current.len(),
            failed: failures.len(),
            failures,
        }
    }
}

impl From<soos_evidence_store::SnapshotMigrationReport> for StoreMigrationSummary {
    fn from(report: soos_evidence_store::SnapshotMigrationReport) -> Self {
        let failures: Vec<MigrationFailureSummary> = report
            .failed
            .into_iter()
            .map(|f| MigrationFailureSummary {
                item: f.path.display().to_string(),
                error: f.error,
            })
            .collect();
        Self {
            skipped: None,
            migrated: report.migrated.len(),
            already_current: report.already_current.len(),
            failed: failures.len(),
            failures,
        }
    }
}

/// Summary of `soos-enroll migrate` over both encrypted stores (GitHub #287).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MigrationSummary {
    /// `true` when nothing was written (`--dry-run`).
    pub dry_run: bool,
    /// Biometric templates.
    pub templates: StoreMigrationSummary,
    /// Evidence snapshots.
    pub evidence: StoreMigrationSummary,
    /// UIDs whose template belongs to another embedding model than [`MODEL_ID_EMBEDDING`]
    /// (for example the retired ArcFace model): `migrate` never converts them, the daemon
    /// refuses them, the user must re-enroll (GitHub #278). Ascending, metadata only.
    pub reenrollment_required: Vec<u32>,
}

impl MigrationSummary {
    /// `true` when at least one file or store could not be processed.
    #[must_use]
    pub fn has_failures(&self) -> bool {
        self.templates.failed > 0 || self.evidence.failed > 0
    }
}

/// Formats `soos-enroll migrate --format json` output with `serde_json`.
#[must_use]
pub fn format_migration_json(summary: &MigrationSummary) -> String {
    serde_json::to_string_pretty(summary)
        .unwrap_or_else(|_| "{\"error\": \"migration summary serialization failed\"}".to_string())
}

/// Opens the evidence store for `soos-enroll migrate` without ever creating a key.
///
/// Returns `Ok(None)` when `key_path` does not exist (evidence was never enabled on this
/// host). An existing key is validated like the daemon validates it (regular file, no
/// symlink, owned by root or the effective UID, mode `0600`, 32 bytes).
pub fn open_evidence_store_for_migration(
    evidence_dir: &Path,
    key_path: &Path,
) -> Result<Option<EvidenceStore>, EnrollmentCliError> {
    // GitHub #501: a sealed evidence key is decrypted through systemd-creds.
    let loaded = match unseal_key_if_sealed(key_path, &SystemdCreds::system())? {
        Some(bytes) => Ok(soos_evidence_store::MasterKey::from_bytes(*bytes)),
        None => soos_evidence_store::MasterKey::load_existing(key_path),
    };
    match loaded {
        Ok(key) => Ok(Some(EvidenceStore::new(
            EvidenceConfig::enabled_with_dir(evidence_dir.to_path_buf(), key_path.to_path_buf()),
            key,
        ))),
        Err(EvidenceStoreError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Reason reported when the template store cannot hold anything to migrate.
const TEMPLATES_SKIPPED_NO_KEY: &str =
    "no master key found: no template can exist, nothing to migrate (no key is created)";

/// Reason reported when the biometrics directory does not exist.
const TEMPLATES_SKIPPED_NO_DIR: &str =
    "no biometrics directory found: nothing to migrate (no directory is created)";

/// Opens the template store for `soos-enroll migrate` without ever creating the master key
/// or the biometrics directory (GitHub #287).
///
/// Returns `Ok(None)` when `key_path` or `bio_dir` does not exist: nothing can be migrated
/// and nothing is created (unlike `list` / `delete`, which open the key with
/// `load_or_create`). An existing key is validated by
/// [`soos_biometric_store::MasterKey::load_existing`] and an existing directory by
/// [`BiometricStore::open_existing`], which never creates it (GitHub #289).
pub fn open_template_store_for_migration(
    bio_dir: &Path,
    key_path: &Path,
) -> Result<Option<BiometricStore>, EnrollmentCliError> {
    Ok(open_template_store_checked(bio_dir, key_path)?.ok())
}

/// Like [`open_template_store_for_migration`], reporting why no store was opened.
fn open_template_store_checked(
    bio_dir: &Path,
    key_path: &Path,
) -> Result<Result<BiometricStore, &'static str>, EnrollmentCliError> {
    // GitHub #501: a sealed master key is decrypted through systemd-creds.
    let loaded = match sealed_store_key(key_path, &SystemdCreds::system())? {
        Some(key) => Ok(key),
        None => MasterKey::load_existing(key_path),
    };
    let key = match loaded {
        Ok(key) => key,
        Err(soos_biometric_store::BiometricStoreError::Io(e))
            if e.kind() == std::io::ErrorKind::NotFound =>
        {
            return Ok(Err(TEMPLATES_SKIPPED_NO_KEY));
        }
        Err(e) => return Err(e.into()),
    };
    // Never `BiometricStore::new`, which would create a directory that vanished after a
    // separate existence check (GitHub #289): `open_existing` checks and opens in one step.
    match BiometricStore::open_existing(bio_dir, key) {
        Ok(store) => Ok(Ok(store)),
        Err(soos_biometric_store::BiometricStoreError::Io(e))
            if e.kind() == std::io::ErrorKind::NotFound =>
        {
            Ok(Err(TEMPLATES_SKIPPED_NO_DIR))
        }
        Err(e) => Err(e.into()),
    }
}

/// Resolves the template paths of `soos-enroll migrate` (`--biometrics-dir`, `--key-file`,
/// FHS-validated) and opens the store through [`open_template_store_for_migration`]; the
/// error side carries the skip reason. Never creates a key or a directory.
pub fn build_templates_for_migration(
    cli: &Cli,
) -> Result<Result<BiometricStore, &'static str>, EnrollmentCliError> {
    let raw_key_path = cli
        .key_file
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_KEY_PATH));
    let key_path = validate_fhs_path(&raw_key_path)?;
    let raw_bio_dir = cli
        .biometrics_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_BIOMETRICS_DIR));
    let bio_dir = validate_fhs_path(&raw_bio_dir)?;
    open_template_store_checked(&bio_dir, &key_path)
}

/// Runs `soos-enroll migrate` over the template store and the evidence store (GitHub #287).
///
/// Requires root when `require_root` is set. A `None` store is reported as skipped (no key
/// or no directory: nothing exists to migrate). See [`EnrollmentService::migrate`].
pub fn run_migration(
    args: &MigrateArgs,
    templates: Option<&BiometricStore>,
    evidence: Option<&EvidenceStore>,
    require_root: bool,
) -> Result<MigrationSummary, EnrollmentCliError> {
    run_migration_with_reasons(
        args,
        templates.ok_or(TEMPLATES_SKIPPED_NO_KEY),
        evidence,
        require_root,
    )
}

/// [`run_migration`] with an explicit skip reason for the template store.
pub fn run_migration_with_reasons(
    args: &MigrateArgs,
    templates: Result<&BiometricStore, &str>,
    evidence: Option<&EvidenceStore>,
    require_root: bool,
) -> Result<MigrationSummary, EnrollmentCliError> {
    check_privileges(require_root)?;

    let (templates, reenrollment_required) = match templates {
        Ok(store) => {
            let summary = match store.migrate_legacy_templates(args.dry_run) {
                Ok(report) => StoreMigrationSummary::from(report),
                Err(e) => StoreMigrationSummary::store_failed("biometric store", e.to_string()),
            };
            (summary, foreign_template_uids(store))
        }
        Err(reason) => (StoreMigrationSummary::skipped(reason), Vec::new()),
    };
    let evidence = match evidence {
        Some(store) => match store.migrate_legacy_snapshots(args.dry_run) {
            Ok(report) => StoreMigrationSummary::from(report),
            Err(e) => StoreMigrationSummary::store_failed("evidence store", e.to_string()),
        },
        None => StoreMigrationSummary::skipped(EVIDENCE_SKIPPED_NO_KEY),
    };

    Ok(MigrationSummary {
        dry_run: args.dry_run,
        templates,
        evidence,
        reenrollment_required,
    })
}

/// UIDs (ascending) whose readable template records another embedding model than
/// [`MODEL_ID_EMBEDDING`] or another length than [`IMPORT_EMBEDDING_DIM`] (GitHub #278).
/// Unreadable templates are skipped here: `migrate` already reports them as failures.
pub fn foreign_template_uids(store: &BiometricStore) -> Vec<u32> {
    let Ok(uids) = store.list_enrolled() else {
        return Vec::new();
    };
    let mut foreign: Vec<u32> = uids
        .into_iter()
        .filter(|uid| {
            matches!(store.get_metadata(*uid), Ok(Some(meta))
            if !soos_inference_ort::template_matches_model(
                MODEL_ID_EMBEDDING,
                Some(IMPORT_EMBEDDING_DIM),
                &meta.model_id,
                meta.embedding_dim,
            ))
        })
        .collect();
    foreign.sort_unstable();
    foreign
}

/// Resolves the evidence paths of `soos-enroll migrate` (defaults
/// `/var/lib/soos/evidence` and `/var/lib/soos/evidence.key`, FHS-validated) and opens the
/// evidence store through [`open_evidence_store_for_migration`].
pub fn build_evidence_for_migration(
    args: &MigrateArgs,
) -> Result<Option<EvidenceStore>, EnrollmentCliError> {
    let raw_dir = args
        .evidence_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_EVIDENCE_DIR));
    let raw_key = args
        .evidence_key_file
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_EVIDENCE_KEY_PATH));
    let dir = validate_fhs_path(&raw_dir)?;
    let key = validate_fhs_path(&raw_key)?;
    open_evidence_store_for_migration(&dir, &key)
}

/// Core enrollment service orchestrator.
pub struct EnrollmentService {
    store: Arc<BiometricStore>,
    camera: Option<Arc<dyn CameraManager>>,
    pipeline: Option<Arc<VisionPipeline>>,
    require_root: bool,
    /// Account database used to bind templates to the account name (GitHub #499).
    account_lookup: AccountLookupFn,
    /// Refuse to write a template for a UID without an account (production builders).
    require_account: bool,
    /// Mock camera and inference (`--mock`): templates use [`MOCK_EMBEDDING_MODEL_ID`].
    mock_backends: bool,
    /// Where the audit record of each template write goes (GitHub #500).
    audit: AuditSink,
    /// Where the pipeline thresholds come from, for the summary and report (GitHub #525).
    threshold_source: ThresholdSource,
}

impl EnrollmentService {
    /// Creates a new full `EnrollmentService` with camera and vision pipeline.
    pub fn new(
        store: Arc<BiometricStore>,
        camera: Arc<dyn CameraManager>,
        pipeline: Arc<VisionPipeline>,
        require_root: bool,
    ) -> Self {
        Self {
            store,
            camera: Some(camera),
            pipeline: Some(pipeline),
            require_root,
            account_lookup: system_account_name,
            require_account: false,
            mock_backends: false,
            audit: AuditSink::Disabled,
            threshold_source: ThresholdSource::Caller,
        }
    }

    /// Creates a new store-only `EnrollmentService` without initializing camera or models.
    pub fn new_store_only(store: Arc<BiometricStore>, require_root: bool) -> Self {
        Self {
            store,
            camera: None,
            pipeline: None,
            require_root,
            account_lookup: system_account_name,
            require_account: false,
            mock_backends: false,
            audit: AuditSink::Disabled,
            threshold_source: ThresholdSource::Caller,
        }
    }

    /// Replaces the account database used to bind templates (GitHub #499). Defaults to the
    /// system database ([`system_account_name`]).
    #[must_use]
    pub fn with_account_lookup(mut self, lookup: AccountLookupFn) -> Self {
        self.account_lookup = lookup;
        self
    }

    /// When `true`, enroll and import refuse a UID that has no account (or whose account
    /// cannot be looked up) with [`EnrollmentCliError::AccountNotFound`], before anything is
    /// written. When `false` (library constructors), such a template is written unbound.
    #[must_use]
    pub fn with_required_account(mut self, required: bool) -> Self {
        self.require_account = required;
        self
    }

    /// Marks the camera and inference backends as mocks (`--mock`, GitHub #524): enrolled
    /// templates record [`MOCK_EMBEDDING_MODEL_ID`], never replace a template of another
    /// model, and `verify` expects that model id.
    #[must_use]
    pub fn with_mock_backends(mut self, mock: bool) -> Self {
        self.mock_backends = mock;
        self
    }

    /// Sends one audit record per successful template write to `sink` (GitHub #500).
    #[must_use]
    pub fn with_audit_sink(mut self, sink: AuditSink) -> Self {
        self.audit = sink;
        self
    }

    /// Records where the thresholds of the pipeline come from (GitHub #525); the enrollment
    /// summary and the verification report print it. Defaults to [`ThresholdSource::Caller`].
    #[must_use]
    pub fn with_threshold_source(mut self, source: ThresholdSource) -> Self {
        self.threshold_source = source;
        self
    }

    /// Account name to record for `uid`: `Ok(Some(name))` when the account exists,
    /// `Ok(None)` when it does not and no account is required.
    fn account_for(&self, uid: u32) -> Result<Option<String>, EnrollmentCliError> {
        match (self.account_lookup)(uid) {
            Ok(Some(name)) => Ok(Some(name)),
            Ok(None) | Err(_) if self.require_account => {
                Err(EnrollmentCliError::AccountNotFound(uid))
            }
            Ok(None) | Err(_) => Ok(None),
        }
    }

    /// Model identifier the loaded pipeline produces (the mock id under `--mock`).
    fn embedding_model_id(&self) -> &'static str {
        if self.mock_backends {
            MOCK_EMBEDDING_MODEL_ID
        } else {
            MODEL_ID_EMBEDDING
        }
    }

    /// Sends the audit record of a successful write (best effort).
    fn audit_write(&self, op: TemplateAuditOp, uid: u32, account: Option<String>, replaced: bool) {
        emit(
            &self.audit,
            &TemplateAuditRecord {
                op,
                uid,
                account,
                replaced,
                invoker_uid: invoker_uid(),
                tool: "soos-enroll",
            },
        );
    }

    /// Returns `true` if camera and vision pipeline are initialized.
    pub fn is_full_service(&self) -> bool {
        self.camera.is_some() && self.pipeline.is_some()
    }

    /// Acquires a fresh, stabilized camera frame.
    fn acquire_frame(&self) -> Result<Arc<Frame>, EnrollmentCliError> {
        self.acquire_frame_after(None)
    }

    /// Acquires a camera frame, newer than `previous_sequence` when one is given.
    ///
    /// Without a previous sequence the first cached frame is returned (waiting up to 2 s for
    /// the camera to publish one). With a previous sequence, cached frames whose `sequence`
    /// is not strictly greater are skipped for at most [`ENROLL_FRESH_FRAME_TIMEOUT_MS`], so
    /// that every multi-frame enrollment candidate is a distinct capture (GitHub #228).
    ///
    /// # Errors
    ///
    /// [`EnrollmentCliError::CameraBusy`] when no (fresh) frame arrives in time and the
    /// camera reports `CameraStatus::Error { kind: CameraErrorKind::DeviceBusy, .. }`
    /// (another process, normally `soos-daemon`, holds the device; GitHub #337).
    /// [`soos_camera_v4l::CameraError::Starved`] when no (fresh) frame arrives in time for
    /// any other camera status.
    fn acquire_frame_after(
        &self,
        previous_sequence: Option<u64>,
    ) -> Result<Arc<Frame>, EnrollmentCliError> {
        let camera = self
            .camera
            .as_ref()
            .ok_or(EnrollmentCliError::CameraNotInitialized)?;
        camera.notify_activity();
        let budget = match previous_sequence {
            None => Duration::from_millis(FIRST_FRAME_TIMEOUT_MS),
            Some(_) => Duration::from_millis(ENROLL_FRESH_FRAME_TIMEOUT_MS),
        };
        let start = Instant::now();
        loop {
            if let Some(frame) = camera.latest_frame() {
                if previous_sequence.is_none_or(|prev| frame.sequence > prev) {
                    return Ok(frame);
                }
            }
            if start.elapsed() >= budget {
                // The status is read only once the budget has expired, so a frame that
                // arrives in time is always used whatever the status (GitHub #337).
                let busy = matches!(
                    camera.status(),
                    CameraStatus::Error {
                        kind: CameraErrorKind::DeviceBusy,
                        ..
                    }
                );
                return Err(if busy {
                    EnrollmentCliError::CameraBusy
                } else {
                    EnrollmentCliError::Camera(soos_camera_v4l::CameraError::Starved)
                });
            }
            std::thread::sleep(Duration::from_millis(FRAME_POLL_INTERVAL_MS));
        }
    }

    /// Enrolls a user with multi-frame quality selection, interactive confirmation, and encryption.
    pub fn enroll(
        &self,
        args: &EnrollArgs,
        mut prompt_confirm: impl FnMut(&EnrollmentSummary) -> bool,
    ) -> Result<EnrollmentOutcome, EnrollmentCliError> {
        check_privileges(self.require_root)?;

        let pipeline = self
            .pipeline
            .as_ref()
            .ok_or(EnrollmentCliError::PipelineNotInitialized)?;

        let uid = resolve_target_uid(args.uid, args.username.as_deref())?;
        // GitHub #499: the account is resolved before any capture, so a UID without an
        // account is refused before the camera runs.
        let account = self.account_for(uid)?;

        let already_enrolled = self.store.exists(uid)?;
        // GitHub #524: a mock capture never replaces a template computed by real models.
        if self.mock_backends && already_enrolled {
            let existing = self.store.get_metadata(uid)?;
            if existing.is_some_and(|meta| meta.model_id != MOCK_EMBEDDING_MODEL_ID) {
                return Err(EnrollmentCliError::MockWouldReplaceTemplate(uid));
            }
        }
        let model_id = if self.mock_backends {
            MOCK_EMBEDDING_MODEL_ID.to_string()
        } else {
            args.model_id.clone()
        };

        let frames_to_capture = args.frames.clamp(1, 30);
        let mut candidates = Vec::with_capacity(frames_to_capture);
        let mut outputs: Vec<Option<PipelineOutput>> = Vec::with_capacity(frames_to_capture);
        let mut last_sequence: Option<u64> = None;
        let mut pad_rejections = 0usize;
        let mut last_pad_error: Option<VisionError> = None;
        let mut no_colour_error: Option<VisionError> = None;

        for idx in 0..frames_to_capture {
            let frame = self.acquire_frame_after(last_sequence)?;
            last_sequence = Some(frame.sequence);
            match pipeline.process_frame(&frame) {
                Ok(output) => {
                    candidates.push(CandidateEvaluation {
                        frame_idx: idx,
                        detections: vec![output.detection.clone()],
                    });
                    outputs.push(Some(output));
                }
                Err(VisionError::NoFaceDetected) => {
                    candidates.push(CandidateEvaluation {
                        frame_idx: idx,
                        detections: vec![],
                    });
                    outputs.push(None);
                }
                Err(VisionError::MultipleFacesDetected { count }) => {
                    let dummy_dets = (0..count)
                        .map(|i| FaceDetection {
                            box_: BoundingBox::new(10.0 * (i as f32 + 1.0), 10.0, 50.0, 50.0),
                            score: 0.90,
                            landmarks: None,
                        })
                        .collect();
                    candidates.push(CandidateEvaluation {
                        frame_idx: idx,
                        detections: dummy_dets,
                    });
                    outputs.push(None);
                }
                Err(VisionError::FaceBelowConfidence { confidence, .. }) => {
                    candidates.push(CandidateEvaluation {
                        frame_idx: idx,
                        detections: vec![FaceDetection {
                            box_: BoundingBox::new(10.0, 10.0, 50.0, 50.0),
                            score: confidence,
                            landmarks: None,
                        }],
                    });
                    outputs.push(None);
                }
                // Pre-PAD quality gate (GitHub #218): an unusable capture is an invalid
                // candidate, like a frame without a face, never an abort (GitHub #285).
                Err(
                    VisionError::FaceTooSmall { .. }
                    | VisionError::FaceBlurred { .. }
                    | VisionError::InconsistentFaceGeometry { .. },
                ) => {
                    candidates.push(CandidateEvaluation {
                        frame_idx: idx,
                        detections: vec![],
                    });
                    outputs.push(None);
                }
                // ADR 2026-12-26: a picture without colour is an invalid candidate, not an
                // attack; reported when no candidate could be used.
                Err(e @ VisionError::NoColour) => {
                    no_colour_error = Some(e);
                    candidates.push(CandidateEvaluation {
                        frame_idx: idx,
                        detections: vec![],
                    });
                    outputs.push(None);
                }
                Err(
                    e @ (VisionError::PadFailed { .. } | VisionError::IrLivenessGateFailed { .. }),
                ) => {
                    // A presentation-attack rejection is an invalid candidate, not an abort
                    // (GitHub #228); it can never become the enrolled frame.
                    pad_rejections = pad_rejections.saturating_add(1);
                    last_pad_error = Some(e);
                    candidates.push(CandidateEvaluation {
                        frame_idx: idx,
                        detections: vec![],
                    });
                    outputs.push(None);
                }
                Err(e) => return Err(e.into()),
            }
        }

        let best = match select_best_frame(&candidates, pipeline.config().min_face_confidence) {
            Ok(best) => best,
            // Every candidate failed and at least one was a presentation attack: report the
            // PAD rejection rather than a generic quality failure (fail closed, nothing stored).
            Err(e) => {
                return Err(last_pad_error
                    .or(no_colour_error)
                    .map_or(e, EnrollmentCliError::from))
            }
        };
        let best_output = outputs
            .get(best.frame_idx)
            .and_then(|opt| opt.as_ref())
            .ok_or_else(|| {
                EnrollmentCliError::Internal(
                    "Internal error retrieving best evaluated frame".to_string(),
                )
            })?;

        let embedding_dim = best_output.embedding.len();
        let valid_candidates = candidates
            .iter()
            .filter(|c| {
                c.detections.len() == 1
                    && c.detections
                        .first()
                        .map(|d| d.score >= pipeline.config().min_face_confidence)
                        .unwrap_or(false)
            })
            .count();

        let summary = EnrollmentSummary {
            uid,
            frames_evaluated: frames_to_capture,
            valid_candidates,
            pad_rejections,
            best_score: best.score,
            embedding_dim,
            model_id: model_id.clone(),
            model_version: args.model_version.clone(),
            model_overridden: model_id != MODEL_ID_EMBEDDING
                || args.model_version != EMBEDDING_MODEL_VERSION,
            already_enrolled,
            match_threshold: pipeline.config().match_threshold,
            pad_threshold: pipeline.config().pad_threshold,
            threshold_source: self.threshold_source.clone(),
        };

        // `--yes` is the explicit consent to replace an existing template; otherwise the
        // prompt shows `summary.already_enrolled` before the administrator confirms.
        if !args.yes && !prompt_confirm(&summary) {
            return Err(EnrollmentCliError::Cancelled);
        }

        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let mut template = BiometricTemplate::new(
            uid,
            model_id.clone(),
            args.model_version.clone(),
            timestamp,
            Zeroizing::new(best_output.embedding.as_slice().to_vec()),
        )?
        // The pipeline refused every picture without colour, unless a developer allowed them.
        .with_colour_camera(!pipeline.config().allow_monochrome);
        if let Some(name) = account.as_deref() {
            template = template.with_account(name)?;
        }

        if args.yes || already_enrolled {
            // Explicit consent to replace: `--yes`, or a confirmation that showed
            // `summary.already_enrolled`.
            self.store.enroll_with_presence_default(&template)?;
        } else {
            // GitHub #312 (STO-NEW-2): the administrator confirmed a first enrollment. A
            // template created by another tool since the `exists` check above (during the
            // capture or while the prompt was open) is never replaced: the check and the
            // write run under one store lock.
            match self.store.enroll_if_absent_with_presence_default(&template) {
                Ok(()) => {}
                Err(soos_biometric_store::BiometricStoreError::AlreadyEnrolled(uid)) => {
                    return Err(EnrollmentCliError::AlreadyEnrolled(uid));
                }
                Err(e) => return Err(e.into()),
            }
        }

        self.audit_write(TemplateAuditOp::Enroll, uid, account, already_enrolled);

        Ok(EnrollmentOutcome {
            uid,
            frames_evaluated: frames_to_capture,
            best_score: best.score,
            embedding_dim,
            model_id,
            model_version: args.model_version.clone(),
            replaced_existing: already_enrolled,
        })
    }

    /// Diagnostic one-shot verification reporting match score, face count, PAD, and latency.
    pub fn verify(
        &self,
        args: &VerifyArgs,
    ) -> Result<DiagnosticVerificationReport, EnrollmentCliError> {
        check_privileges(self.require_root)?;

        let pipeline = self
            .pipeline
            .as_ref()
            .ok_or(EnrollmentCliError::PipelineNotInitialized)?;

        let uid = resolve_target_uid(args.uid, args.username.as_deref())?;

        let template = self
            .store
            .get(uid)?
            .ok_or(EnrollmentCliError::NotEnrolled(uid))?;

        // Refuse a template of another embedding model or length before any capture
        // (GitHub #278): embeddings of two models are never compared.
        if !soos_inference_ort::template_matches_model(
            self.embedding_model_id(),
            pipeline.embedding_dimension(),
            &template.model_id,
            template.embedding.len(),
        ) {
            return Err(EnrollmentCliError::TemplateModelMismatch {
                uid,
                template_model_id: template.model_id.clone(),
                template_dimension: template.embedding.len(),
            });
        }

        let start_total = Instant::now();

        // 1. Frame capture
        let start_cap = Instant::now();
        let frame = self.acquire_frame()?;
        let capture_ms = start_cap.elapsed().as_secs_f64() * 1000.0;

        // 2. Vision processing
        let start_pipe = Instant::now();
        let process_res = pipeline.process_frame(&frame);
        let pipeline_ms = start_pipe.elapsed().as_secs_f64() * 1000.0;

        let threshold = pipeline.config().match_threshold;
        let pad_threshold = pipeline
            .config()
            .effective_pad_threshold(PadInputModality::for_frame(&frame));

        match process_res {
            Ok(output) => {
                let start_match = Instant::now();
                let score =
                    cosine_similarity(template.embedding.as_slice(), output.embedding.as_slice())?;
                let matching_ms = start_match.elapsed().as_secs_f64() * 1000.0;
                let total_ms = start_total.elapsed().as_secs_f64() * 1000.0;

                let verdict = if score >= threshold {
                    Verdict::Allow
                } else {
                    Verdict::Deny
                };

                Ok(DiagnosticVerificationReport {
                    uid,
                    verdict,
                    match_score: score,
                    match_threshold: threshold,
                    threshold_source: self.threshold_source.clone(),
                    face_count: 1,
                    pad_result: "PASSED".to_string(),
                    pad_score: Some(output.pad_result.score),
                    pad_threshold: Some(pad_threshold),
                    latency: LatencyBreakdown {
                        capture_ms,
                        pipeline_ms,
                        matching_ms,
                        total_ms,
                    },
                })
            }
            Err(VisionError::NoFaceDetected) => {
                let total_ms = start_total.elapsed().as_secs_f64() * 1000.0;
                Ok(DiagnosticVerificationReport {
                    uid,
                    verdict: Verdict::Deny,
                    match_score: 0.0,
                    match_threshold: threshold,
                    threshold_source: self.threshold_source.clone(),
                    face_count: 0,
                    pad_result: "NO_FACE".to_string(),
                    pad_score: None,
                    pad_threshold: None,
                    latency: LatencyBreakdown {
                        capture_ms,
                        pipeline_ms,
                        matching_ms: 0.0,
                        total_ms,
                    },
                })
            }
            Err(VisionError::MultipleFacesDetected { count }) => {
                let total_ms = start_total.elapsed().as_secs_f64() * 1000.0;
                Ok(DiagnosticVerificationReport {
                    uid,
                    verdict: Verdict::Deny,
                    match_score: 0.0,
                    match_threshold: threshold,
                    threshold_source: self.threshold_source.clone(),
                    face_count: count,
                    pad_result: "MULTIPLE_FACES".to_string(),
                    pad_score: None,
                    pad_threshold: None,
                    latency: LatencyBreakdown {
                        capture_ms,
                        pipeline_ms,
                        matching_ms: 0.0,
                        total_ms,
                    },
                })
            }
            Err(VisionError::FaceBelowConfidence { confidence, .. }) => {
                let total_ms = start_total.elapsed().as_secs_f64() * 1000.0;
                Ok(DiagnosticVerificationReport {
                    uid,
                    verdict: Verdict::Deny,
                    match_score: 0.0,
                    match_threshold: threshold,
                    threshold_source: self.threshold_source.clone(),
                    face_count: 1,
                    pad_result: format!("LOW_CONFIDENCE({confidence:.2})"),
                    pad_score: None,
                    pad_threshold: None,
                    latency: LatencyBreakdown {
                        capture_ms,
                        pipeline_ms,
                        matching_ms: 0.0,
                        total_ms,
                    },
                })
            }
            // A presentation attack is a diagnostic Deny verdict with its PAD score,
            // never a generic error (GitHub #216 / PAD-11).
            Err(VisionError::PadFailed {
                score,
                threshold: applied,
            }) => {
                let total_ms = start_total.elapsed().as_secs_f64() * 1000.0;
                Ok(DiagnosticVerificationReport {
                    uid,
                    verdict: Verdict::Deny,
                    match_score: 0.0,
                    match_threshold: threshold,
                    threshold_source: self.threshold_source.clone(),
                    face_count: 1,
                    pad_result: format!("SPOOF(score={score:.3}, threshold={applied:.2})"),
                    pad_score: Some(score),
                    pad_threshold: Some(applied),
                    latency: LatencyBreakdown {
                        capture_ms,
                        pipeline_ms,
                        matching_ms: 0.0,
                        total_ms,
                    },
                })
            }
            // The fail-closed IR gate rejected the crop before the PAD model ran.
            Err(VisionError::IrLivenessGateFailed { reason }) => {
                let total_ms = start_total.elapsed().as_secs_f64() * 1000.0;
                Ok(DiagnosticVerificationReport {
                    uid,
                    verdict: Verdict::Deny,
                    match_score: 0.0,
                    match_threshold: threshold,
                    threshold_source: self.threshold_source.clone(),
                    face_count: 1,
                    pad_result: format!("IR_GATE_REJECTED({reason})"),
                    pad_score: None,
                    pad_threshold: Some(pad_threshold),
                    latency: LatencyBreakdown {
                        capture_ms,
                        pipeline_ms,
                        matching_ms: 0.0,
                        total_ms,
                    },
                })
            }
            // A face in a picture without colour (ADR 2026-12-26): no model ran.
            Err(VisionError::NoColour) => {
                let total_ms = start_total.elapsed().as_secs_f64() * 1000.0;
                Ok(DiagnosticVerificationReport {
                    uid,
                    verdict: Verdict::Deny,
                    match_score: 0.0,
                    match_threshold: threshold,
                    threshold_source: self.threshold_source.clone(),
                    face_count: 1,
                    pad_result: "NO_COLOUR".to_string(),
                    pad_score: None,
                    pad_threshold: None,
                    latency: LatencyBreakdown {
                        capture_ms,
                        pipeline_ms,
                        matching_ms: 0.0,
                        total_ms,
                    },
                })
            }
            // The pre-PAD quality gate (GitHub #218) rejected the face before PAD ran: a
            // diagnostic Deny naming the gate, never a generic error (GitHub #285).
            Err(VisionError::FaceTooSmall {
                width_px,
                min_width_px,
            }) => {
                let total_ms = start_total.elapsed().as_secs_f64() * 1000.0;
                Ok(DiagnosticVerificationReport {
                    uid,
                    verdict: Verdict::Deny,
                    match_score: 0.0,
                    match_threshold: threshold,
                    threshold_source: self.threshold_source.clone(),
                    face_count: 1,
                    pad_result: format!(
                        "FACE_TOO_SMALL(width={width_px:.1}px, min={min_width_px:.1}px)"
                    ),
                    pad_score: None,
                    pad_threshold: None,
                    latency: LatencyBreakdown {
                        capture_ms,
                        pipeline_ms,
                        matching_ms: 0.0,
                        total_ms,
                    },
                })
            }
            Err(VisionError::FaceBlurred {
                sharpness,
                min_sharpness,
            }) => {
                let total_ms = start_total.elapsed().as_secs_f64() * 1000.0;
                Ok(DiagnosticVerificationReport {
                    uid,
                    verdict: Verdict::Deny,
                    match_score: 0.0,
                    match_threshold: threshold,
                    threshold_source: self.threshold_source.clone(),
                    face_count: 1,
                    pad_result: format!(
                        "FACE_BLURRED(sharpness={sharpness:.1}, min={min_sharpness:.1})"
                    ),
                    pad_score: None,
                    pad_threshold: None,
                    latency: LatencyBreakdown {
                        capture_ms,
                        pipeline_ms,
                        matching_ms: 0.0,
                        total_ms,
                    },
                })
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Deletes an enrolled biometric template with interactive confirmation and secure erasure.
    pub fn delete(
        &self,
        args: &DeleteArgs,
        mut prompt_confirm: impl FnMut(u32) -> bool,
    ) -> Result<bool, EnrollmentCliError> {
        check_privileges(self.require_root)?;

        let uid = resolve_target_uid(args.uid, args.username.as_deref())?;

        if !self.store.exists(uid)? {
            return Err(EnrollmentCliError::NotEnrolled(uid));
        }

        if !args.yes && !prompt_confirm(uid) {
            return Err(EnrollmentCliError::Cancelled);
        }

        if self.store.delete(uid)? {
            self.audit_write(TemplateAuditOp::Delete, uid, None, false);
        }
        Ok(true)
    }

    /// Whether presence auto-unlock may serve the target user (`soos-enroll presence status`).
    ///
    /// # Errors
    ///
    /// Root is required; [`EnrollmentCliError::NotEnrolled`] when the user has no template.
    pub fn presence_status(
        &self,
        args: &PresenceTargetArgs,
    ) -> Result<(u32, bool), EnrollmentCliError> {
        check_privileges(self.require_root)?;
        let uid = resolve_target_uid(args.uid, args.username.as_deref())?;
        if !self.store.exists(uid)? {
            return Err(EnrollmentCliError::NotEnrolled(uid));
        }
        Ok((uid, self.store.presence_enabled(uid)))
    }

    /// Opts the target user in (`enabled`) or out of presence auto-unlock (`soos-enroll
    /// presence on|off`), audited. Idempotent.
    ///
    /// # Errors
    ///
    /// Root is required; [`EnrollmentCliError::NotEnrolled`] when the user has no template.
    pub fn set_presence(
        &self,
        args: &PresenceTargetArgs,
        enabled: bool,
    ) -> Result<u32, EnrollmentCliError> {
        check_privileges(self.require_root)?;
        let uid = resolve_target_uid(args.uid, args.username.as_deref())?;
        if !self.store.exists(uid)? {
            return Err(EnrollmentCliError::NotEnrolled(uid));
        }
        self.store.set_presence_enabled(uid, enabled)?;
        let op = if enabled {
            TemplateAuditOp::PresenceOn
        } else {
            TemplateAuditOp::PresenceOff
        };
        self.audit_write(op, uid, None, false);
        Ok(uid)
    }

    /// Lists all currently enrolled UIDs and metadata.
    pub fn list(&self, _args: &ListArgs) -> Result<Vec<EnrolledUserSummary>, EnrollmentCliError> {
        check_privileges(self.require_root)?;

        let uids = self.store.list_enrolled()?;
        let mut summaries = Vec::with_capacity(uids.len());

        for uid in uids {
            if let Some(template) = self.store.get_metadata(uid)? {
                let username = match User::from_uid(Uid::from_raw(uid)) {
                    Ok(Some(u)) => u.name,
                    _ => uid.to_string(),
                };

                summaries.push(EnrolledUserSummary {
                    uid,
                    username,
                    model_id: template.model_id,
                    model_version: template.model_version,
                    enrollment_timestamp: template.enrollment_timestamp,
                    embedding_dim: template.embedding_dim,
                });
            }
        }

        summaries.sort_by_key(|s| s.uid);
        Ok(summaries)
    }

    /// Classifies the recorded account of every stored template against the current owner
    /// of its UID (GitHub #499, BSTO-01), sorted by UID. A lookup error counts as
    /// [`AccountBinding::NoAccount`]. Embeddings are never kept in memory.
    pub fn list_account_bindings(&self) -> Result<Vec<TemplateAccountStatus>, EnrollmentCliError> {
        check_privileges(self.require_root)?;
        let mut uids = self.store.list_enrolled()?;
        uids.sort_unstable();
        uids.dedup();
        let mut statuses = Vec::with_capacity(uids.len());
        for uid in uids {
            let Some(recorded) = self.store.get_template_account(uid)? else {
                continue;
            };
            let binding = match recorded.account.as_deref() {
                None => AccountBinding::Unbound,
                Some(name) => {
                    let current = (self.account_lookup)(uid).ok().flatten();
                    classify_account_binding(Some(name), current.as_deref())
                }
            };
            statuses.push(TemplateAccountStatus { uid, binding });
        }
        Ok(statuses)
    }

    /// The enrolled UIDs whose template does not record a colour enrolment (see
    /// [`format_colour_camera_notes`]).
    pub fn list_without_colour_camera(&self) -> Result<Vec<u32>, EnrollmentCliError> {
        check_privileges(self.require_root)?;
        Ok(self.store.uids_without_colour_camera()?)
    }

    /// Re-encrypts every legacy (v1) template and, when `evidence` is given, every legacy
    /// evidence snapshot with the AAD-bound v2 envelope (GitHub #287, owner decision
    /// 2026-10-01). With `--dry-run` nothing is written and the counts report what would be
    /// migrated.
    ///
    /// Requires root. The writes go through the stores' own atomic write paths; v2 files are
    /// never rewritten, so a second run reports zero migrated files. A per-file failure is
    /// counted and listed, never aborts the other files and leaves the file untouched; a
    /// failure of a whole store (for example an unlistable or symlinked directory) is reported
    /// the same way so the other store is still migrated. The summary carries counts, UIDs,
    /// paths and error messages only.
    pub fn migrate(
        &self,
        args: &MigrateArgs,
        evidence: Option<&EvidenceStore>,
    ) -> Result<MigrationSummary, EnrollmentCliError> {
        run_migration(args, Some(&self.store), evidence, self.require_root)
    }

    /// Imports and encrypts an existing biometric template into the biometric store.
    ///
    /// Equivalent to [`Self::import_with_overwrite`] without `--yes`: a file import onto an
    /// already enrolled user fails with [`EnrollmentCliError::AlreadyEnrolled`].
    pub fn import(&self, args: &ImportArgs) -> Result<EnrollmentOutcome, EnrollmentCliError> {
        self.import_with_overwrite(args, false)
    }

    /// Imports a template, replacing an existing one only when `allow_overwrite` (`--yes`).
    ///
    /// `--file -` ([`IMPORT_STDIN_PATH`]) reads the template from standard input (the GUI
    /// path, GitHub #156) through [`Self::import_with_overwrite_from_reader`]; any other value
    /// is read through [`read_import_file`], which requires the file to be owned by
    /// `PKEXEC_UID` when running under `pkexec`.
    ///
    /// # Errors
    ///
    /// [`EnrollmentCliError::AlreadyEnrolled`] when the import (file or stdin) targets an
    /// enrolled user and `allow_overwrite` is `false`; the input is not read and nothing is
    /// replaced (GitHub #237).
    pub fn import_with_overwrite(
        &self,
        args: &ImportArgs,
        allow_overwrite: bool,
    ) -> Result<EnrollmentOutcome, EnrollmentCliError> {
        if args.file.as_os_str() == IMPORT_STDIN_PATH {
            return self.import_with_overwrite_from_reader(
                args,
                allow_overwrite,
                std::io::stdin().lock(),
            );
        }
        self.refuse_unconfirmed_overwrite(args, allow_overwrite)?;
        let invoker = parse_pkexec_uid(std::env::var("PKEXEC_UID").ok().as_deref())?;
        let bytes = read_import_file(&args.file, invoker)?;
        self.store_imported(args, &bytes, allow_overwrite, false)
    }

    /// Imports a template read from `reader`, replacing an existing one only when
    /// `allow_overwrite` (`--yes`).
    ///
    /// The overwrite check runs before `reader` is touched, so a refused stdin import never
    /// consumes its input (GitHub #237).
    ///
    /// # Errors
    ///
    /// [`EnrollmentCliError::AlreadyEnrolled`] when the target user is enrolled and
    /// `allow_overwrite` is `false`; otherwise as [`Self::import_from_reader`].
    pub fn import_with_overwrite_from_reader<R: Read>(
        &self,
        args: &ImportArgs,
        allow_overwrite: bool,
        reader: R,
    ) -> Result<EnrollmentOutcome, EnrollmentCliError> {
        self.refuse_unconfirmed_overwrite(args, allow_overwrite)?;
        let bytes = read_import_input(reader)?;
        // The soos app sends its enrolments this way, and it refuses pictures without colour.
        self.store_imported(args, &bytes, allow_overwrite, true)
    }

    /// Checks privileges and refuses to replace an enrolled template without `--yes`.
    fn refuse_unconfirmed_overwrite(
        &self,
        args: &ImportArgs,
        allow_overwrite: bool,
    ) -> Result<(), EnrollmentCliError> {
        check_privileges(self.require_root)?;
        let uid = resolve_target_uid(args.uid, args.username.as_deref())?;
        if !allow_overwrite && self.store.exists(uid)? {
            return Err(EnrollmentCliError::AlreadyEnrolled(uid));
        }
        Ok(())
    }

    /// Imports a template read from `reader` (at most [`MAX_IMPORT_INPUT_BYTES`] bytes).
    ///
    /// Library entry point without overwrite gating: an existing template is replaced and the
    /// replacement is reported in [`EnrollmentOutcome::replaced_existing`]. The CLI never calls
    /// it directly; `soos-enroll import --file -` goes through
    /// [`Self::import_with_overwrite_from_reader`], which requires `--yes` to replace.
    ///
    /// # Errors
    ///
    /// [`EnrollmentCliError::InvalidImport`] when the input exceeds the bound, is not an
    /// [`IMPORT_EMBEDDING_DIM`]-value array of finite floats (JSON) or a valid CBOR template, or
    /// belongs to another embedding model than [`MODEL_ID_EMBEDDING`]; I/O and store errors
    /// otherwise. Nothing is stored on error.
    pub fn import_from_reader<R: Read>(
        &self,
        args: &ImportArgs,
        reader: R,
    ) -> Result<EnrollmentOutcome, EnrollmentCliError> {
        check_privileges(self.require_root)?;
        let bytes = read_import_input(reader)?;
        self.store_imported(args, &bytes, true, true)
    }

    /// Parses and stores an imported template. Without `allow_overwrite` the write goes
    /// through [`BiometricStore::enroll_if_absent`] (GitHub #291): the duplicate check and
    /// the write run under one store lock, so a template enrolled after the early
    /// [`Self::refuse_unconfirmed_overwrite`] check is never replaced and the import fails
    /// with [`EnrollmentCliError::AlreadyEnrolled`] instead. The colour mark is the one recorded in
    /// a CBOR template; a JSON array carries none, so `json_from_app` says it.
    fn store_imported(
        &self,
        args: &ImportArgs,
        bytes: &[u8],
        allow_overwrite: bool,
        json_from_app: bool,
    ) -> Result<EnrollmentOutcome, EnrollmentCliError> {
        let uid = resolve_target_uid(args.uid, args.username.as_deref())?;
        let mut colour_camera = json_from_app;
        let (embedding, model_id, model_version) =
            parse_import_payload(bytes, args, &mut colour_camera)?;

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let account = self.account_for(uid)?;
        let mut template =
            BiometricTemplate::new(uid, model_id.clone(), model_version.clone(), now, embedding)?
                .with_colour_camera(colour_camera);
        if let Some(name) = account.as_deref() {
            template = template.with_account(name)?;
        }

        let replaced_existing = if allow_overwrite {
            let existed = self.store.exists(uid)?;
            self.store.enroll_with_presence_default(&template)?;
            existed
        } else {
            match self.store.enroll_if_absent_with_presence_default(&template) {
                Ok(()) => false,
                Err(soos_biometric_store::BiometricStoreError::AlreadyEnrolled(uid)) => {
                    return Err(EnrollmentCliError::AlreadyEnrolled(uid));
                }
                Err(e) => return Err(e.into()),
            }
        };

        self.audit_write(TemplateAuditOp::Import, uid, account, replaced_existing);

        Ok(EnrollmentOutcome {
            uid,
            frames_evaluated: 1,
            best_score: 1.0,
            embedding_dim: IMPORT_EMBEDDING_DIM,
            model_id,
            model_version,
            replaced_existing,
        })
    }

    /// Captures a frame, runs face detection, and writes an HTML debug report.
    ///
    /// The report is created atomically (`O_EXCL | O_NOFOLLOW`, mode `0600`) at the
    /// resolved output path; a pre-existing file or symbolic link is refused. The raw
    /// camera frame is biometric data and is embedded only when `args.embed_frame` is
    /// set; otherwise the report carries detection geometry only. Detector failures are
    /// propagated so that a broken model is never reported as "zero faces".
    pub fn debug_vision(&self, args: &DebugVisionArgs) -> Result<PathBuf, EnrollmentCliError> {
        check_privileges(self.require_root)?;

        let pipeline = self
            .pipeline
            .as_ref()
            .ok_or(EnrollmentCliError::PipelineNotInitialized)?;

        // Validate the destination before touching the camera so that a bad path
        // fails fast and no frame is captured for nothing.
        let out_path = resolve_debug_report_path(args.output.as_deref())?;

        let frame = self.acquire_frame()?;

        let rgb = Zeroizing::new(
            soos_vision::color::convert_to_rgb(
                &frame.data,
                frame.width,
                frame.height,
                frame.format,
            )
            .map_err(|e| EnrollmentCliError::Internal(e.to_string()))?,
        );

        let detections = pipeline
            .detector()
            .detect(&rgb, frame.width, frame.height)?;

        let embedded_frame = args
            .embed_frame
            .then(|| Zeroizing::new(base64_encode(&rgb)));
        let html = generate_html_report(
            frame.width,
            frame.height,
            embedded_frame.as_deref().map(String::as_str),
            &detections,
        );

        write_debug_report(&out_path, &html)?;

        Ok(out_path)
    }

    /// Measures the owner's face ratio over `args.frames` distinct camera frames and suggests
    /// a `[presence] min_face_ratio` (GitHub #766, [`crate::distance_calibration`]).
    ///
    /// Each frame is converted, run through the loaded face detector only (no PAD, no
    /// embedding) and reduced to one ratio or nothing; the RGB copy is zeroized on drop and
    /// no ratio leaves this function except through the rounded-down suggestion. Nothing is
    /// written to disk.
    ///
    /// # Errors
    ///
    /// [`EnrollmentCliError::RootRequired`], [`EnrollmentCliError::InvalidCalibrationFrames`]
    /// (outside `MIN_CALIBRATION_FRAMES..=MAX_CALIBRATION_FRAMES`),
    /// [`EnrollmentCliError::PipelineNotInitialized`], any camera, conversion or detector
    /// error (a broken detector is never read as "no face"), and the errors of
    /// [`crate::distance_calibration::suggest_min_face_ratio`].
    pub fn calibrate_distance(
        &self,
        args: &CalibrateDistanceArgs,
    ) -> Result<DistanceCalibration, EnrollmentCliError> {
        check_privileges(self.require_root)?;
        if !(MIN_CALIBRATION_FRAMES..=MAX_CALIBRATION_FRAMES).contains(&args.frames) {
            return Err(EnrollmentCliError::InvalidCalibrationFrames);
        }
        let pipeline = self
            .pipeline
            .as_ref()
            .ok_or(EnrollmentCliError::PipelineNotInitialized)?;
        let min_confidence = pipeline.config().min_face_confidence;

        let frames = usize::try_from(args.frames)
            .map_err(|_| EnrollmentCliError::InvalidCalibrationFrames)?;
        let mut ratios: Vec<f32> = Vec::with_capacity(frames);
        let mut previous_sequence: Option<u64> = None;
        for _ in 0..frames {
            let frame = self.acquire_frame_after(previous_sequence)?;
            previous_sequence = Some(frame.sequence);
            let rgb = Zeroizing::new(
                soos_vision::color::convert_to_rgb(
                    &frame.data,
                    frame.width,
                    frame.height,
                    frame.format,
                )
                .map_err(|e| EnrollmentCliError::Internal(e.to_string()))?,
            );
            let detections = pipeline
                .detector()
                .detect(&rgb, frame.width, frame.height)?;
            if let Some(ratio) = frame_face_ratio(&detections, frame.width, min_confidence) {
                ratios.push(ratio);
            }
        }
        suggest_min_face_ratio(&ratios, frames)
    }

    /// Records the owner's head pose over `args.frames` distinct camera frames while they look
    /// at the screen and suggests a `[presence] attention*` window (GitHub #686,
    /// [`crate::attention_calibration`]).
    ///
    /// Each frame is converted, run through the loaded face detector only (no PAD, no
    /// embedding) and reduced to one 5-point head pose or nothing; the RGB copy is zeroized on
    /// drop and no pose leaves this function except through the suggested window. Nothing is
    /// written to disk.
    ///
    /// # Errors
    ///
    /// [`EnrollmentCliError::RootRequired`], [`EnrollmentCliError::InvalidCalibrationFrames`]
    /// (outside `MIN_CALIBRATION_FRAMES..=MAX_CALIBRATION_FRAMES`),
    /// [`EnrollmentCliError::PipelineNotInitialized`], any camera, conversion or detector
    /// error, [`EnrollmentCliError::CalibrationInsufficientFrames`] with too few pose samples
    /// and [`EnrollmentCliError::AttentionCalibration`] for the other refusals of
    /// [`soos_policy::suggest_attention_window`].
    pub fn calibrate_attention(
        &self,
        args: &CalibrateAttentionArgs,
    ) -> Result<AttentionWindowCalibration, EnrollmentCliError> {
        check_privileges(self.require_root)?;
        if !(MIN_CALIBRATION_FRAMES..=MAX_CALIBRATION_FRAMES).contains(&args.frames) {
            return Err(EnrollmentCliError::InvalidCalibrationFrames);
        }
        let pipeline = self
            .pipeline
            .as_ref()
            .ok_or(EnrollmentCliError::PipelineNotInitialized)?;
        let min_confidence = pipeline.config().min_face_confidence;

        let frames = usize::try_from(args.frames)
            .map_err(|_| EnrollmentCliError::InvalidCalibrationFrames)?;
        let mut poses: Vec<soos_policy::AttentionPose> = Vec::with_capacity(frames);
        let mut previous_sequence: Option<u64> = None;
        for _ in 0..frames {
            let frame = self.acquire_frame_after(previous_sequence)?;
            previous_sequence = Some(frame.sequence);
            let rgb = Zeroizing::new(
                soos_vision::color::convert_to_rgb(
                    &frame.data,
                    frame.width,
                    frame.height,
                    frame.format,
                )
                .map_err(|e| EnrollmentCliError::Internal(e.to_string()))?,
            );
            let detections = pipeline
                .detector()
                .detect(&rgb, frame.width, frame.height)?;
            if let Some(pose) = frame_head_pose(&detections, min_confidence) {
                poses.push(pose);
            }
        }
        match soos_policy::suggest_attention_window(&poses) {
            Ok(suggestion) => Ok(AttentionWindowCalibration {
                suggestion,
                evaluated_frames: frames,
            }),
            Err(soos_policy::AttentionCalibrationError::TooFewSamples { samples }) => {
                Err(EnrollmentCliError::CalibrationInsufficientFrames {
                    evaluated: frames,
                    usable: samples,
                })
            }
            Err(refusal) => Err(EnrollmentCliError::AttentionCalibration(refusal)),
        }
    }
}

/// Upper bound on any `import` input, from standard input or from a file (64 KiB).
///
/// A 128-value JSON float array or CBOR template is well below 16 KiB.
pub const MAX_IMPORT_INPUT_BYTES: usize = 64 * 1024;

/// `--file` value selecting standard input for `import` (GitHub #156).
pub const IMPORT_STDIN_PATH: &str = "-";

/// Embedding dimension accepted by `import`: the shipped model's (128, SFace, GitHub #278).
pub const IMPORT_EMBEDDING_DIM: usize = soos_inference_ort::EMBEDDING_DIMENSION;

/// Parses the `PKEXEC_UID` environment value set by `pkexec` for the invoking user.
///
/// # Errors
///
/// [`EnrollmentCliError::InvalidImport`] when the value is present but not a decimal UID.
pub fn parse_pkexec_uid(value: Option<&str>) -> Result<Option<u32>, EnrollmentCliError> {
    match value {
        None => Ok(None),
        Some(raw) if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) => raw
            .parse::<u32>()
            .map(Some)
            .map_err(|_| EnrollmentCliError::InvalidImport("PKEXEC_UID is out of range".into())),
        Some(_) => Err(EnrollmentCliError::InvalidImport(
            "PKEXEC_UID is not a decimal user ID".into(),
        )),
    }
}

/// Reads at most [`MAX_IMPORT_INPUT_BYTES`] from `reader` into a zeroizing buffer.
///
/// The bound is enforced while reading (`Read::take`), so an endless input never grows the
/// buffer beyond the cap plus one byte.
fn read_import_input<R: Read>(reader: R) -> Result<Zeroizing<Vec<u8>>, EnrollmentCliError> {
    let cap = u64::try_from(MAX_IMPORT_INPUT_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let mut buf = Zeroizing::new(Vec::new());
    reader.take(cap).read_to_end(&mut buf)?;
    if buf.len() > MAX_IMPORT_INPUT_BYTES {
        return Err(EnrollmentCliError::InvalidImport(format!(
            "input exceeds {MAX_IMPORT_INPUT_BYTES} bytes"
        )));
    }
    Ok(buf)
}

/// Opens an `import` input file safely and reads it into a zeroizing buffer.
///
/// The file is opened with `O_NOFOLLOW | O_CLOEXEC` and checked on the open descriptor
/// (no TOCTOU window): it must be a regular file of at most [`MAX_IMPORT_INPUT_BYTES`]
/// bytes and, when `expected_owner` is set (the `PKEXEC_UID` of the invoking user), owned
/// by that user, so a `pkexec` caller cannot make root import someone else's file.
///
/// # Errors
///
/// [`EnrollmentCliError::InvalidImport`] on a symlink, a non-regular file, an oversized
/// file or an owner mismatch; [`EnrollmentCliError::Io`] when the file cannot be opened.
pub fn read_import_file(
    path: &Path,
    expected_owner: Option<u32>,
) -> Result<Zeroizing<Vec<u8>>, EnrollmentCliError> {
    use std::os::unix::fs::MetadataExt;

    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| {
            if e.raw_os_error() == Some(libc::ELOOP) {
                EnrollmentCliError::InvalidImport("input file is a symbolic link".into())
            } else {
                EnrollmentCliError::Io(e)
            }
        })?;
    let meta = file.metadata()?;
    if !meta.file_type().is_file() {
        return Err(EnrollmentCliError::InvalidImport(
            "input is not a regular file".into(),
        ));
    }
    if meta.len() > u64::try_from(MAX_IMPORT_INPUT_BYTES).unwrap_or(u64::MAX) {
        return Err(EnrollmentCliError::InvalidImport(format!(
            "input file exceeds {MAX_IMPORT_INPUT_BYTES} bytes"
        )));
    }
    if let Some(owner) = expected_owner {
        if meta.uid() != owner {
            return Err(EnrollmentCliError::InvalidImport(
                "input file is not owned by the invoking user (PKEXEC_UID)".into(),
            ));
        }
    }
    read_import_input(file)
}

/// Decodes a JSON float array for `import` into a zeroizing buffer reserved once at
/// [`IMPORT_EMBEDDING_DIM`] values. The buffer never grows (so no reallocation leaves an
/// unzeroized copy): values beyond the dimension are counted but not stored. Returns the
/// stored values and the total number of array elements, or `None` when `bytes` is not
/// exactly one JSON array of numbers.
#[must_use]
pub fn decode_json_embedding(bytes: &[u8]) -> Option<(Zeroizing<Vec<f32>>, usize)> {
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let decoded = serde::Deserializer::deserialize_seq(&mut de, BoundedEmbeddingVisitor).ok()?;
    de.end().ok()?;
    Some(decoded)
}

/// Visitor of [`decode_json_embedding`].
struct BoundedEmbeddingVisitor;

impl<'de> serde::de::Visitor<'de> for BoundedEmbeddingVisitor {
    type Value = (Zeroizing<Vec<f32>>, usize);

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON array of floats")
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut values = Zeroizing::new(Vec::new());
        values
            .try_reserve_exact(IMPORT_EMBEDDING_DIM)
            .map_err(|_| <A::Error as serde::de::Error>::custom("embedding allocation failed"))?;
        let mut count = 0_usize;
        while let Some(value) = seq.next_element::<f32>()? {
            if values.len() < IMPORT_EMBEDDING_DIM {
                values.push(value);
            }
            count = count.saturating_add(1);
        }
        Ok((values, count))
    }
}

/// Decodes an `import` payload: a JSON array of finite floats, or a CBOR template.
///
/// Returns the zeroizing embedding with its model identifier and version (from `args` for
/// JSON, from the template for CBOR), and sets `colour_camera` to the mark a CBOR template
/// records; a JSON array has none and leaves it unchanged. Values are never echoed in errors.
fn parse_import_payload(
    bytes: &[u8],
    args: &ImportArgs,
    colour_camera: &mut bool,
) -> Result<(Zeroizing<Vec<f32>>, String, String), EnrollmentCliError> {
    let (embedding, count, model_id, model_version) =
        if let Some((parsed, count)) = decode_json_embedding(bytes) {
            (
                parsed,
                count,
                args.model_id.clone(),
                args.model_version.clone(),
            )
        } else if let Ok(template) = BiometricTemplate::from_cbor(bytes) {
            *colour_camera = template.colour_camera;
            (
                template.embedding.clone(),
                template.embedding.len(),
                template.model_id.clone(),
                template.model_version.clone(),
            )
        } else {
            return Err(EnrollmentCliError::InvalidImport(
                "input is neither a JSON float array nor a CBOR BiometricTemplate".into(),
            ));
        };

    // Only templates of the loaded embedding model are importable (owner decision
    // 2026-10-01, GitHub #278): embeddings of two models are not convertible.
    if model_id != MODEL_ID_EMBEDDING {
        let shown = soos_camera_v4l::diagnostics::sanitize_display_text(&model_id);
        return Err(EnrollmentCliError::InvalidImport(format!(
            "template model '{shown}' is not the loaded embedding model \
             '{MODEL_ID_EMBEDDING}'; re-enroll with `soos-enroll enroll` instead"
        )));
    }
    validate_model_version(&model_version)?;
    if count != IMPORT_EMBEDDING_DIM || embedding.len() != IMPORT_EMBEDDING_DIM {
        return Err(EnrollmentCliError::InvalidImport(format!(
            "invalid embedding dimension: expected {IMPORT_EMBEDDING_DIM}, found {count}"
        )));
    }
    if !embedding.iter().all(|v| v.is_finite()) {
        return Err(EnrollmentCliError::InvalidImport(
            "embedding contains non-finite values".into(),
        ));
    }
    Ok((embedding, model_id, model_version))
}

/// Default root-only directory receiving `debug-vision` reports.
pub const DEFAULT_DEBUG_REPORT_DIR: &str = "/var/lib/soos/debug";

/// Mode applied when `DEFAULT_DEBUG_REPORT_DIR` is created.
pub const DEBUG_REPORT_DIR_MODE: u32 = 0o700;

/// Mode of every report file written by `debug-vision`.
pub const DEBUG_REPORT_FILE_MODE: u32 = 0o600;

/// Ensures the report directory exists as a real directory.
///
/// A missing directory is created with `DEBUG_REPORT_DIR_MODE` (non-recursively, so
/// the parent must already exist). A pre-existing directory is accepted as is: its
/// mode is never rewritten. A symbolic link or a non-directory at `dir` is refused.
pub fn ensure_debug_report_dir(dir: &Path) -> Result<(), EnrollmentCliError> {
    match std::fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_symlink() => Err(EnrollmentCliError::DebugReportRefused {
            path: dir.to_path_buf(),
            reason: "report directory is a symbolic link".to_string(),
        }),
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(EnrollmentCliError::DebugReportRefused {
            path: dir.to_path_buf(),
            reason: "report directory path exists but is not a directory".to_string(),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::DirBuilder::new()
                .mode(DEBUG_REPORT_DIR_MODE)
                .create(dir)?;
            Ok(())
        }
        Err(e) => Err(EnrollmentCliError::Io(e)),
    }
}

/// Resolves the report path from the optional explicit `--output`.
///
/// An explicit path must be absolute, free of `..` components and under a permitted
/// FHS prefix (`validate_fhs_path`). Without an explicit path, a timestamped file name
/// under `DEFAULT_DEBUG_REPORT_DIR` is used and that root-only directory is prepared.
pub fn resolve_debug_report_path(output: Option<&Path>) -> Result<PathBuf, EnrollmentCliError> {
    if let Some(explicit) = output {
        let clean = validate_fhs_path(explicit)?;
        if clean.file_name().is_none() || clean.parent().is_none() {
            return Err(EnrollmentCliError::InvalidPath(format!(
                "Debug report path '{}' must name a file",
                clean.display()
            )));
        }
        return Ok(clean);
    }

    let dir = PathBuf::from(DEFAULT_DEBUG_REPORT_DIR);
    ensure_debug_report_dir(&dir)?;

    let unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(dir.join(format!(
        "soos-debug-{}-{}.html",
        unix_secs,
        std::process::id()
    )))
}

/// Opens `parent` (the directory of the debug report `path`) component by component with
/// `O_PATH | O_DIRECTORY | O_NOFOLLOW`, each step relative to the previous descriptor through
/// `/proc/self/fd`, so no component can be a symbolic link and no component can be swapped
/// after its check (GitHub #526, ENRL-03). The pinned directory must be owned by the
/// effective user and not writable by its group or others.
fn open_pinned_report_dir(path: &Path, parent: &Path) -> Result<File, EnrollmentCliError> {
    use std::os::unix::fs::MetadataExt;

    let refuse = |reason: &str| EnrollmentCliError::DebugReportRefused {
        path: path.to_path_buf(),
        reason: reason.to_string(),
    };
    let open_dir = |p: &Path| {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(p)
    };
    if !parent.is_absolute() {
        return Err(refuse("output directory is not an absolute path"));
    }
    let mut dir = open_dir(Path::new("/")).map_err(EnrollmentCliError::Io)?;
    for component in parent.components() {
        match component {
            std::path::Component::RootDir => {}
            std::path::Component::Normal(name) => {
                let mut next = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()));
                next.push(name);
                dir = open_dir(&next).map_err(|e| match e.raw_os_error() {
                    Some(libc::ELOOP) | Some(libc::ENOTDIR) => refuse(
                        "a component of the output path is a symbolic link or not a directory",
                    ),
                    _ => EnrollmentCliError::Io(e),
                })?;
            }
            _ => {
                return Err(refuse(
                    "output path must not contain '.' or '..' components",
                ))
            }
        }
    }
    let meta = dir.metadata()?;
    if !meta.is_dir() {
        return Err(refuse("parent path is not a directory"));
    }
    if meta.uid() != nix::unistd::geteuid().as_raw() {
        return Err(refuse(
            "output directory is not owned by the effective user",
        ));
    }
    if meta.mode() & 0o022 != 0 {
        return Err(refuse(
            "output directory is writable by its group or by others",
        ));
    }
    Ok(dir)
}

/// Writes the report to `path` with fail-closed filesystem semantics.
///
/// The parent must be a real directory (a symbolic link is refused), nothing may
/// already exist at `path` (regular file, symbolic link or anything else), and the file
/// is created with `O_CREAT | O_EXCL | O_NOFOLLOW` and mode `DEBUG_REPORT_FILE_MODE`
/// in a single `open(2)` call, so a concurrently planted symbolic link cannot be
/// followed and no pre-existing file is ever truncated.
pub fn write_debug_report(path: &Path, html: &str) -> Result<(), EnrollmentCliError> {
    let parent = path
        .parent()
        .ok_or_else(|| EnrollmentCliError::DebugReportRefused {
            path: path.to_path_buf(),
            reason: "output path has no parent directory".to_string(),
        })?;
    match std::fs::symlink_metadata(parent) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(EnrollmentCliError::DebugReportRefused {
                path: path.to_path_buf(),
                reason: "parent directory is a symbolic link".to_string(),
            });
        }
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            return Err(EnrollmentCliError::DebugReportRefused {
                path: path.to_path_buf(),
                reason: "parent path is not a directory".to_string(),
            });
        }
        Err(e) => return Err(EnrollmentCliError::Io(e)),
    }

    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(EnrollmentCliError::DebugReportRefused {
                path: path.to_path_buf(),
                reason: "output path is a symbolic link".to_string(),
            });
        }
        Ok(_) => {
            return Err(EnrollmentCliError::DebugReportRefused {
                path: path.to_path_buf(),
                reason: "output path already exists; it is never overwritten".to_string(),
            });
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(EnrollmentCliError::Io(e)),
    }

    // GitHub #526: pin the parent without following any symbolic link in any component,
    // check it on the descriptor, then create the file relative to that descriptor.
    let file_name = path
        .file_name()
        .ok_or_else(|| EnrollmentCliError::DebugReportRefused {
            path: path.to_path_buf(),
            reason: "output path has no file name".to_string(),
        })?;
    let dir = open_pinned_report_dir(path, parent)?;
    let mut target = PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()));
    target.push(file_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(DEBUG_REPORT_FILE_MODE)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&target)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                EnrollmentCliError::DebugReportRefused {
                    path: path.to_path_buf(),
                    reason: "output path appeared concurrently; it is never overwritten"
                        .to_string(),
                }
            } else {
                EnrollmentCliError::Io(e)
            }
        })?;
    file.write_all(html.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

/// Opens the template store of a command that may write it (GitHub #635).
///
/// Takes the shared key lock ([`KeyLock::acquire_shared`], waiting at most
/// [`STORE_LOCK_TIMEOUT`]) **before** the key is read and keeps it attached to the returned
/// store, so `soos-enroll rekey` cannot retire the key while the store is alive. Refuses an
/// unfinished rotation ([`BiometricStoreError::KeyRotationInProgress`]) and never mints a key
/// over existing templates ([`MasterKey::refuse_mint_over_data`]).
///
/// # Errors
///
/// [`EnrollmentCliError::BiometricStore`] for a held rotation lock, an unfinished rotation, a
/// missing key with templates present, an invalid key or store directory.
pub fn open_store_for_write(
    key_path: &Path,
    bio_dir: &Path,
) -> Result<BiometricStore, EnrollmentCliError> {
    let lock = acquire_store_key_lock(key_path)?;
    // GitHub #501: a sealed key is decrypted through systemd-creds; otherwise the part A path.
    let key = match sealed_store_key(key_path, &SystemdCreds::system())? {
        Some(key) => key,
        None => {
            MasterKey::refuse_mint_over_data(key_path, bio_dir)?;
            MasterKey::load_or_create(key_path)?
        }
    };
    Ok(BiometricStore::new(bio_dir, key)?.with_key_lock(lock))
}

/// [`open_store_for_write`] with an explicit [`CredentialSealer`] for a sealed key (GitHub
/// #501; a fake in tests). Same steps: shared key lock, sealed key or guarded plain load.
///
/// # Errors
///
/// As [`open_store_for_write`], plus `KeySealIncomplete` and sealed-key read errors.
pub fn open_store_for_write_with(
    key_path: &Path,
    bio_dir: &Path,
    sealer: &dyn CredentialSealer,
) -> Result<BiometricStore, EnrollmentCliError> {
    let lock = acquire_store_key_lock(key_path)?;
    let key = match sealed_store_key(key_path, sealer)? {
        Some(key) => key,
        None => {
            MasterKey::refuse_mint_over_data(key_path, bio_dir)?;
            MasterKey::load_or_create(key_path)?
        }
    };
    Ok(BiometricStore::new(bio_dir, key)?.with_key_lock(lock))
}

/// The master key decrypted from `<key>.cred` when the store is sealed (GitHub #501);
/// `None` for a plain or missing key. Both forms present is `KeySealIncomplete`.
fn sealed_store_key(
    key_path: &Path,
    sealer: &dyn CredentialSealer,
) -> Result<Option<MasterKey>, EnrollmentCliError> {
    Ok(unseal_key_if_sealed(key_path, sealer)?.map(|bytes| MasterKey::from_bytes(*bytes)))
}

/// Takes the shared key lock of a store build (waiting at most [`STORE_LOCK_TIMEOUT`]) and
/// refuses an unfinished rotation (GitHub #635). Called before any key is read.
pub fn acquire_store_key_lock(key_path: &Path) -> Result<KeyLock, EnrollmentCliError> {
    let lock = KeyLock::acquire_shared(&key_lock_path(key_path), STORE_LOCK_TIMEOUT)?;
    if rotation_pending(key_path) {
        return Err(BiometricStoreError::KeyRotationInProgress.into());
    }
    Ok(lock)
}

/// Builds an `EnrollmentService` initialized with only the biometric store (master key and templates).
///
/// Defers camera hardware access and ONNX model loading, making it safe and fast
/// for read-only / administrative commands (`list`, `delete`).
pub fn build_store_only(cli: &Cli) -> Result<EnrollmentService, EnrollmentCliError> {
    let raw_key_path = cli
        .key_file
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_KEY_PATH));
    let key_path = validate_fhs_path(&raw_key_path)?;

    let raw_bio_dir = cli
        .biometrics_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_BIOMETRICS_DIR));
    let bio_dir = validate_fhs_path(&raw_bio_dir)?;

    let store = Arc::new(open_store_for_write(&key_path, &bio_dir)?);

    Ok(EnrollmentService::new_store_only(store, true)
        .with_required_account(true)
        .with_audit_sink(AuditSink::system()))
}

/// Builds a full `EnrollmentService` with camera hardware streaming and all 4 ONNX models.
///
/// Required for biometric capture and comparison commands (`enroll`, `verify`). The notes
/// about `daemon.toml` are dropped; `soos-enroll` uses [`build_full_service_with_notes`].
pub fn build_full_service(cli: &Cli) -> Result<EnrollmentService, EnrollmentCliError> {
    build_full_service_with_notes(
        cli,
        Path::new(soos_camera_v4l::daemon_config::DEFAULT_DAEMON_CONFIG_PATH),
        &mut |_| {},
    )
}

/// [`build_full_service`] with the camera settings read from `config_path`, handing the notes
/// of that single read to `report_notes` (GitHub #291).
///
/// The camera device is resolved once through [`resolve_camera_device_from_config_reported`];
/// `report_notes` is called exactly once with that call's notes (an empty slice when the file
/// applies as written), before the device path is validated and before the camera or any
/// model is opened. The printed notes therefore always describe the configuration that is
/// applied, never a second read of a file that may have changed in between.
pub fn build_full_service_with_notes(
    cli: &Cli,
    config_path: &Path,
    report_notes: &mut dyn FnMut(&[String]),
) -> Result<EnrollmentService, EnrollmentCliError> {
    let raw_key_path = cli
        .key_file
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_KEY_PATH));
    let key_path = validate_fhs_path(&raw_key_path)?;

    let raw_bio_dir = cli
        .biometrics_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_BIOMETRICS_DIR));
    let bio_dir = validate_fhs_path(&raw_bio_dir)?;

    // GitHub #525: one bounded read of daemon.toml gives both the camera settings and the
    // `[pipeline.thresholds]` the daemon authenticates with.
    let config_text = soos_camera_v4l::daemon_config::read_daemon_config_text(config_path);
    let camera_settings = camera_settings_from(
        config_path,
        config_text
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|text| soos_camera_v4l::daemon_config::parse_daemon_camera_config(text)),
    );
    let choice = resolve_camera_device_from_settings(
        cli.camera_device.clone(),
        camera_settings,
        &soos_camera_v4l::SystemCameraEnumerator::default(),
    );
    report_notes(&choice.notes);
    let device_path = validate_camera_device_path(&choice.path)?;
    // Colour cameras only (ADR 2026-12-26): said at once, before any key, model or camera.
    if let Some(refusal) = choice.refusal.filter(|_| !cli.mock) {
        return Err(EnrollmentCliError::NoColourCamera(refusal));
    }
    // Fail closed before the key, the store, the models and the camera: thresholds that
    // soos-daemon would refuse are never replaced by the defaults (GitHub #525).
    let applied = enrollment_thresholds_from_read(config_path, &config_text)?;
    let pipeline_config = VisionPipelineConfig {
        allow_monochrome: choice.sensor_preference.allows_infrared(),
        ..enrollment_pipeline_config(&applied.thresholds)
    };

    let raw_models_dir = cli
        .models_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_MODELS_DIR));
    let models_dir = validate_fhs_path(&raw_models_dir)?;

    // Linked ONNX Runtime (GitHub #375): checked before the key, the store, the camera and the
    // models, so an incompatible library writes nothing. The mock pipeline never runs ORT.
    if !cli.mock {
        soos_inference_ort::verify_cpu_execution_provider()?;
    }

    // GitHub #635: shared key lock before the key, no minting over templates (the steps of
    // `open_store_for_write`, kept inline after the provider check of GitHub #375).
    let key_lock = acquire_store_key_lock(&key_path)?;
    // GitHub #501: a sealed key is decrypted through systemd-creds; otherwise the part A path.
    let key = match sealed_store_key(&key_path, &SystemdCreds::system())? {
        Some(key) => key,
        None => {
            MasterKey::refuse_mint_over_data(&key_path, &bio_dir)?;
            MasterKey::load_or_create(&key_path)?
        }
    };
    let store = Arc::new(BiometricStore::new(bio_dir, key)?.with_key_lock(key_lock));

    let (camera, pipeline) = if cli.mock {
        let camera_config = CameraConfigBuilder::new().build();
        let camera: Arc<dyn CameraManager> = Arc::new(MockCameraManager::new(camera_config));
        let detector = Arc::new(MockFaceDetector::new_centered_face(640, 480, 0.95));
        let pad = Arc::new(MockPadDetector::new_live());
        let extractor = Arc::new(MockEmbeddingExtractor::new(IMPORT_EMBEDDING_DIM));
        let pipeline = Arc::new(VisionPipeline::new(
            detector,
            pad,
            extractor,
            pipeline_config,
        ));
        (camera, pipeline)
    } else {
        let camera_config = soos_camera_v4l::CameraConfig {
            sensor_preference: choice.sensor_preference,
            ..enrollment_camera_config(device_path, choice.allow_virtual_camera)
        };
        let camera: Arc<dyn CameraManager> = Arc::new(V4lCameraManager::spawn(camera_config)?);
        (camera, build_real_pipeline(models_dir, pipeline_config)?)
    };

    // GitHub #499 / #524 / #500: production services bind templates to an existing account
    // (not required under --mock, whose templates never authenticate), tag --mock templates
    // with the reserved model id, and audit every template write.
    Ok(EnrollmentService::new(store, camera, pipeline, true)
        .with_required_account(!cli.mock)
        .with_mock_backends(cli.mock)
        .with_audit_sink(AuditSink::system())
        .with_threshold_source(applied.source))
}

/// Vision pipeline of a real (non-mock) `soos-enroll` service, from the attested models.
fn build_real_pipeline(
    models_dir: PathBuf,
    pipeline_config: VisionPipelineConfig,
) -> Result<Arc<VisionPipeline>, EnrollmentCliError> {
    let mut registry = ModelRegistry::new(RegistryConfig::new(models_dir))?;
    // Compiled model hashes only (GitHub #555), before any model read.
    registry.verify_pinned()?;
    // Root-owned store under euid 0 (GitHub #555), before any model read.
    registry.verify_store_owner_for_euid(nix::unistd::geteuid().as_raw())?;
    registry.verify_integrity()?;

    let det_session = registry.get_or_load_session(MODEL_ID_FACE_DETECTOR)?;
    let pad_session = registry.get_or_load_session(MODEL_ID_PAD)?;
    let emb_session = registry.get_or_load_session(MODEL_ID_EMBEDDING)?;

    // The match and PAD thresholds are those soos-daemon applies (`[pipeline.thresholds]`
    // of daemon.toml or the built-in defaults, GitHub #525); every other value is the shared
    // `VisionPipelineConfig` default (GitHub #251, #215).
    let detector = Arc::new(OrtScrfdDetector::new(
        det_session,
        pipeline_config.min_face_confidence,
        pipeline_config.nms_iou_threshold,
    )?);
    let pad = Arc::new(build_pad_detector(
        pad_session,
        pipeline_config.pad_threshold,
    ));
    let extractor = Arc::new(OrtEmbeddingExtractor::new(emb_session));

    let pipeline = Arc::new(VisionPipeline::new(
        detector,
        pad,
        extractor,
        pipeline_config,
    ));

    Ok(pipeline)
}

/// Builds the CLI's production Presentation Attack Detector.
///
/// Sole PAD construction site of `soos-enroll`. The live class index is never overridden
/// here: `soos_inference_ort::pad::DEFAULT_MINIFASNET_LIVE_CLASS_INDEX` is the single source
/// of truth shared with `soos-daemon` and `soos-gui` (GitHub #146, enforced by the
/// `test_no_pad_live_class_index_override_outside_tests` invariant).
pub fn build_pad_detector(
    pad_session: soos_inference_ort::SharedSession,
    liveness_threshold: f32,
) -> OrtPadDetector {
    OrtPadDetector::new(pad_session, liveness_threshold)
}
