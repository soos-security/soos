//! `soos-enroll rekey`: rotation of `master.key` and `evidence.key` (GitHub #494, finding
//! #635 XCRY-01; spec AI/architect_spec_key_protection.md §3.5; ADR 2026-12-02 "Key Rotation,
//! No Silent Key Minting and Root CLI Page Locking").
//!
//! The command takes the exclusive key lock (it fails at once while `soos-daemon`,
//! `soos-gui` on the system store or another `soos-enroll` holds the key), then rotates the
//! template store and, when `evidence.key` exists, the evidence store, each with the
//! crash-safe protocol of the store crates. The summary carries counts and reasons only.

use std::path::{Path, PathBuf};

use soos_biometric_store::{key_lock_path, rekey_template_store, KeyLock, DEFAULT_BIOMETRICS_DIR};
use soos_evidence_store::{rekey_snapshot_store, DEFAULT_EVIDENCE_DIR};

use crate::args::{validate_fhs_path, Cli, RekeyArgs};
use crate::error::EnrollmentCliError;
use crate::service::{check_privileges, DEFAULT_KEY_PATH};

/// Exit status of `soos-enroll rekey` while a key holder runs (`EX_TEMPFAIL`).
pub const REKEY_EXIT_KEY_IN_USE: i32 = 75;

/// Message of `soos-enroll rekey` while a key holder runs. The CLI never runs `systemctl`.
pub const REKEY_DAEMON_RUNNING_HINT: &str = "The key is in use: stop soos-daemon and close \
soos-gui first, then run the rotation: sudo systemctl stop soos-daemon; sudo soos-enroll rekey; \
sudo systemctl start soos-daemon";

/// Reminder printed after a rotation (finding #635 verifier note).
pub const REKEY_BACKUP_REMINDER: &str = "Backups or snapshots taken before this rotation still \
hold the old key next to the old files and stay decryptable; protect or destroy them separately.";

const SKIPPED_NO_MASTER_KEY: &str = "no master key found: nothing to rotate (no key is created)";
const SKIPPED_NO_EVIDENCE_KEY: &str =
    "no evidence key found: evidence was never enabled, nothing to rotate (no key is created)";

/// Rotation outcome of one store.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct StoreRekeySummary {
    /// Why the store was not rotated (missing key), if so.
    pub skipped: Option<String>,
    /// Files rewritten under the new key.
    pub rewritten: usize,
    /// Files already under the new key (resumed rotation).
    pub already_current: usize,
    /// `true` when an interrupted rotation was resumed.
    pub resumed: bool,
    /// `true` when the old key file was overwritten after the commit (best effort).
    pub old_key_overwritten: bool,
    /// Error that stopped the rotation of this store (both keys kept), if any.
    pub failed: Option<String>,
}

impl StoreRekeySummary {
    fn skipped(reason: &str) -> Self {
        Self {
            skipped: Some(reason.to_string()),
            ..Self::default()
        }
    }

    fn failed(error: String) -> Self {
        Self {
            failed: Some(error),
            ..Self::default()
        }
    }
}

/// Summary of `soos-enroll rekey` over both stores.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct RekeySummary {
    /// Biometric templates (`master.key`).
    pub templates: StoreRekeySummary,
    /// Evidence snapshots (`evidence.key`).
    pub evidence: StoreRekeySummary,
}

impl RekeySummary {
    /// `true` when a store rotation failed.
    #[must_use]
    pub fn has_failures(&self) -> bool {
        self.templates.failed.is_some() || self.evidence.failed.is_some()
    }
}

/// Validated paths of `soos-enroll rekey`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RekeyPaths {
    /// Master key file.
    pub key_path: PathBuf,
    /// Template directory.
    pub biometrics_dir: PathBuf,
    /// Evidence base directory.
    pub evidence_dir: PathBuf,
    /// Evidence key file.
    pub evidence_key_path: PathBuf,
}

/// Resolves the paths of `soos-enroll rekey` (defaults under `/var/lib/soos`, FHS-validated).
pub fn build_rekey_paths(cli: &Cli, args: &RekeyArgs) -> Result<RekeyPaths, EnrollmentCliError> {
    let pick = |value: &Option<PathBuf>, default: &str| {
        validate_fhs_path(&value.clone().unwrap_or_else(|| PathBuf::from(default)))
    };
    Ok(RekeyPaths {
        key_path: pick(&cli.key_file, DEFAULT_KEY_PATH)?,
        biometrics_dir: pick(&cli.biometrics_dir, DEFAULT_BIOMETRICS_DIR)?,
        evidence_dir: pick(&args.evidence_dir, DEFAULT_EVIDENCE_DIR)?,
        evidence_key_path: pick(
            &args.evidence_key_file,
            soos_evidence_store::DEFAULT_KEY_PATH,
        )?,
    })
}

/// Runs `soos-enroll rekey` (requires root when `require_root` is set).
///
/// # Errors
///
/// [`EnrollmentCliError::RootRequired`], or
/// `EnrollmentCliError::BiometricStore(BiometricStoreError::KeyInUse)` while a key holder runs
/// (nothing is changed). A failed store rotation is reported in the summary
/// ([`RekeySummary::has_failures`]), with both keys of that store kept.
pub fn run_rekey(
    key_path: &Path,
    biometrics_dir: &Path,
    evidence_dir: &Path,
    evidence_key_path: &Path,
    require_root: bool,
) -> Result<RekeySummary, EnrollmentCliError> {
    check_privileges(require_root)?;
    let _exclusive = KeyLock::try_acquire_exclusive(&key_lock_path(key_path))?;

    let templates = if exists(key_path) {
        match rekey_template_store(biometrics_dir, key_path) {
            Ok(report) => StoreRekeySummary {
                skipped: None,
                rewritten: report.rewritten,
                already_current: report.already_current,
                resumed: report.resumed,
                old_key_overwritten: report.old_key_overwritten,
                failed: None,
            },
            Err(e) => StoreRekeySummary::failed(e.to_string()),
        }
    } else {
        StoreRekeySummary::skipped(SKIPPED_NO_MASTER_KEY)
    };

    let evidence = if exists(evidence_key_path) {
        match rekey_snapshot_store(evidence_dir, evidence_key_path) {
            Ok(report) => StoreRekeySummary {
                skipped: None,
                rewritten: report.rewritten,
                already_current: report.already_current,
                resumed: report.resumed,
                old_key_overwritten: report.old_key_overwritten,
                failed: None,
            },
            Err(e) => StoreRekeySummary::failed(e.to_string()),
        }
    } else {
        StoreRekeySummary::skipped(SKIPPED_NO_EVIDENCE_KEY)
    };

    Ok(RekeySummary {
        templates,
        evidence,
    })
}

/// Whether a path names an entry (a symlink counts and is refused later by the rotation).
fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Formats `soos-enroll rekey --format json` output.
#[must_use]
pub fn format_rekey_json(summary: &RekeySummary) -> String {
    serde_json::to_string_pretty(summary)
        .unwrap_or_else(|_| "{\"error\": \"rekey summary serialization failed\"}".to_string())
}
