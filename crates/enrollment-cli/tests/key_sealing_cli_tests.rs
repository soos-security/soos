//! `soos-enroll keys seal --tpm2` / `keys unseal` and the sealed paths of store builds and
//! `rekey` (GitHub #501, batch 17 part B; spec AI/architect_spec_key_sealing.md §1, §3; rows
//! KSL13-KSL14). Hardware-free: a fake `CredentialSealer` stands in for `systemd-creds`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use clap::Parser;
use soos_biometric_store::{
    key_lock_path, key_storage, sealed_key_path, staged_key_path, unseal_key_if_sealed,
    BiometricStore, BiometricStoreError, BiometricTemplate, CredentialSealer, KeyLock, KeyStorage,
    MasterKey,
};
use soos_enrollment_cli::{
    format_key_seal_json, open_store_for_write_with, run_keys_seal, run_keys_unseal,
    run_rekey_with_sealer, Cli, Commands, EnrollmentCliError, KeysSubcommand,
};
use tempfile::TempDir;
use zeroize::Zeroizing;

#[derive(Default)]
struct FakeSealer {
    unavailable: bool,
}

impl CredentialSealer for FakeSealer {
    fn check_available(&self, _require_tpm2: bool) -> Result<(), BiometricStoreError> {
        if self.unavailable {
            return Err(BiometricStoreError::SealingUnavailable(
                "systemd-creds not found".into(),
            ));
        }
        Ok(())
    }

    fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>, BiometricStoreError> {
        let mut out = format!("FAKE:{name}:").into_bytes();
        out.extend(plaintext.iter().map(|b| b ^ 0x33));
        Ok(out)
    }

