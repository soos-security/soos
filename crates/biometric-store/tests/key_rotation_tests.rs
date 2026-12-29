//! Key rotation, key lock and store-aware key loading of the biometric store (GitHub #494,
//! finding #635 XCRY-01; spec AI/architect_spec_key_protection.md §3.3-§3.6; rows KPR1-KPR6).
//!
//! The rotation keeps the old key until every template is verified under the new one, resumes
//! an interrupted run, writes nothing when a template is unreadable with both keys, and never
//! mints a key over existing templates.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use soos_biometric_store::crypto::decrypt_template_payload;
use soos_biometric_store::{
    key_lock_path, rekey_template_store, rekey_template_store_allow_empty, staged_key_path,
    BiometricStore, BiometricStoreError, BiometricTemplate, KeyLock, MasterKey, PlainKeyCustody,
    KEY_LOCK_FILE_NAME, STAGED_KEY_SUFFIX,
};
use tempfile::TempDir;
use zeroize::Zeroizing;

fn template(uid: u32, value: f32) -> BiometricTemplate {
    BiometricTemplate::new(
        uid,
        "arcface_w600k_mbf".to_string(),
        "2.0.0".to_string(),
        1_700_000_000,
        Zeroizing::new(vec![value; 512]),
    )
    .unwrap()
}

struct Fixture {
    _temp: TempDir,
    key_path: PathBuf,
    bio_dir: PathBuf,
}

fn fixture() -> Fixture {
    let temp = TempDir::new().unwrap();
    let key_path = temp.path().join("master.key");
    let bio_dir = temp.path().join("biometrics");
    Fixture {
        _temp: temp,
        key_path,
        bio_dir,
    }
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

fn template_file(dir: &Path, uid: u32) -> PathBuf {
    dir.join(format!("{uid}.cbor.enc"))
}

#[test]
fn test_kpr1_rekey_keeps_remaining_templates_and_retires_the_old_key() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    let store = BiometricStore::new(&fx.bio_dir, old_key.clone()).unwrap();
    store.enroll(&template(1, 0.1)).unwrap();
    store.enroll(&template(2, 0.2)).unwrap();
    let saved_uid1 = fs::read(template_file(&fx.bio_dir, 1)).unwrap();
    assert!(store.delete(1).unwrap());
    drop(store);

    let report = rekey_template_store(&fx.bio_dir, &fx.key_path).unwrap();
    assert_eq!(report.rewritten, 1, "only uid 2 remains to rewrite");
    assert_eq!(report.already_current, 0);
    assert!(!report.resumed);

    let new_key = MasterKey::load_existing(&fx.key_path).unwrap();
    assert_ne!(new_key, old_key, "the key file holds a fresh key");
    assert!(
        !staged_key_path(&fx.key_path).exists(),
        "the staged key is renamed over the key file"
    );
    let mode = fs::metadata(&fx.key_path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o600, "the rotated key stays private");

    let rotated = BiometricStore::new(&fx.bio_dir, new_key.clone()).unwrap();
    let uid2 = rotated.get(2).unwrap().expect("uid 2 still verifies");
    assert_eq!(uid2.uid, 2);
    assert_eq!(uid2.embedding.as_slice(), &[0.2_f32; 512][..]);

    assert!(
        decrypt_template_payload(&new_key, 1, &saved_uid1).is_err(),
        "a residual copy of the deleted template is not readable with the current key"
    );
    let uid2_bytes = fs::read(template_file(&fx.bio_dir, 2)).unwrap();
    assert!(
        decrypt_template_payload(&old_key, 2, &uid2_bytes).is_err(),
        "the remaining template no longer depends on the retired key"
    );
}

#[test]
fn test_kpr2_rekey_resumes_an_interrupted_rotation() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    let staged = MasterKey::generate().unwrap();
    // Interrupted run: the staged key exists, uid 1 is already under it, uid 2 is not.
    BiometricStore::new(&fx.bio_dir, old_key.clone())
        .unwrap()
        .enroll(&template(2, 0.2))
        .unwrap();
    BiometricStore::new(&fx.bio_dir, staged.clone())
        .unwrap()
        .enroll(&template(1, 0.1))
        .unwrap();
    write_key(&staged_key_path(&fx.key_path), &staged);

    let report = rekey_template_store(&fx.bio_dir, &fx.key_path).unwrap();
    assert!(
        report.resumed,
        "an existing staged key is resumed, never replaced"
    );
    assert_eq!(report.rewritten, 1);
    assert_eq!(report.already_current, 1);

    let committed = MasterKey::load_existing(&fx.key_path).unwrap();
    assert_eq!(committed, staged, "the staged key becomes the key");
    assert!(!staged_key_path(&fx.key_path).exists());
    let rotated = BiometricStore::new(&fx.bio_dir, committed).unwrap();
    assert!(rotated.get(1).unwrap().is_some());
    assert!(rotated.get(2).unwrap().is_some());
}

