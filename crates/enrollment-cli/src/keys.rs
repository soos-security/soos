//! `soos-enroll keys seal --tpm2` / `keys unseal`: opt-in TPM2 sealing of `master.key` and
//! `evidence.key` with `systemd-creds` (GitHub #501 BSTO-03, batch 17 part B; spec
//! AI/architect_spec_key_sealing.md; ADR 2026-12-02 "Opt-in TPM2 Sealing of the Store Keys").
//!
//! Plain key files stay the default. Both commands refuse, with nothing changed, when sealing
//! is unavailable, while a key holder runs (exclusive key lock, like `rekey`) or while a
//! rotation is unfinished; each key then changes form with the crash-safe transitions of
//! `soos_biometric_store::sealing`. The summary carries states only, never key material.

use std::path::{Path, PathBuf};

use soos_biometric_store::{
    key_lock_path, rotation_pending, seal_key_file, unseal_key_file, BiometricStoreError,
    CredentialSealer, KeyLock, SealOutcome, SealedKeyCustody,
};
use soos_evidence_store::EvidenceStoreError;

use crate::args::{validate_fhs_path, Cli};
use crate::error::EnrollmentCliError;
use crate::service::{check_privileges, DEFAULT_KEY_PATH};

/// Exit status of `keys seal` / `keys unseal` while a key holder runs (`EX_TEMPFAIL`).
pub const KEYS_EXIT_KEY_IN_USE: i32 = crate::rekey::REKEY_EXIT_KEY_IN_USE;

/// Message of `keys seal` / `keys unseal` while a key holder runs. The CLI never runs
/// `systemctl`.
pub const KEYS_DAEMON_RUNNING_HINT: &str = "The key is in use: stop soos-daemon and close \
the soos desktop app first: sudo systemctl stop soos-daemon; sudo soos-enroll keys seal --tpm2 (or keys \
unseal); sudo systemctl start soos-daemon";

/// Warning printed after a seal (owner decision D1 trade-offs).
pub const SEAL_TPM_CLEAR_WARNING: &str = "The keys are now bound to this TPM2 and this \
installation (host key /var/lib/systemd/credential.secret), with no PCR binding: clearing or \
resetting the TPM2, replacing the mainboard or reinstalling the system makes every template and \
evidence snapshot unreadable (face login then falls back to the password; re-enroll). A stolen \
whole computer is not protected, and backups taken before sealing still hold the plain keys: \
run 'soos-enroll rekey' to retire them.";

/// Per-key state of `keys seal` / `keys unseal`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct KeySealSummary {
    /// `master.key`: `sealed`, `sealed_resumed`, `already_sealed`, `unsealed`,
    /// `unsealed_resumed`, `already_plain` or `no_key`.
    pub master_key: String,
    /// `evidence.key`, same values.
    pub evidence_key: String,
}

/// Validated key paths of `soos-enroll keys`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPaths {
    /// Master key file (global `--key-file`).
    pub key_path: PathBuf,
    /// Evidence key file.
    pub evidence_key_path: PathBuf,
}

/// Resolves the key paths of `soos-enroll keys` (defaults under `/var/lib/soos`).
///
/// # Errors
///
/// [`EnrollmentCliError::InvalidPath`] for a path outside the allowed FHS prefixes.
pub fn build_key_paths(
    cli: &Cli,
    evidence_key_file: Option<&PathBuf>,
) -> Result<KeyPaths, EnrollmentCliError> {
    Ok(KeyPaths {
        key_path: validate_fhs_path(
            &cli.key_file
                .clone()
                .unwrap_or_else(|| PathBuf::from(DEFAULT_KEY_PATH)),
        )?,
        evidence_key_path: validate_fhs_path(
            &evidence_key_file
                .cloned()
                .unwrap_or_else(|| PathBuf::from(soos_evidence_store::DEFAULT_KEY_PATH)),
        )?,
    })
}

/// Common guard of both commands: root, availability, exclusive key lock, no unfinished
/// rotation. Returns the lock, held until the command ends.
fn guard(
    key_path: &Path,
    evidence_key_path: &Path,
    sealer: &dyn CredentialSealer,
    require_tpm2: bool,
    require_root: bool,
) -> Result<KeyLock, EnrollmentCliError> {
    check_privileges(require_root)?;
    sealer.check_available(require_tpm2)?;
    let lock = KeyLock::try_acquire_exclusive(&key_lock_path(key_path))?;
    if rotation_pending(key_path) || rotation_pending(evidence_key_path) {
        return Err(BiometricStoreError::KeyRotationInProgress.into());
    }
    Ok(lock)
}

