//! `soos-enroll rekey`, the shared key lock of store builds and the honest `delete` message
//! (GitHub #494: #501 docs side, #572, #635; spec AI/architect_spec_key_protection.md
//! §3.1-§3.5; rows KPR11-KPR13).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use soos_biometric_store::{
    key_lock_path, staged_key_path, BiometricStore, BiometricStoreError, BiometricTemplate,
    KeyLock, MasterKey,
};
use soos_enrollment_cli::{
    open_store_for_write, run_rekey, EnrollmentCliError, DELETE_SUCCESS_MESSAGE,
    MEMORY_LOCK_REFUSED_WARNING, REKEY_DAEMON_RUNNING_HINT, REKEY_EXIT_KEY_IN_USE,
};
use tempfile::TempDir;
use zeroize::Zeroizing;

fn template(uid: u32) -> BiometricTemplate {
    BiometricTemplate::new(
        uid,
        "arcface_w600k_mbf".to_string(),
        "2.0.0".to_string(),
        1_700_000_000,
        Zeroizing::new(vec![0.25; 512]),
    )
    .unwrap()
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
    BiometricStore::new(&p.bio, key)
        .unwrap()
        .enroll(&template(uid))
        .unwrap();
}

fn write_key(path: &Path, key: &MasterKey) {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(key.as_bytes()).unwrap();
}

#[test]
fn test_kpr11_delete_message_and_memory_warning_are_honest() {
    let msg = DELETE_SUCCESS_MESSAGE;
    assert!(msg.contains("best effort"));
    assert!(msg.contains("decryptable while the current master key exists"));
    assert!(msg.contains("soos-enroll rekey"));
    assert!(msg.contains("full-disk encryption"));
    for overclaim in ["stay encrypted", "unrecoverable", "securely", "shredded"] {
        assert!(
            !msg.contains(overclaim),
            "delete message overclaims: {overclaim}"
        );
    }
    assert!(MEMORY_LOCK_REFUSED_WARNING.contains("swap"));
    assert!(!MEMORY_LOCK_REFUSED_WARNING.contains('\n'));
    assert_eq!(REKEY_EXIT_KEY_IN_USE, 75);
    assert!(REKEY_DAEMON_RUNNING_HINT.contains("systemctl stop soos-daemon"));
    // GitHub #832 PR 4: the app is named "the soos desktop app" (was "soos-gui").
    assert!(REKEY_DAEMON_RUNNING_HINT.contains("the soos desktop app"));
}

#[test]
fn test_kpr12_rekey_refuses_while_a_key_holder_runs_then_rotates() {
    let p = paths();
    enroll(&p, 1);
    enroll(&p, 2);
    let old_key = MasterKey::load_existing(&p.key).unwrap();

    let holder = KeyLock::acquire_shared(&key_lock_path(&p.key), Duration::ZERO).unwrap();
    let err = run_rekey(&p.key, &p.bio, &p.evidence_dir, &p.evidence_key, false).unwrap_err();
    assert!(
        matches!(
            err,
            EnrollmentCliError::BiometricStore(BiometricStoreError::KeyInUse)
        ),
        "got {err:?}"
    );
    assert_eq!(MasterKey::load_existing(&p.key).unwrap(), old_key);
    drop(holder);

    let summary = run_rekey(&p.key, &p.bio, &p.evidence_dir, &p.evidence_key, false).unwrap();
    assert_eq!(summary.templates.rewritten, 2);
    assert!(summary.templates.skipped.is_none());
    assert!(
        summary.evidence.skipped.is_some(),
        "a missing evidence key is skipped, never created"
    );
    assert!(!p.evidence_key.exists());
    let new_key = MasterKey::load_existing(&p.key).unwrap();
    assert_ne!(new_key, old_key);
    let store = BiometricStore::new(&p.bio, new_key).unwrap();
    assert!(store.get(1).unwrap().is_some());
    assert!(store.get(2).unwrap().is_some());
}

#[test]
fn test_kpr13_store_builds_hold_the_key_lock_and_never_mint_over_templates() {
    let p = paths();
    enroll(&p, 1);

    let store = open_store_for_write(&p.key, &p.bio).unwrap();
    assert!(
        matches!(
            KeyLock::try_acquire_exclusive(&key_lock_path(&p.key)),
            Err(BiometricStoreError::KeyInUse)
        ),
        "an open store keeps a rotation out"
    );
    drop(store);
    drop(KeyLock::try_acquire_exclusive(&key_lock_path(&p.key)).unwrap());

    // Unfinished rotation: refused before any key is used.
    write_key(&staged_key_path(&p.key), &MasterKey::generate().unwrap());
    assert!(matches!(
        open_store_for_write(&p.key, &p.bio),
        Err(EnrollmentCliError::BiometricStore(
            BiometricStoreError::KeyRotationInProgress
        ))
    ));
    fs::remove_file(staged_key_path(&p.key)).unwrap();

    // Missing key with templates present: no key is minted.
    fs::remove_file(&p.key).unwrap();
    assert!(matches!(
        open_store_for_write(&p.key, &p.bio),
        Err(EnrollmentCliError::BiometricStore(
            BiometricStoreError::MissingKeyWithData { .. }
        ))
    ));
    assert!(!p.key.exists());
}
