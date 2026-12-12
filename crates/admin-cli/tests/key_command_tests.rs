//! Contract tests of `soos-admin key list | revoke` (GitHub #817; ADR 2026-12-12 "Physical
//! Security Key Unlock (FIDO2) and Lock on Removal"; matrix HWK12): root only, revocation is
//! permanent, and nothing printed carries a credential id, a public key or a counter.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses direct assertions and unwrap"
)]

use std::process::Command;

use soos_admin_cli::hwkey::{
    format_json, format_table, list, require_root, revoke, KeyCommandError, DEFAULT_HWKEY_DIR,
};
use soos_hwkey::{CredentialId, CredentialRecord, KeyId, Label, PublicKey, StoreError, UserName};
use soos_hwkey_adapter::{CredentialStoreFile, MockAuthenticator, StoreFileError};

const CREDENTIAL: [u8; 24] = [0x6b; 24];

fn enrol(dir: &std::path::Path) -> (String, MockAuthenticator) {
    let mock = MockAuthenticator::new(0x21, &CREDENTIAL, "1234");
    let kid = KeyId::from_bytes([0x3c; 16]).unwrap();
    CredentialStoreFile::new(dir)
        .update(|s| {
            s.enroll(CredentialRecord::fido2(
                kid,
                UserName::parse("alice").unwrap(),
                Label::parse("yubikey").unwrap(),
                CredentialId::new(mock.credential_id()).unwrap(),
                PublicKey::from_sec1(&mock.public_key()).unwrap(),
                7,
            ))
        })
        .unwrap();
    (kid.to_hex(), mock)
}

#[test]
fn test_hwk12_list_and_revoke() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    assert!(list(&dir).unwrap().is_empty());
    assert_eq!(format_table(&[]), "No physical key enrolled.\n");
    let (kid, _) = enrol(&dir);
    let rows = list(&dir).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key_id, kid);
    assert_eq!(
        (rows[0].user.as_str(), rows[0].label.as_str()),
        ("alice", "yubikey")
    );
    assert_eq!((rows[0].kind, rows[0].status), ("fido2", "active"));
    let revoked = revoke(&dir, &kid).unwrap();
    assert_eq!(revoked.status, "revoked");
    assert_eq!(list(&dir).unwrap()[0].status, "revoked");
    assert_eq!(
        revoke(&dir, &kid).unwrap_err(),
        KeyCommandError::Store(StoreFileError::Store(StoreError::AlreadyRevoked))
    );
    assert_eq!(
        revoke(&dir, &"7".repeat(32)).unwrap_err(),
        KeyCommandError::Store(StoreFileError::Store(StoreError::NotFound))
    );
    assert_eq!(
        revoke(&dir, "not-a-key").unwrap_err(),
        KeyCommandError::InvalidKeyId
    );
}

#[test]
fn test_hwk12_output_carries_no_credential_material() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("hwkey");
    let (_, mock) = enrol(&dir);
    let rows = list(&dir).unwrap();
    let printed = format!("{}{}{rows:?}", format_table(&rows), format_json(&rows));
    assert!(!printed.contains("6b6b"), "credential id leaked: {printed}");
    let point: String = mock.public_key()[1..9]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert!(!printed.contains(&point), "public key leaked: {printed}");
    assert!(
        !printed.contains(" 7\n") && !printed.contains("\"7\""),
        "counter leaked: {printed}"
    );
}

#[test]
fn test_hwk12_root_only() {
    assert_eq!(require_root(0), Ok(()));
    assert_eq!(require_root(1000), Err(KeyCommandError::NotRoot));
    assert_eq!(DEFAULT_HWKEY_DIR, "/var/lib/soos/hwkey");
    if nix::unistd::geteuid().is_root() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    for args in [
        vec!["key", "list", "--dir"],
        vec!["key", "revoke", "3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c", "--dir"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_soos-admin"))
            .args(&args)
            .arg(tmp.path())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("needs root"), "{stderr}");
    }
    assert_eq!(
        std::fs::read_dir(tmp.path()).unwrap().count(),
        0,
        "nothing written"
    );
}