/// Runs `soos-enroll keys seal --tpm2`.
///
/// # Errors
///
/// [`EnrollmentCliError::RootRequired`]; `BiometricStore(SealingUnavailable)` when
/// `systemd-creds`, systemd >= 250 or a usable TPM2 is missing; `BiometricStore(KeyInUse)`
/// while a key holder runs; `BiometricStore(KeyRotationInProgress)`; sealing errors. A key
/// whose sealing fails keeps its plain file.
pub fn run_keys_seal(
    key_path: &Path,
    evidence_key_path: &Path,
    sealer: &dyn CredentialSealer,
    require_root: bool,
) -> Result<KeySealSummary, EnrollmentCliError> {
    let _lock = guard(key_path, evidence_key_path, sealer, true, require_root)?;
    let master = seal_key_file(key_path, sealer)?;
    let evidence = seal_key_file(evidence_key_path, sealer)?;
    Ok(KeySealSummary {
        master_key: seal_state(master).to_string(),
        evidence_key: seal_state(evidence).to_string(),
    })
}

/// Runs `soos-enroll keys unseal`.
///
/// # Errors
///
/// As [`run_keys_seal`], without the TPM2 requirement (a missing TPM2 fails the decryption,
/// and the credential is then kept).
pub fn run_keys_unseal(
    key_path: &Path,
    evidence_key_path: &Path,
    sealer: &dyn CredentialSealer,
    require_root: bool,
) -> Result<KeySealSummary, EnrollmentCliError> {
    let _lock = guard(key_path, evidence_key_path, sealer, false, require_root)?;
    let master = unseal_key_file(key_path, sealer)?;
    let evidence = unseal_key_file(evidence_key_path, sealer)?;
    Ok(KeySealSummary {
        master_key: unseal_state(master).to_string(),
        evidence_key: unseal_state(evidence).to_string(),
    })
}

fn seal_state(outcome: SealOutcome) -> &'static str {
    match outcome {
        SealOutcome::Done => "sealed",
        SealOutcome::Resumed => "sealed_resumed",
        SealOutcome::AlreadyDone => "already_sealed",
        SealOutcome::NoKey => "no_key",
    }
}

fn unseal_state(outcome: SealOutcome) -> &'static str {
    match outcome {
        SealOutcome::Done => "unsealed",
        SealOutcome::Resumed => "unsealed_resumed",
        SealOutcome::AlreadyDone => "already_plain",
        SealOutcome::NoKey => "no_key",
    }
}

/// Formats the `--format json` output of `keys seal` / `keys unseal`.
#[must_use]
pub fn format_key_seal_json(summary: &KeySealSummary) -> String {
    serde_json::to_string_pretty(summary)
        .unwrap_or_else(|_| "{\"error\": \"key seal summary serialization failed\"}".to_string())
}

/// Rotation custody of a sealed evidence key: the byte-level
/// [`SealedKeyCustody`] of the biometric store crate, adapted to the evidence store's
/// `RotationKeyCustody` (same 32-byte key file format).
pub(crate) struct EvidenceSealedCustody<'a>(pub(crate) SealedKeyCustody<'a>);

fn evidence_error(e: BiometricStoreError) -> EvidenceStoreError {
    match e {
        BiometricStoreError::Io(io) => EvidenceStoreError::Io(io),
        other => EvidenceStoreError::KeyError(other.to_string()),
    }
}

impl soos_evidence_store::RotationKeyCustody for EvidenceSealedCustody<'_> {
    fn open_current(&mut self) -> Result<soos_evidence_store::MasterKey, EvidenceStoreError> {
        self.0
            .open_current_bytes()
            .map(|k| soos_evidence_store::MasterKey::from_bytes(*k))
            .map_err(evidence_error)
    }

    fn staged_exists(&self) -> Result<bool, EvidenceStoreError> {
        self.0.staged_exists().map_err(evidence_error)
    }

    fn read_staged(&mut self) -> Result<soos_evidence_store::MasterKey, EvidenceStoreError> {
        self.0
            .read_staged_bytes()
            .map(|k| soos_evidence_store::MasterKey::from_bytes(*k))
            .map_err(evidence_error)
    }

    fn create_staged(&mut self) -> Result<soos_evidence_store::MasterKey, EvidenceStoreError> {
        self.0
            .create_staged_bytes()
            .map(|k| soos_evidence_store::MasterKey::from_bytes(*k))
            .map_err(evidence_error)
    }

    fn discard_staged(&mut self) {
        self.0.discard_staged();
    }

    fn commit_staged(&mut self) -> Result<(), EvidenceStoreError> {
        self.0.commit_staged().map_err(evidence_error)
    }

    fn overwrite_retired(&mut self) -> bool {
        self.0.overwrite_retired()
    }
}
