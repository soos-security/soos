//! `soos-enroll rekey`: rotation of `master.key` and `evidence.key` (GitHub #494, finding
//! #635 XCRY-01; spec AI/architect_spec_key_protection.md §3.5; ADR 2026-12-02 "Key Rotation,
//! No Silent Key Minting and Root CLI Page Locking").
//!
//! The command takes the exclusive key lock (it fails at once while `soos-daemon`,
//! `soos-gui` on the system store or another `soos-enroll` holds the key), then rotates the
//! template store and, when `evidence.key` exists, the evidence store, each with the
//! crash-safe protocol of the store crates. The summary carries paths, counts and reasons only.
//!
//! A key whose store directory is missing or empty is not replaced without `--allow-empty`: the
//! store that uses it may be in another directory (GitHub #949). Both stores are checked before
//! either is changed, and the store crates check again.

use std::path::{Path, PathBuf};

use soos_biometric_store::{
    key_lock_path, key_storage, refuse_empty_template_store, rekey_template_store_allow_empty,
    rekey_template_store_with, sealed_key_path, BiometricStoreError, CredentialSealer, KeyLock,
    KeyStorage, SealedKeyCustody, SystemdCreds,
};
use soos_evidence_store::{
    refuse_empty_snapshot_store, refuse_linked_snapshots, rekey_snapshot_store_allow_empty,
    rekey_snapshot_store_with,
};

use crate::args::{Cli, RekeyArgs, RekeyStore};
use crate::error::EnrollmentCliError;
use crate::keys::{key_relation, shared_key_error, EvidenceSealedCustody, KeyRelation};
use crate::service::check_privileges;
use crate::store_paths::StorePathConfig;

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
    /// Key file of the store (its sealed credential when the key is sealed).
    pub key_file: String,
    /// Directory of the store.
    pub directory: String,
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

