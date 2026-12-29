//! `soos-enrollment-cli` — Root enrollment and diagnostic tool for Linux Biometric PAM.
//!
//! Provides administrative commands for:
//! - Multi-frame enrollment with quality selection and interactive confirmation
//! - Diagnostic one-shot verification with latency and PAD reporting
//! - Deletion of a template: best-effort in-place overwrite before unlinking; the
//!   guarantee against recovery is encryption at rest plus master-key destruction
//!   (ADR 2026-09-30 "Biometric Template Erasure Model")
//! - Enumeration of enrolled biometric templates
//! - Operator-run migration of legacy (v1) templates and evidence snapshots to the
//!   AAD-bound v2 envelope (`migrate`, GitHub #287)
//! - Calibration helper of the presence face distance gate (`presence calibrate-distance`,
//!   GitHub #766)
//! - Calibration helper of the presence attention gate (`presence calibrate-attention`,
//!   GitHub #686)

#![forbid(unsafe_code)]

pub mod args;
pub mod attention_calibration;
pub mod audit;
pub mod distance_calibration;
pub mod error;
pub mod guided_enrollment;
pub mod html_report;
pub mod keys;
pub mod memory;
pub mod quality;
pub mod rekey;
pub mod service;
pub mod store_paths;
pub mod thresholds;

pub use args::{
    resolve_default_target_uid, sanitize_path, validate_camera_device_path, validate_fhs_path,
    CalibrateAttentionArgs, CalibrateDistanceArgs, Cli, Commands, DebugVisionArgs, DeleteArgs,
    EnrollArgs, ImportArgs, ImportCommand, KeysCommand, KeysSealArgs, KeysSubcommand,
    KeysUnsealArgs, ListArgs, MigrateArgs, OutputFormat, PresenceCommand, PresenceSubcommand,
    PresenceTargetArgs, RekeyArgs, RekeyStore, VerifyArgs, ALLOWED_FHS_PREFIXES,
};
pub use attention_calibration::{
    format_attention_calibration_json, format_attention_window_toml, frame_head_pose,
    AttentionWindowCalibration,
};
pub use distance_calibration::{
    format_distance_calibration_json, format_suggested_ratio, frame_face_ratio,
    suggest_min_face_ratio, DistanceCalibration,
};
pub use error::EnrollmentCliError;
pub use guided_enrollment::{EnrollmentStep, EnrollmentStepFeedback, GuidedEnrollmentSession};
pub use keys::{
    build_key_paths, format_key_seal_json, run_keys_seal, run_keys_unseal, KeyPaths,
    KeySealSummary, KEYS_DAEMON_RUNNING_HINT, KEYS_EXIT_KEY_IN_USE, SEAL_TPM_CLEAR_WARNING,
};
pub use memory::{lock_process_memory_best_effort, MEMORY_LOCK_REFUSED_WARNING};
pub use quality::{select_best_frame, BestCandidate, CandidateEvaluation};
pub use rekey::{
    build_rekey_paths, format_rekey_json, run_rekey, run_rekey_paths, run_rekey_with_sealer,
    RekeyPaths, RekeySummary, StoreRekeySummary, REKEY_BACKUP_REMINDER, REKEY_DAEMON_RUNNING_HINT,
    REKEY_EXIT_KEY_IN_USE,
};
pub use service::{
    acquire_store_key_lock, build_evidence_for_migration, build_full_service,
    build_full_service_with_notes, build_store_only, build_templates_for_migration,
    camera_config_notes, check_privileges, enrollment_camera_config, ensure_debug_report_dir,
    format_enrolled_json, format_enrolled_table_row, format_migration_json,
    open_evidence_store_for_migration, open_store_for_write, open_store_for_write_with,
    open_template_store_for_migration, resolve_camera_device, resolve_camera_device_from_config,
    resolve_camera_device_from_config_reported, resolve_camera_device_from_config_with,
    resolve_debug_report_path, run_migration, run_migration_with_reasons, write_debug_report,
    CameraDeviceChoice, DiagnosticVerificationReport, EnrolledUserSummary, EnrollmentOutcome,
    EnrollmentService, EnrollmentSummary, LatencyBreakdown, MigrationFailureSummary,
    MigrationSummary, StoreMigrationSummary, DEBUG_REPORT_DIR_MODE, DEBUG_REPORT_FILE_MODE,
    DEFAULT_CAMERA_DEVICE, DEFAULT_DEBUG_REPORT_DIR, DEFAULT_KEY_PATH, DEFAULT_MODELS_DIR,
    DELETE_SUCCESS_MESSAGE, EMBEDDING_MODEL_VERSION, MODEL_ID_EMBEDDING, MODEL_ID_FACE_DETECTOR,
    MODEL_ID_PAD, REQUIRED_MODEL_IDS,
};
pub use store_paths::StorePathConfig;
pub use thresholds::{
    enrollment_pipeline_config, enrollment_thresholds_from_read, read_enrollment_thresholds,
    EnrollmentThresholds, ThresholdSource,
};