#[test]
fn test_kpr3_rekey_refuses_an_undecryptable_template_and_writes_nothing() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    BiometricStore::new(&fx.bio_dir, old_key)
        .unwrap()
        .enroll(&template(1, 0.1))
        .unwrap();
    let foreign = MasterKey::generate().unwrap();
    BiometricStore::new(&fx.bio_dir, foreign)
        .unwrap()
        .enroll(&template(7, 0.7))
        .unwrap();
    let key_before = fs::read(&fx.key_path).unwrap();
    let uid1_before = fs::read(template_file(&fx.bio_dir, 1)).unwrap();
    let uid7_before = fs::read(template_file(&fx.bio_dir, 7)).unwrap();

    let err = rekey_template_store(&fx.bio_dir, &fx.key_path).unwrap_err();
    match err {
        BiometricStoreError::RekeyUndecryptable { path } => {
            assert_eq!(path, template_file(&fx.bio_dir, 7));
        }
        other => panic!("expected RekeyUndecryptable, got {other:?}"),
    }
    assert_eq!(fs::read(&fx.key_path).unwrap(), key_before, "key untouched");
    assert!(
        !staged_key_path(&fx.key_path).exists(),
        "a staged key created by the refused run is removed"
    );
    assert_eq!(
        fs::read(template_file(&fx.bio_dir, 1)).unwrap(),
        uid1_before
    );
    assert_eq!(
        fs::read(template_file(&fx.bio_dir, 7)).unwrap(),
        uid7_before
    );
}

#[test]
fn test_kpr4_rekey_never_follows_a_symlinked_staged_key() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    BiometricStore::new(&fx.bio_dir, old_key)
        .unwrap()
        .enroll(&template(1, 0.1))
        .unwrap();
    let target = fx.key_path.with_file_name("elsewhere");
    fs::write(&target, b"not a key").unwrap();
    std::os::unix::fs::symlink(&target, staged_key_path(&fx.key_path)).unwrap();
    let key_before = fs::read(&fx.key_path).unwrap();
    let uid1_before = fs::read(template_file(&fx.bio_dir, 1)).unwrap();

    assert!(rekey_template_store(&fx.bio_dir, &fx.key_path).is_err());
    assert_eq!(
        fs::read(&target).unwrap(),
        b"not a key",
        "target never written"
    );
    assert_eq!(fs::read(&fx.key_path).unwrap(), key_before);
    assert_eq!(
        fs::read(template_file(&fx.bio_dir, 1)).unwrap(),
        uid1_before
    );
    assert!(fs::symlink_metadata(staged_key_path(&fx.key_path))
        .unwrap()
        .file_type()
        .is_symlink());
}

#[test]
fn test_kpr5_load_or_create_for_store_never_mints_over_existing_templates() {
    let fx = fixture();
    let key = MasterKey::load_or_create(&fx.key_path).unwrap();
    BiometricStore::new(&fx.bio_dir, key)
        .unwrap()
        .enroll(&template(1, 0.1))
        .unwrap();
    fs::remove_file(&fx.key_path).unwrap();

    match MasterKey::load_or_create_for_store(&fx.key_path, &fx.bio_dir) {
        Err(BiometricStoreError::MissingKeyWithData { key_path }) => {
            assert_eq!(key_path, fx.key_path);
        }
        other => panic!("expected MissingKeyWithData, got {other:?}"),
    }
    assert!(
        !fx.key_path.exists(),
        "no key is minted over existing templates"
    );

    // An empty or missing store still gets a fresh key on first use.
    let fresh = fixture();
    let minted = MasterKey::load_or_create_for_store(&fresh.key_path, &fresh.bio_dir).unwrap();
    assert_eq!(MasterKey::load_existing(&fresh.key_path).unwrap(), minted);
    let empty = fixture();
    fs::create_dir(&empty.bio_dir).unwrap();
    MasterKey::load_or_create_for_store(&empty.key_path, &empty.bio_dir).unwrap();
    assert!(empty.key_path.exists());
}

