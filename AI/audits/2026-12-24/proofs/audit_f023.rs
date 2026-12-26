//! Audit 2026-12-24, finding F-023, verifier V-high-2-repro (reproduction lens).
//!
//! Proof on the unit/mock level, hardware-free: `systemd-creds` is replaced by an in-memory fake
//! `CredentialSealer` (same stand-in as `key_sealing_tests.rs`), and the REAL shipped helper
//! `scripts/provision_master_key.sh` is run with `--state-dir` on a private temporary directory.
//! Nothing here touches `/var/lib/soos`, `/run/soos` or a live daemon.
//!
//! What is shown:
//!   A. sealed store (only `master.key.cred`) + helper run = a new unrelated plain `master.key`,
//!      `key_storage` = Incomplete, the daemon-start call `unseal_key_if_sealed` fails with
//!      `KeySealIncomplete`, and both documented recovery commands (`seal_key_file`,
//!      `unseal_key_file`) fail with `SealedKeyMismatch` and change nothing.
//!   A2. removing the minted plain file by hand repairs the store, and the next helper run
//!      (the next upgrade) breaks it again.
//!   B. key lost while a template exists: the Rust guard answers `MissingKeyWithData`; after the
//!      helper ran, the guard passes and the store opens with a key that decrypts nothing.
//!   C. control: with a plain key present the helper changes nothing (the harness discriminates).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Audit proof test uses direct assertions"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use soos_biometric_store::{
    key_storage, seal_key_file, sealed_key_path, unseal_key_file, unseal_key_if_sealed,
    BiometricStore, BiometricStoreError, BiometricTemplate, CredentialSealer, KeyStorage,
    MasterKey, SealOutcome,
};
use tempfile::TempDir;
use zeroize::Zeroizing;

/// In-memory stand-in for `systemd-creds` (copied from `key_sealing_tests.rs`): the "sealed"
/// form is `FAKE:<name>:` followed by the plaintext XOR 0x5A.
struct FakeSealer;

impl CredentialSealer for FakeSealer {
    fn check_available(&self, _require_tpm2: bool) -> Result<(), BiometricStoreError> {
        Ok(())
    }

    fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>, BiometricStoreError> {
        let mut out = format!("FAKE:{name}:").into_bytes();
        out.extend(plaintext.iter().map(|b| b ^ 0x5A));
        Ok(out)
    }