    fn unseal(&self, name: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BiometricStoreError> {
        let body = sealed
            .strip_prefix(format!("FAKE:{name}:").as_bytes())
            .ok_or_else(|| BiometricStoreError::CredentialCommand("name".into()))?;
        Ok(Zeroizing::new(body.iter().map(|b| b ^ 0x33).collect()))
    }
}

struct Paths {
    _temp: TempDir,
    key: PathBuf,
    bio: PathBuf,
    evidence_dir: PathBuf,
    evidence_key: PathBuf,
}

fn paths() -> Paths {
    let temp = TempDir::new().unwrap();
    let root = temp.path().to_path_buf();
    Paths {
        _temp: temp,
        key: root.join("master.key"),
        bio: root.join("biometrics"),
        evidence_dir: root.join("evidence"),
        evidence_key: root.join("evidence.key"),
    }
}

fn enroll(p: &Paths, uid: u32) {
    let key = MasterKey::load_or_create(&p.key).unwrap();
    let template = BiometricTemplate::new(
        uid,
        "arcface_w600k_mbf".to_string(),
        "2.0.0".to_string(),
        1_700_000_000,
        Zeroizing::new(vec![0.25; 512]),
    )
    .unwrap();
    BiometricStore::new(&p.bio, key)
        .unwrap()
        .enroll(&template)
        .unwrap();
}

#[test]
fn test_ksl13_keys_seal_requires_the_explicit_tpm2_flag() {
    assert!(
        Cli::try_parse_from(["soos-enroll", "keys", "seal"]).is_err(),
        "sealing is opt-in and names its mechanism"
    );
    let cli = Cli::try_parse_from(["soos-enroll", "keys", "seal", "--tpm2"]).unwrap();
    match cli.command {
        Commands::Keys(keys) => {
            assert!(matches!(keys.command, KeysSubcommand::Seal(ref a) if a.tpm2))
        }
        other => panic!("unexpected {other:?}"),
    }
    let cli = Cli::try_parse_from(["soos-enroll", "keys", "unseal", "--format", "json"]).unwrap();
    assert!(matches!(
        cli.command,
        Commands::Keys(ref keys) if matches!(keys.command, KeysSubcommand::Unseal(_))
    ));
}

#[test]
fn test_ksl14_seal_refusals_change_nothing() {
    let p = paths();
    enroll(&p, 1);
    let key = fs::read(&p.key).unwrap();

    let err = run_keys_seal(
        &p.key,
        &p.evidence_key,
        &FakeSealer { unavailable: true },
        false,
    )
    .unwrap_err();
    assert!(
        matches!(
            err,
            EnrollmentCliError::BiometricStore(BiometricStoreError::SealingUnavailable(_))
        ),
        "{err:?}"
    );

    let holder = KeyLock::acquire_shared(&key_lock_path(&p.key), Duration::ZERO).unwrap();
    let err = run_keys_seal(&p.key, &p.evidence_key, &FakeSealer::default(), false).unwrap_err();
    assert!(
        matches!(
            err,
            EnrollmentCliError::BiometricStore(BiometricStoreError::KeyInUse)
        ),
        "a running daemon (shared key lock) blocks sealing: {err:?}"
    );
    drop(holder);

    fs::write(staged_key_path(&p.key), [0u8; 32]).unwrap();
    let err = run_keys_seal(&p.key, &p.evidence_key, &FakeSealer::default(), false).unwrap_err();
    assert!(
        matches!(
            err,
            EnrollmentCliError::BiometricStore(BiometricStoreError::KeyRotationInProgress)
        ),
        "{err:?}"
    );
    fs::remove_file(staged_key_path(&p.key)).unwrap();

    assert_eq!(fs::read(&p.key).unwrap(), key, "the plain key is untouched");
    assert!(!sealed_key_path(&p.key).exists());
    assert!(!p.evidence_key.exists(), "no evidence key is created");
}

#[test]
fn test_ksl14_seal_unseal_store_build_and_rekey_on_a_sealed_store() {
    let p = paths();
    enroll(&p, 1);
    let master = MasterKey::load_existing(&p.key).unwrap();
    let evidence = soos_evidence_store::MasterKey::load_or_create(&p.evidence_key).unwrap();
    soos_evidence_store::EvidenceStore::new(
        soos_evidence_store::EvidenceConfig::enabled_with_dir(
            p.evidence_dir.clone(),
            p.evidence_key.clone(),
        ),
        evidence.clone(),
    )
    .store_snapshot(1000, "PasswordFailed", b"frame", None, None)
    .unwrap();
    let sealer = FakeSealer::default();

    let summary = run_keys_seal(&p.key, &p.evidence_key, &sealer, false).unwrap();
    assert_eq!(summary.master_key, "sealed");
    assert_eq!(summary.evidence_key, "sealed");
    let json = format_key_seal_json(&summary);
    let hex: String = master
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert!(
        !json.contains(&hex),
        "the summary never carries key material"
    );
    assert!(json.contains("\"master_key\"") && json.contains("\"evidence_key\""));
    assert!(
        !p.key.exists() && !p.evidence_key.exists(),
        "plain key files removed"
    );
    assert_eq!(key_storage(&p.key).unwrap(), KeyStorage::Sealed);
    assert_eq!(key_storage(&p.evidence_key).unwrap(), KeyStorage::Sealed);

    // A store build reads the sealed key and never mints a plain one.
    let store = open_store_for_write_with(&p.key, &p.bio, &sealer).unwrap();
    assert!(store.get(1).unwrap().is_some());
    drop(store);
    assert!(!p.key.exists());

    // Rekey re-seals both keys; no plain key appears.
    let summary = run_rekey_with_sealer(
        &p.key,
        &p.bio,
        &p.evidence_dir,
        &p.evidence_key,
        &sealer,
        false,
    )
    .unwrap();
    assert!(!summary.has_failures(), "{summary:?}");
    assert_eq!(summary.templates.rewritten, 1);
    assert!(summary.evidence.skipped.is_none());
    assert!(!p.key.exists() && !p.evidence_key.exists());
    assert!(!staged_key_path(&sealed_key_path(&p.key)).exists());
    let rotated = unseal_key_if_sealed(&p.key, &sealer).unwrap().unwrap();
    assert_ne!(
        &*rotated,
        master.as_bytes(),
        "the sealed master key was rotated"
    );
    let rotated_ev = unseal_key_if_sealed(&p.evidence_key, &sealer)
        .unwrap()
        .unwrap();
    assert_ne!(
        &*rotated_ev,
        evidence.as_bytes(),
        "the sealed evidence key was rotated"
    );

    // Unseal restores plain files holding the current keys.
    let summary = run_keys_unseal(&p.key, &p.evidence_key, &sealer, false).unwrap();
    assert_eq!(summary.master_key, "unsealed");
    assert_eq!(summary.evidence_key, "unsealed");
    assert_eq!(fs::read(&p.key).unwrap(), &*rotated);
    assert_eq!(fs::read(&p.evidence_key).unwrap(), &*rotated_ev);
    assert!(!sealed_key_path(&p.key).exists());
    assert!(!sealed_key_path(&p.evidence_key).exists());
    let store = BiometricStore::new(&p.bio, MasterKey::load_existing(&p.key).unwrap()).unwrap();
    assert!(store.get(1).unwrap().is_some());
}