#[test]
fn test_kpr6_key_lock_shared_holders_exclude_a_rotation() {
    let fx = fixture();
    assert_eq!(
        key_lock_path(&fx.key_path),
        fx.key_path.with_file_name(KEY_LOCK_FILE_NAME)
    );
    assert_eq!(
        staged_key_path(&fx.key_path),
        PathBuf::from(format!("{}{STAGED_KEY_SUFFIX}", fx.key_path.display()))
    );
    let lock_path = key_lock_path(&fx.key_path);

    let first = KeyLock::acquire_shared(&lock_path, Duration::ZERO).unwrap();
    let second = KeyLock::acquire_shared(&lock_path, Duration::ZERO).unwrap();
    let mode = fs::metadata(&lock_path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o600);
    assert!(matches!(
        KeyLock::try_acquire_exclusive(&lock_path),
        Err(BiometricStoreError::KeyInUse)
    ));
    drop(first);
    drop(second);

    let exclusive = KeyLock::try_acquire_exclusive(&lock_path).unwrap();
    assert!(matches!(
        KeyLock::acquire_shared(&lock_path, Duration::from_millis(50)),
        Err(BiometricStoreError::KeyRotationInProgress)
    ));
    drop(exclusive);

    // A symlinked lock path is refused and its target never created.
    let other = fixture();
    fs::create_dir_all(other.key_path.parent().unwrap()).unwrap();
    let target = other.key_path.with_file_name("target");
    std::os::unix::fs::symlink(&target, key_lock_path(&other.key_path)).unwrap();
    assert!(KeyLock::acquire_shared(&key_lock_path(&other.key_path), Duration::ZERO).is_err());
    assert!(!target.exists());
}

/// ESP1 (GitHub #949): a rotation pointed at a directory without any template, or at a missing
/// one, never replaces the key of the store that lives elsewhere.
#[test]
fn test_esp1_rekey_of_an_empty_or_missing_store_keeps_the_key() {
    for present in [true, false] {
        let fx = fixture();
        let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
        let elsewhere = fx.key_path.with_file_name("relocated");
        BiometricStore::new(&elsewhere, old_key.clone())
            .unwrap()
            .enroll(&template(1, 0.1))
            .unwrap();
        if present {
            // Neither a stray file nor a directory with a template name is a template.
            BiometricStore::new(&fx.bio_dir, old_key.clone()).unwrap();
            fs::write(fx.bio_dir.join("README"), b"x").unwrap();
            fs::write(fx.bio_dir.join("007.cbor.enc"), b"x").unwrap();
            fs::create_dir(template_file(&fx.bio_dir, 5)).unwrap();
        }

        let err = rekey_template_store(&fx.bio_dir, &fx.key_path).unwrap_err();
        assert!(
            matches!(err, BiometricStoreError::EmptyStore { ref dir } if *dir == fx.bio_dir),
            "present: {present}, got {err:?}"
        );
        assert_eq!(MasterKey::load_existing(&fx.key_path).unwrap(), old_key);
        assert!(!staged_key_path(&fx.key_path).exists());
        assert_eq!(fx.bio_dir.exists(), present, "no directory is created");
        let store = BiometricStore::new(&elsewhere, old_key).unwrap();
        assert!(store.get(1).unwrap().is_some());
    }
}

/// ESP2: the confirmation rotates the key of an empty or missing store, and of that only: a
/// template that decrypts with neither key still stops the rotation.
#[test]
fn test_esp2_rekey_of_an_empty_store_needs_the_confirmation() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    let mut custody = PlainKeyCustody::new(&fx.key_path);
    let report = rekey_template_store_allow_empty(&fx.bio_dir, &mut custody).unwrap();
    assert_eq!((report.rewritten, report.already_current), (0, 0));
    let second = MasterKey::load_existing(&fx.key_path).unwrap();
    assert_ne!(second, old_key);

    BiometricStore::new(&fx.bio_dir, old_key)
        .unwrap()
        .enroll(&template(1, 0.1))
        .unwrap();
    let mut custody = PlainKeyCustody::new(&fx.key_path);
    assert!(matches!(
        rekey_template_store_allow_empty(&fx.bio_dir, &mut custody),
        Err(BiometricStoreError::RekeyUndecryptable { .. })
    ));
    assert_eq!(MasterKey::load_existing(&fx.key_path).unwrap(), second);
}

/// ESP3: an interrupted rotation resumed over an empty store is refused with both keys kept.
#[test]
fn test_esp3_resumed_rekey_of_an_empty_store_keeps_both_keys() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    let staged = MasterKey::generate().unwrap();
    write_key(&staged_key_path(&fx.key_path), &staged);

    assert!(matches!(
        rekey_template_store(&fx.bio_dir, &fx.key_path),
        Err(BiometricStoreError::EmptyStore { .. })
    ));
    assert_eq!(MasterKey::load_existing(&fx.key_path).unwrap(), old_key);
    assert_eq!(
        fs::read(staged_key_path(&fx.key_path)).unwrap(),
        staged.as_bytes()
    );
}
