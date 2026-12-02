//! Key rotation and store-aware key loading of the evidence store (GitHub #494, finding #635
//! XCRY-01; spec AI/architect_spec_key_protection.md §3.3, §3.6; rows KPR7-KPR10).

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

use soos_evidence_store::crypto::{decrypt_snapshot_payload, encrypt_payload, PayloadFormat};
use soos_evidence_store::{
    rekey_snapshot_store, EvidenceConfig, EvidenceStore, EvidenceStoreError, MasterKey,
};
use tempfile::TempDir;

struct Fixture {
    _temp: TempDir,
    base: PathBuf,
    key_path: PathBuf,
}

fn fixture() -> Fixture {
    let temp = TempDir::new().unwrap();
    let base = temp.path().join("evidence");
    let key_path = temp.path().join("evidence.key");
    Fixture {
        _temp: temp,
        base,
        key_path,
    }
}

fn store_with(fx: &Fixture, key: MasterKey) -> EvidenceStore {
    let config = EvidenceConfig {
        enabled: true,
        base_dir: fx.base.clone(),
        key_path: fx.key_path.clone(),
        retention_days: 7,
        daily_cap_per_uid: 100,
    };
    EvidenceStore::new(config, key)
}

fn store_one(store: &EvidenceStore, date: &str, ts: u64) -> PathBuf {
    store
        .store_snapshot(1000, "PasswordFailed", b"frame", Some(date), Some(ts))
        .unwrap()
        .path
}

fn binding(path: &Path) -> (String, String) {
    let date = path
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let name = path.file_name().unwrap().to_str().unwrap();
    (date, name.split('.').next().unwrap().to_string())
}

fn decrypts_with(key: &MasterKey, path: &Path, data: &[u8]) -> Option<PayloadFormat> {
    let (date, id) = binding(path);
    decrypt_snapshot_payload(key, &date, &id, data)
        .ok()
        .map(|(_, format)| format)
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

fn staged(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.next", path.display()))
}

#[test]
fn test_kpr7_rekey_rewrites_every_snapshot_and_retires_the_old_key() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    let store = store_with(&fx, old_key.clone());
    let bound = store_one(&store, "2026-11-30", 1);
    let legacy = store_one(&store, "2026-12-01", 2);
    let record = store.load_snapshot(&legacy).unwrap();
    fs::write(
        &legacy,
        encrypt_payload(&old_key, &record.to_cbor().unwrap()).unwrap(),
    )
    .unwrap();
    let saved_bound = fs::read(&bound).unwrap();
    let before_bound = store.load_snapshot(&bound).unwrap();
    drop(store);

    let report = rekey_snapshot_store(&fx.base, &fx.key_path).unwrap();
    assert_eq!(report.rewritten, 2);
    assert_eq!(report.already_current, 0);
    assert!(!report.resumed);
    assert!(!staged(&fx.key_path).exists());
    let mode = fs::metadata(&fx.key_path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode, 0o600);

    let new_key = MasterKey::load_existing(&fx.key_path).unwrap();
    assert_ne!(new_key, old_key);
    let rotated = store_with(&fx, new_key.clone());
    assert_eq!(rotated.load_snapshot(&bound).unwrap(), before_bound);
    assert_eq!(rotated.load_snapshot(&legacy).unwrap(), record);
    for path in [&bound, &legacy] {
        let data = fs::read(path).unwrap();
        assert_eq!(
            decrypts_with(&new_key, path, &data),
            Some(PayloadFormat::BoundV2),
            "every snapshot is bound under the new key"
        );
        assert_eq!(decrypts_with(&old_key, path, &data), None);
    }
    assert_eq!(
        decrypts_with(&new_key, &bound, &saved_bound),
        None,
        "a residual copy is not readable with the current key"
    );
}

#[test]
fn test_kpr8_rekey_refuses_an_undecryptable_snapshot_and_writes_nothing() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    let good = store_one(&store_with(&fx, old_key), "2026-12-01", 1);
    let foreign = store_one(
        &store_with(&fx, MasterKey::generate().unwrap()),
        "2026-12-01",
        2,
    );
    let key_before = fs::read(&fx.key_path).unwrap();
    let good_before = fs::read(&good).unwrap();
    let foreign_before = fs::read(&foreign).unwrap();

    match rekey_snapshot_store(&fx.base, &fx.key_path) {
        Err(EvidenceStoreError::RekeyUndecryptable { path }) => assert_eq!(path, foreign),
        other => panic!("expected RekeyUndecryptable, got {other:?}"),
    }
    assert_eq!(fs::read(&fx.key_path).unwrap(), key_before);
    assert!(!staged(&fx.key_path).exists());
    assert_eq!(fs::read(&good).unwrap(), good_before);
    assert_eq!(fs::read(&foreign).unwrap(), foreign_before);
}

#[test]
fn test_kpr9_rekey_resumes_an_interrupted_rotation() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    let staged_key = MasterKey::generate().unwrap();
    let under_old = store_one(&store_with(&fx, old_key), "2026-12-01", 1);
    let under_new = store_one(&store_with(&fx, staged_key.clone()), "2026-12-01", 2);
    write_key(&staged(&fx.key_path), &staged_key);

    let report = rekey_snapshot_store(&fx.base, &fx.key_path).unwrap();
    assert!(report.resumed);
    assert_eq!(report.rewritten, 1);
    assert_eq!(report.already_current, 1);
    assert_eq!(MasterKey::load_existing(&fx.key_path).unwrap(), staged_key);
    let rotated = store_with(&fx, staged_key);
    rotated.load_snapshot(&under_old).unwrap();
    rotated.load_snapshot(&under_new).unwrap();
}

#[test]
fn test_kpr10_load_or_create_for_store_never_mints_over_existing_snapshots() {
    let fx = fixture();
    let key = MasterKey::load_or_create(&fx.key_path).unwrap();
    store_one(&store_with(&fx, key), "2026-12-01", 1);
    fs::remove_file(&fx.key_path).unwrap();

    match MasterKey::load_or_create_for_store(&fx.key_path, &fx.base) {
        Err(EvidenceStoreError::MissingKeyWithData { key_path }) => {
            assert_eq!(key_path, fx.key_path);
        }
        other => panic!("expected MissingKeyWithData, got {other:?}"),
    }
    assert!(!fx.key_path.exists());

    let fresh = fixture();
    MasterKey::load_or_create_for_store(&fresh.key_path, &fresh.base).unwrap();
    assert!(fresh.key_path.exists(), "an empty store still gets a key");
}
