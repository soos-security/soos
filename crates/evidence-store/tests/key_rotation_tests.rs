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
    rekey_snapshot_store, rekey_snapshot_store_allow_empty, EvidenceConfig, EvidenceStore,
    EvidenceStoreError, MasterKey, PlainKeyCustody,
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

/// ESP4 (GitHub #949): a rotation pointed at a base directory without any snapshot, or at a
/// missing one, never replaces the key of the store that lives elsewhere.
#[test]
fn test_esp4_rekey_of_an_empty_or_missing_store_keeps_the_key() {
    for present in [true, false] {
        let fx = fixture();
        let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
        let elsewhere = Fixture {
            _temp: TempDir::new().unwrap(),
            base: fx.key_path.with_file_name("relocated"),
            key_path: fx.key_path.clone(),
        };
        let snapshot = store_one(
            &store_with(&elsewhere, old_key.clone()),
            "2026-12-01",
            1_796_083_200,
        );
        if present {
            // An empty partition, and a snapshot name outside a partition, hold no snapshot.
            fs::create_dir_all(fx.base.join("2026-12-01")).unwrap();
            fs::write(fx.base.join("2026-12-01").join("notes.txt"), b"x").unwrap();
            fs::create_dir(fx.base.join("other")).unwrap();
            fs::write(fx.base.join("other").join("stray.enc"), b"x").unwrap();
        }

        let err = rekey_snapshot_store(&fx.base, &fx.key_path).unwrap_err();
        assert!(
            matches!(err, EvidenceStoreError::EmptyStore { ref dir } if *dir == fx.base),
            "present: {present}, got {err:?}"
        );
        assert_eq!(MasterKey::load_existing(&fx.key_path).unwrap(), old_key);
        assert!(!staged(&fx.key_path).exists());
        assert_eq!(fx.base.exists(), present, "no directory is created");
        let data = fs::read(&snapshot).unwrap();
        assert!(decrypts_with(&old_key, &snapshot, &data).is_some());
    }
}

/// ESP5: the confirmation rotates the key of an empty store; a resumed rotation without it is
/// refused with both keys kept.
#[test]
fn test_esp5_rekey_of_an_empty_store_needs_the_confirmation() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
    let next = MasterKey::generate().unwrap();
    write_key(&staged(&fx.key_path), &next);
    assert!(matches!(
        rekey_snapshot_store(&fx.base, &fx.key_path),
        Err(EvidenceStoreError::EmptyStore { .. })
    ));
    assert_eq!(MasterKey::load_existing(&fx.key_path).unwrap(), old_key);
    assert_eq!(fs::read(staged(&fx.key_path)).unwrap(), next.as_bytes());

    let mut custody = PlainKeyCustody::new(&fx.key_path);
    let report = rekey_snapshot_store_allow_empty(&fx.base, &fx.key_path, &mut custody).unwrap();
    assert!(report.resumed);
    assert_eq!((report.rewritten, report.already_current), (0, 0));
    assert_eq!(MasterKey::load_existing(&fx.key_path).unwrap(), next);
}

/// ESP15 (GitHub #949): the store does not follow symbolic links, so a linked partition or
/// snapshot would stay under the replaced key. The rotation refuses and names the link, whatever
/// the confirmation.
#[test]
fn test_esp15_rekey_refuses_a_linked_partition_or_snapshot() {
    for linked_partition in [true, false] {
        let fx = fixture();
        let old_key = MasterKey::load_or_create(&fx.key_path).unwrap();
        let store = store_with(&fx, old_key.clone());
        let kept = store_one(&store, "2026-12-01", 1_796_083_200);
        let moved = store_one(&store, "2026-12-02", 1_796_169_600);
        let (from, to) = if linked_partition {
            (
                moved.parent().unwrap().to_path_buf(),
                fx.key_path.with_file_name("2026-12-02"),
            )
        } else {
            (moved.clone(), fx.key_path.with_file_name("moved.enc"))
        };
        fs::rename(&from, &to).unwrap();
        std::os::unix::fs::symlink(&to, &from).unwrap();
        let before = fs::read(&kept).unwrap();

        let mut custody = PlainKeyCustody::new(&fx.key_path);
        for result in [
            rekey_snapshot_store(&fx.base, &fx.key_path),
            rekey_snapshot_store_allow_empty(&fx.base, &fx.key_path, &mut custody),
        ] {
            let message = result.unwrap_err().to_string();
            assert!(message.contains(from.to_str().unwrap()), "{message}");
        }
        assert_eq!(MasterKey::load_existing(&fx.key_path).unwrap(), old_key);
        assert!(!staged(&fx.key_path).exists());
        assert_eq!(fs::read(&kept).unwrap(), before);
    }
}