/// Resolves the paths of `soos-enroll rekey` (options, else `config`).
///
/// # Errors
///
/// As [`StorePathConfig::template_store`].
pub fn build_rekey_paths(
    cli: &Cli,
    args: &RekeyArgs,
    config: &StorePathConfig,
) -> Result<RekeyPaths, EnrollmentCliError> {
    let (key_path, biometrics_dir) = config.template_store(cli)?;
    Ok(RekeyPaths {
        key_path,
        biometrics_dir,
        evidence_dir: config.evidence_dir(args.evidence_dir.as_ref())?,
        evidence_key_path: config.evidence_key(args.evidence_key_file.as_ref())?,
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
    let paths = RekeyPaths {
        key_path: key_path.to_path_buf(),
        biometrics_dir: biometrics_dir.to_path_buf(),
        evidence_dir: evidence_dir.to_path_buf(),
        evidence_key_path: evidence_key_path.to_path_buf(),
    };
    run_rekey_paths(&paths, &[], sealer, require_root)
}

/// [`run_rekey_with_sealer`] with the stores of `allow_empty` confirmed as possibly empty.
///
/// # Errors
///
/// As [`run_rekey`], plus [`EnrollmentCliError::RekeyEmptyStore`] when a key exists while its
/// store is missing or empty and not in `allow_empty`, [`EnrollmentCliError::SharedKeyFile`]
/// when both stores use one key file, and `EvidenceStore` for a linked snapshot
/// ([`refuse_linked_snapshots`]): neither store is changed.
pub fn run_rekey_paths(
    paths: &RekeyPaths,
    allow_empty: &[RekeyStore],
    sealer: &dyn CredentialSealer,
    require_root: bool,
) -> Result<RekeySummary, EnrollmentCliError> {
    check_privileges(require_root)?;
    let _exclusive = KeyLock::try_acquire_exclusive(&key_lock_path(&paths.key_path))?;

    let (key_path, evidence_key_path) = (&paths.key_path, &paths.evidence_key_path);
    let relation = key_relation(key_path, evidence_key_path);
    if !matches!(relation, Ok(KeyRelation::Separate)) {
        return Err(shared_key_error(key_path, evidence_key_path, relation));
    }
    let master = key_storage(key_path);
    let evidence = key_storage(evidence_key_path);
    let allow_templates = allow_empty.contains(&RekeyStore::Templates);
    let allow_evidence = allow_empty.contains(&RekeyStore::Evidence);

    let mut empty = Vec::new();
    if has_key(&master) && !allow_templates {
        if let Err(e) = refuse_empty_template_store(&paths.biometrics_dir) {
            let key_file = shown_key_file(&master, key_path);
            empty.push(empty_store_message(&e, &key_file, RekeyStore::Templates));
        }
    }
    if has_key(&evidence) {
        refuse_linked_snapshots(&paths.evidence_dir)?;
    }
    if has_key(&evidence) && !allow_evidence {
        if let Err(e) = refuse_empty_snapshot_store(&paths.evidence_dir) {
            let key_file = shown_key_file(&evidence, evidence_key_path);
            empty.push(empty_store_message(&e, &key_file, RekeyStore::Evidence));
        }
    }
    if !empty.is_empty() {
        return Err(EnrollmentCliError::RekeyEmptyStore(empty.join(" ")));
    }

    let rotate_templates = |custody: &mut dyn soos_biometric_store::RotationKeyCustody| {
        if allow_templates {
            rekey_template_store_allow_empty(&paths.biometrics_dir, custody)
        } else {
            rekey_template_store_with(&paths.biometrics_dir, custody)
        }
    };
    let templates = match &master {
        Ok(KeyStorage::Missing) => StoreRekeySummary::skipped(SKIPPED_NO_MASTER_KEY),
        Ok(KeyStorage::Plain) => summarize(rotate_templates(
            &mut soos_biometric_store::PlainKeyCustody::new(key_path),
        )),
        Ok(KeyStorage::Sealed) => summarize(
            SealedKeyCustody::new(key_path, sealer)
                .and_then(|mut custody| rotate_templates(&mut custody)),
        ),
        Ok(KeyStorage::Incomplete) => {
            StoreRekeySummary::failed(sealing_incomplete(key_path).to_string())
        }
        Err(e) => StoreRekeySummary::failed(e.to_string()),
    };

    let rotate_snapshots = |custody: &mut dyn soos_evidence_store::RotationKeyCustody| {
        if allow_evidence {
            rekey_snapshot_store_allow_empty(&paths.evidence_dir, evidence_key_path, custody)
        } else {
            rekey_snapshot_store_with(&paths.evidence_dir, evidence_key_path, custody)
        }
    };
    let snapshots = match &evidence {
        Ok(KeyStorage::Missing) => StoreRekeySummary::skipped(SKIPPED_NO_EVIDENCE_KEY),
        Ok(KeyStorage::Plain) => summarize(rotate_snapshots(
            &mut soos_evidence_store::PlainKeyCustody::new(evidence_key_path),
        )),
        Ok(KeyStorage::Sealed) => match SealedKeyCustody::new(evidence_key_path, sealer) {
            Ok(custody) => summarize(rotate_snapshots(&mut EvidenceSealedCustody(custody))),
            Err(e) => StoreRekeySummary::failed(e.to_string()),
        },
        Ok(KeyStorage::Incomplete) => {
            StoreRekeySummary::failed(sealing_incomplete(evidence_key_path).to_string())
        }
        Err(e) => StoreRekeySummary::failed(e.to_string()),
    };

    Ok(RekeySummary {
        templates: StoreRekeySummary {
            key_file: shown_key_file(&master, key_path),
            directory: paths.biometrics_dir.display().to_string(),
            ..templates
        },
        evidence: StoreRekeySummary {
            key_file: shown_key_file(&evidence, evidence_key_path),
            directory: paths.evidence_dir.display().to_string(),
            ..snapshots
        },
    })
}

/// Whether a usable key exists, plain or sealed, so that a rotation would replace it.
fn has_key(storage: &Result<KeyStorage, BiometricStoreError>) -> bool {
    matches!(storage, Ok(KeyStorage::Plain | KeyStorage::Sealed))
}

/// The file that holds the key of `key_path`.
fn shown_key_file(storage: &Result<KeyStorage, BiometricStoreError>, key_path: &Path) -> String {
    match storage {
        Ok(KeyStorage::Sealed) => sealed_key_path(key_path).display().to_string(),
        _ => key_path.display().to_string(),
    }
}

/// The refusal of one empty store: directory, key file and way out.
fn empty_store_message(error: &dyn std::fmt::Display, key_file: &str, store: RekeyStore) -> String {
    let directory_option = match store {
        RekeyStore::Templates => "--biometrics-dir",
        RekeyStore::Evidence => "--evidence-dir",
    };
    format!(
        "{error} (key file '{key_file}'). If this store is in another directory, name it in \
         daemon.toml or with {directory_option}; if it is really empty, run again with \
         --allow-empty {store}."
    )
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
                rewritten: counts.rewritten,
                already_current: counts.already_current,
                resumed: counts.resumed,
                old_key_overwritten: counts.old_key_overwritten,
                ..StoreRekeySummary::default()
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
