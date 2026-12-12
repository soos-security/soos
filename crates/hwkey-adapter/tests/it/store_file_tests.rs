//! HWK11: the root-only store file — `0600` atomic writes, refusal of symlinks, foreign or too
//! open entries, and nothing written when a change is refused.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};

use soos_hwkey::{CredentialId, CredentialRecord, KeyId, Label, PublicKey, StoreError, UserName};
use soos_hwkey_adapter::{CredentialStoreFile, MockAuthenticator, StoreFileError, STORE_FILE};

fn record(seed: u8, kid: u8, label: &str) -> CredentialRecord {
    let mock = MockAuthenticator::new(seed, &[seed; 16], "1234");
    CredentialRecord::fido2(
        KeyId::from_bytes([kid; 16]).unwrap(),
        UserName::parse("alice").unwrap(),
        Label::parse(label).unwrap(),
        CredentialId::new(mock.credential_id()).unwrap(),
        PublicKey::from_sec1(&mock.public_key()).unwrap(),
        0,
    )
}

fn mode(path: &std::path::Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

#[test]
fn test_hwk11_update_writes_0600_atomically_and_reloads() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    let file = CredentialStoreFile::new(&dir);
    assert!(file.load().unwrap().is_empty());
    file.update(|s| s.enroll(record(1, 1, "main"))).unwrap();
    file.update(|s| s.enroll(record(2, 2, "backup"))).unwrap();
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join(STORE_FILE)), 0o600);
    let loaded = file.load().unwrap();
    assert_eq!(loaded.len(), 2);
    file.update(|s| s.revoke(&KeyId::from_bytes([1; 16]).unwrap()))
        .unwrap();
    assert_eq!(
        file.update(|s| s.revoke(&KeyId::from_bytes([1; 16]).unwrap()))
            .unwrap_err(),
        StoreFileError::Store(StoreError::AlreadyRevoked)
    );
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(
        names.iter().all(|n| n == STORE_FILE || n == ".lock"),
        "{names:?}"
    );
}

#[test]
fn test_hwk11_refused_change_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let file = CredentialStoreFile::new(tmp.path().join("hwkey"));
    file.update(|s| s.enroll(record(1, 1, "main"))).unwrap();
    let before = fs::read(file.store_path()).unwrap();
    assert_eq!(
        file.update(|s| s.enroll(record(2, 1, "dup"))).unwrap_err(),
        StoreFileError::Store(StoreError::DuplicateKeyId)
    );
    assert_eq!(fs::read(file.store_path()).unwrap(), before);
}

#[test]
fn test_hwk11_untrusted_entries_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    let file = CredentialStoreFile::new(&dir);
    file.update(|s| s.enroll(record(1, 1, "main"))).unwrap();
    let store = file.store_path();

    fs::set_permissions(&store, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(file.load().unwrap_err(), StoreFileError::Permissions);
    fs::set_permissions(&store, fs::Permissions::from_mode(0o600)).unwrap();

    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(file.load().unwrap_err(), StoreFileError::Permissions);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();

    let real = tmp.path().join("elsewhere");
    fs::rename(&store, &real).unwrap();
    symlink(&real, &store).unwrap();
    assert_eq!(file.load().unwrap_err(), StoreFileError::Symlink);
    fs::remove_file(&store).unwrap();

    fs::write(&store, b"soos-hwkey-store v1\ngarbage\n").unwrap();
    fs::set_permissions(&store, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        file.load().unwrap_err(),
        StoreFileError::Store(StoreError::Malformed)
    );

    let linked = CredentialStoreFile::new(tmp.path().join("link"));
    symlink(&dir, tmp.path().join("link")).unwrap();
    assert_eq!(linked.load().unwrap_err(), StoreFileError::Symlink);
}

#[test]
fn test_hwk11_errors_carry_no_path() {
    let error = StoreFileError::Io(std::io::ErrorKind::NotFound).to_string();
    assert_eq!(error, "key store I/O failed: NotFound");
    assert!(StoreFileError::Busy.to_string().is_ascii());
}
