//! `soos-enroll rekey`: rotation of `master.key` and `evidence.key` (GitHub #494, finding
//! #635 XCRY-01; spec AI/architect_spec_key_protection.md §3.5; ADR 2026-12-02 "Key Rotation,
//! No Silent Key Minting and Root CLI Page Locking").
//!
//! The command takes the exclusive key lock (it fails at once while `soos-daemon`,
//! `soos-gui` on the system store or another `soos-enroll` holds the key), then rotates the
//! template store and, when `evidence.key` exists, the evidence store, each with the
//! crash-safe protocol of the store crates. The summary carries counts and reasons only.

use std::path::{Path, PathBuf};

use soos_biometric_store::{
    key_lock_path, key_storage, rekey_template_store, rekey_template_store_with,
    BiometricStoreError, CredentialSealer, KeyLock, KeyStorage, SealedKeyCustody, SystemdCreds,
    DEFAULT_BIOMETRICS_DIR,
};
use soos_evidence_store::{rekey_snapshot_store, rekey_snapshot_store_with, DEFAULT_EVIDENCE_DIR};

use crate::args::{validate_fhs_path, Cli, RekeyArgs};
use crate::error::EnrollmentCliError;
use crate::keys::EvidenceSealedCustody;
use crate::service::{check_privileges, DEFAULT_KEY_PATH};

/// Exit status of `soos-enroll rekey` while a key holder runs (`EX_TEMPFAIL`).
pub const REKEY_EXIT_KEY_IN_USE: i32 = 75;

/// Message of `soos-enroll rekey` while a key holder runs. The CLI never runs `systemctl`.
pub const REKEY_DAEMON_RUNNING_HINT: &str = "The key is in use: stop soos-daemon and close \
the soos desktop app first, then run the rotation: sudo systemctl stop soos-daemon; sudo soos-enroll rekey; \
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

/// Runs `soos-enroll rekey` (requires root when `require_root` is set) with the system
/// `systemd-creds` for sealed keys ([`run_rekey_with_sealer`]).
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
    run_rekey_with_sealer(
        key_path,
        biometrics_dir,
        evidence_dir,
        evidence_key_path,
        &SystemdCreds::system(),
        require_root,
    )
}

/// [`run_rekey`] with an explicit [`CredentialSealer`] (GitHub #501): a sealed key is rotated
/// through its credential and stays sealed (the staged key is `<key>.cred.next`); a plain key
/// keeps the part A path, which never calls `sealer`.
///
/// # Errors
///
/// As [`run_rekey`].
pub fn run_rekey_with_sealer(
    key_path: &Path,
    biometrics_dir: &Path,
    evidence_dir: &Path,
    evidence_key_path: &Path,
    sealer: &dyn CredentialSealer,
    require_root: bool,
) -> Result<RekeySummary, EnrollmentCliError> {
    check_privileges(require_root)?;
    let _exclusive = KeyLock::try_acquire_exclusive(&key_lock_path(key_path))?;

    let templates = match key_storage(key_path) {
        Ok(KeyStorage::Missing) => StoreRekeySummary::skipped(SKIPPED_NO_MASTER_KEY),
        Ok(KeyStorage::Plain) => summarize(rekey_template_store(biometrics_dir, key_path)),
        Ok(KeyStorage::Sealed) => summarize(
            SealedKeyCustody::new(key_path, sealer)
                .and_then(|mut custody| rekey_template_store_with(biometrics_dir, &mut custody)),
        ),
        Ok(KeyStorage::Incomplete) => {
            StoreRekeySummary::failed(sealing_incomplete(key_path).to_string())
        }
        Err(e) => StoreRekeySummary::failed(e.to_string()),
    };

    let evidence = match key_storage(evidence_key_path) {
        Ok(KeyStorage::Missing) => StoreRekeySummary::skipped(SKIPPED_NO_EVIDENCE_KEY),
        Ok(KeyStorage::Plain) => summarize(rekey_snapshot_store(evidence_dir, evidence_key_path)),
        Ok(KeyStorage::Sealed) => match SealedKeyCustody::new(evidence_key_path, sealer) {
            Ok(custody) => summarize(rekey_snapshot_store_with(
                evidence_dir,
                evidence_key_path,
                &mut EvidenceSealedCustody(custody),
            )),
            Err(e) => StoreRekeySummary::failed(e.to_string()),
        },
        Ok(KeyStorage::Incomplete) => {
            StoreRekeySummary::failed(sealing_incomplete(evidence_key_path).to_string())
        }
        Err(e) => StoreRekeySummary::failed(e.to_string()),
    };

    Ok(RekeySummary {
        templates,
        evidence,
    })
}

fn sealing_incomplete(key_path: &Path) -> BiometricStoreError {
    BiometricStoreError::KeySealIncomplete {
        key_path: key_path.to_path_buf(),
    }
}

/// Converts a store rotation result into its summary (counts or the error text).
fn summarize<R: Into<RotationCounts>, E: std::fmt::Display>(
    result: Result<R, E>,
) -> StoreRekeySummary {
    match result {
        Ok(report) => {
            let counts = report.into();
            StoreRekeySummary {
                skipped: None,
                rewritten: counts.rewritten,
                already_current: counts.already_current,
                resumed: counts.resumed,
                old_key_overwritten: counts.old_key_overwritten,
                failed: None,
            }
        }
        Err(e) => StoreRekeySummary::failed(e.to_string()),
    }
}

/// Counts shared by both store crates' rotation reports.
struct RotationCounts {
    rewritten: usize,
    already_current: usize,
    resumed: bool,
    old_key_overwritten: bool,
}

impl From<soos_biometric_store::KeyRotationReport> for RotationCounts {
    fn from(r: soos_biometric_store::KeyRotationReport) -> Self {
        Self {
            rewritten: r.rewritten,
            already_current: r.already_current,
            resumed: r.resumed,
            old_key_overwritten: r.old_key_overwritten,
        }
    }
}

impl From<soos_evidence_store::KeyRotationReport> for RotationCounts {
    fn from(r: soos_evidence_store::KeyRotationReport) -> Self {
        Self {
            rewritten: r.rewritten,
            already_current: r.already_current,
            resumed: r.resumed,
            old_key_overwritten: r.old_key_overwritten,
        }
    }
}

/// Formats `soos-enroll rekey --format json` output.
#[must_use]
pub fn format_rekey_json(summary: &RekeySummary) -> String {
    serde_json::to_string_pretty(summary)
        .unwrap_or_else(|_| "{\"error\": \"rekey summary serialization failed\"}".to_string())
}