    fn unseal(&self, name: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BiometricStoreError> {
        let prefix = format!("FAKE:{name}:");
        let body = sealed
            .strip_prefix(prefix.as_bytes())
            .ok_or_else(|| BiometricStoreError::CredentialCommand("name mismatch".into()))?;
        Ok(Zeroizing::new(body.iter().map(|b| b ^ 0x5A).collect()))
    }
}

/// Private state directory standing for `/var/lib/soos`. Created under `SOOS_AUDIT_TMP` when it is set, otherwise under the system temporary directory.
fn state_dir() -> TempDir {
    let dir = match std::env::var_os("SOOS_AUDIT_TMP") {
        Some(base) => tempfile::Builder::new()
            .prefix("f023-")
            .tempdir_in(PathBuf::from(base))
            .unwrap(),
        None => TempDir::new().unwrap(),
    };
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

fn helper_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/provision_master_key.sh")
}

/// Runs the shipped provisioning helper exactly as the package scriptlets do
/// (`provision-master-key --state-dir <dir>`); returns (exit ok, stdout).
fn run_helper(state: &Path) -> (bool, String) {
    let out = Command::new("sh")
        .arg(helper_script())
        .arg("--state-dir")
        .arg(state)
        .output()
        .expect("the helper script runs");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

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

#[test]
fn a_helper_mints_plain_key_beside_sealed_key_and_no_command_recovers() {
    let state = state_dir();
    let key = state.path().join("master.key");
    let cred = sealed_key_path(&key);
    let sealer = FakeSealer;

    // First install, then the owner opts in: `soos-enroll keys seal --tpm2`.
    let original = *MasterKey::load_or_create(&key).unwrap().as_bytes();
    assert_eq!(seal_key_file(&key, &sealer).unwrap(), SealOutcome::Done);
    assert_eq!(key_storage(&key).unwrap(), KeyStorage::Sealed);
    assert!(!key.exists(), "sealing removed the plain key file");
    assert!(cred.exists());
    // The daemon start path works on the sealed store.
    let loaded = unseal_key_if_sealed(&key, &sealer).unwrap().unwrap();
    assert_eq!(*loaded, original);

    // A package upgrade (or installer re-run) calls the helper.
    let (ok, stdout) = run_helper(state.path());
    println!("helper on a sealed store: ok={ok} stdout={stdout:?}");
    assert!(ok, "the helper exits 0");
    assert!(
        stdout.contains("master key generated"),
        "the helper reports a NEW key on a sealed store: {stdout:?}"
    );

    // DEFECT 1: a plain key now sits beside the sealed credential, and it is another key.
    assert!(key.exists(), "a plain master.key was minted beside master.key.cred");
    let minted = fs::read(&key).unwrap();
    assert_eq!(minted.len(), 32);
    assert_ne!(minted.as_slice(), original.as_slice(), "the minted key is unrelated");
    assert_eq!(key_storage(&key).unwrap(), KeyStorage::Incomplete);

    // DEFECT 2: the call the daemon makes at start (pipeline.rs) now fails: the start stops.
    let start = unseal_key_if_sealed(&key, &sealer);
    println!("daemon start call: {:?}", start.as_ref().map(|_| "key").map_err(ToString::to_string));
    assert!(matches!(
        start,
        Err(BiometricStoreError::KeySealIncomplete { .. })
    ));

    // DEFECT 3: the error text names two commands; both refuse and change nothing.
    let reseal = seal_key_file(&key, &sealer);
    println!("keys seal --tpm2 again: {:?}", reseal.as_ref().map_err(ToString::to_string));
    assert!(matches!(
        reseal,
        Err(BiometricStoreError::SealedKeyMismatch { .. })
    ));
    let unseal = unseal_key_file(&key, &sealer);
    println!("keys unseal again: {:?}", unseal.as_ref().map_err(ToString::to_string));
    assert!(matches!(
        unseal,
        Err(BiometricStoreError::SealedKeyMismatch { .. })
    ));
    assert_eq!(key_storage(&key).unwrap(), KeyStorage::Incomplete);
    assert_eq!(fs::read(&key).unwrap(), minted, "the minted key is still there");
    assert!(cred.exists(), "the credential is still there");
}

#[test]
fn a2_manual_removal_repairs_and_the_next_helper_run_breaks_it_again() {
    let state = state_dir();
    let key = state.path().join("master.key");
    let sealer = FakeSealer;

    let original = *MasterKey::load_or_create(&key).unwrap().as_bytes();
    assert_eq!(seal_key_file(&key, &sealer).unwrap(), SealOutcome::Done);

    assert!(run_helper(state.path()).0);
    assert_eq!(key_storage(&key).unwrap(), KeyStorage::Incomplete);

    // The only way out: root deletes the minted plain file by hand. The real key was never
    // lost: the credential still decrypts to it.
    fs::remove_file(&key).unwrap();
    assert_eq!(key_storage(&key).unwrap(), KeyStorage::Sealed);
    let loaded = unseal_key_if_sealed(&key, &sealer).unwrap().unwrap();
    assert_eq!(*loaded, original);

    // The next upgrade runs the helper again: same broken state again.
    assert!(run_helper(state.path()).0);
    assert_eq!(key_storage(&key).unwrap(), KeyStorage::Incomplete);
    assert!(matches!(
        unseal_key_if_sealed(&key, &sealer),
        Err(BiometricStoreError::KeySealIncomplete { .. })
    ));
}

#[test]
fn b_helper_mints_a_key_over_existing_templates_and_defeats_the_missing_key_guard() {
    let state = state_dir();
    let key = state.path().join("master.key");
    let bio = state.path().join("biometrics");

    // A plain store with one enrolled template.
    let original = MasterKey::load_or_create_for_store(&key, &bio).unwrap();
    let original_bytes = *original.as_bytes();
    let store = BiometricStore::new(&bio, original).unwrap();
    store.enroll(&template(1000, 0.25)).unwrap();
    assert!(store.get(1000).unwrap().is_some());
    drop(store);

    // The key file is lost (restore without the key, operator error).
    fs::remove_file(&key).unwrap();

    // The Rust side refuses to mint and says so (GitHub #635).
    let guard = MasterKey::refuse_mint_over_data(&key, &bio);
    println!("guard before the helper: {:?}", guard.as_ref().map_err(ToString::to_string));
    assert!(matches!(
        guard,
        Err(BiometricStoreError::MissingKeyWithData { .. })
    ));
    assert!(!key.exists(), "the guard created nothing");

    // The next upgrade (on NixOS: the next daemon start, ExecStartPre) runs the helper.
    let (ok, stdout) = run_helper(state.path());
    println!("helper on a store with templates and no key: ok={ok} stdout={stdout:?}");
    assert!(ok);
    assert!(stdout.contains("master key generated"));

    // DEFECT: the guard now passes, and the daemon path loads a key that decrypts nothing.
    MasterKey::refuse_mint_over_data(&key, &bio).expect("the guard no longer fires");
    let minted = MasterKey::load_or_create_for_store(&key, &bio).unwrap();
    assert_ne!(*minted.as_bytes(), original_bytes);
    let store = BiometricStore::new(&bio, minted).unwrap();
    let read = store.get(1000);
    println!(
        "template read with the minted key: {:?}",
        read.as_ref().map(Option::is_some).map_err(ToString::to_string)
    );
    assert!(
        !matches!(read, Ok(Some(_))),
        "the enrolled template is not readable with the minted key"
    );
    assert!(
        !matches!(read, Err(BiometricStoreError::MissingKeyWithData { .. })),
        "the clear missing-key diagnostic is gone"
    );
}

#[test]
fn c_control_helper_keeps_an_existing_plain_key() {
    let state = state_dir();
    let key = state.path().join("master.key");

    let original = *MasterKey::load_or_create(&key).unwrap().as_bytes();
    let (ok, stdout) = run_helper(state.path());
    println!("helper on a plain store: ok={ok} stdout={stdout:?}");
    assert!(ok);
    assert!(stdout.contains("already present"));
    assert_eq!(fs::read(&key).unwrap().as_slice(), original.as_slice());
    assert_eq!(key_storage(&key).unwrap(), KeyStorage::Plain);
}
