//! Opt-in TPM2 sealing of the store keys (GitHub #501 BSTO-03, batch 17 part B; spec
//! AI/architect_spec_key_sealing.md; rows KSL1-KSL8).
//!
//! Hardware-free (AI/MOCK_STRATEGY.md): `systemd-creds` is replaced by an in-memory fake
//! `CredentialSealer`. The contract: at every step at least one readable copy of the key exists,
//! a failed or mismatching seal/unseal changes nothing, a sealed key is read only from a safe
//! file, and a rotation of a sealed store stays sealed with the part A protocol.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::cell::Cell;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use soos_biometric_store::{
    credential_name, key_storage, rekey_template_store_with, rotation_pending, seal_key_file,
    sealed_key_path, staged_key_path, unseal_key_file, unseal_key_if_sealed, BiometricStore,
    BiometricStoreError, BiometricTemplate, CredentialSealer, KeyStorage, MasterKey, SealOutcome,
    SealedKeyCustody, SEALED_KEY_SUFFIX,
};
use tempfile::TempDir;
use zeroize::Zeroizing;

/// In-memory stand-in for `systemd-creds`: the "sealed" form is `FAKE:<name>:` followed by the
/// plaintext XOR 0x5A; failures are injected per operation.
#[derive(Default)]
struct FakeSealer {
    unavailable: bool,
    fail_seal: bool,
    corrupt_seal: bool,
    fail_unseal: bool,
    seals: Cell<usize>,
    unseals: Cell<usize>,
}

impl FakeSealer {
    fn blob(name: &str, plaintext: &[u8]) -> Vec<u8> {
        let mut out = format!("FAKE:{name}:").into_bytes();
        out.extend(plaintext.iter().map(|b| b ^ 0x5A));
        out
    }
}

impl CredentialSealer for FakeSealer {
    fn check_available(&self, _require_tpm2: bool) -> Result<(), BiometricStoreError> {
        if self.unavailable {
            return Err(BiometricStoreError::SealingUnavailable("fake".into()));
        }
        Ok(())
    }

    fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>, BiometricStoreError> {
        self.seals.set(self.seals.get() + 1);
        if self.fail_seal {
            return Err(BiometricStoreError::CredentialCommand("fake seal".into()));
        }
        let mut blob = Self::blob(name, plaintext);
        if self.corrupt_seal {
            let last = blob.len() - 1;
            blob[last] ^= 0xFF;
        }
        Ok(blob)
    }

    fn unseal(&self, name: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, BiometricStoreError> {
        self.unseals.set(self.unseals.get() + 1);
        if self.fail_unseal {
            return Err(BiometricStoreError::CredentialCommand("fake unseal".into()));
        }
        let prefix = format!("FAKE:{name}:");
        let body = sealed
            .strip_prefix(prefix.as_bytes())
            .ok_or_else(|| BiometricStoreError::CredentialCommand("name mismatch".into()))?;
        Ok(Zeroizing::new(body.iter().map(|b| b ^ 0x5A).collect()))
    }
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

struct Fixture {
    temp: TempDir,
    key: PathBuf,
    bio: PathBuf,
}

fn fixture() -> Fixture {
    let temp = TempDir::new().unwrap();
    let key = temp.path().join("master.key");
    let bio = temp.path().join("biometrics");
    Fixture { temp, key, bio }
}

fn write_private(path: &Path, bytes: &[u8]) {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(bytes).unwrap();
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

/// Directory entries other than the expected ones (temporary leftovers).
fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

#[test]
fn test_ksl1_paths_names_and_storage_states() {
    let fx = fixture();
    assert_eq!(SEALED_KEY_SUFFIX, ".cred");
    assert_eq!(
        sealed_key_path(&fx.key),
        fx.temp.path().join("master.key.cred")
    );
    assert_eq!(credential_name(&fx.key).unwrap(), "soos-master.key");
    assert_eq!(
        credential_name(&fx.temp.path().join("evidence.key")).unwrap(),
        "soos-evidence.key"
    );
    assert!(
        credential_name(&fx.temp.path().join("bad name:key")).is_err(),
        "a credential name is limited to [A-Za-z0-9._-]"
    );

    assert_eq!(key_storage(&fx.key).unwrap(), KeyStorage::Missing);
    write_private(&fx.key, &[7u8; 32]);
    assert_eq!(key_storage(&fx.key).unwrap(), KeyStorage::Plain);
    write_private(&sealed_key_path(&fx.key), b"sealed");
    assert_eq!(key_storage(&fx.key).unwrap(), KeyStorage::Incomplete);
    fs::remove_file(&fx.key).unwrap();
    assert_eq!(key_storage(&fx.key).unwrap(), KeyStorage::Sealed);
}

#[test]
fn test_ksl2_seal_writes_a_private_credential_then_removes_the_plain_key() {
    let fx = fixture();
    let key = MasterKey::load_or_create(&fx.key).unwrap();
    let sealer = FakeSealer::default();

    assert_eq!(seal_key_file(&fx.key, &sealer).unwrap(), SealOutcome::Done);
    let sealed = sealed_key_path(&fx.key);
    assert!(
        !fx.key.exists(),
        "the plain key file is removed after the verified seal"
    );
    assert_eq!(mode(&sealed), 0o600);
    assert!(
        sealer.unseals.get() >= 1,
        "the written credential is verified by a decrypt"
    );
    assert_eq!(
        names(fx.temp.path()),
        vec!["master.key.cred".to_string()],
        "no temporary file is left behind"
    );
    let bytes = unseal_key_if_sealed(&fx.key, &sealer)
        .unwrap()
        .expect("sealed key");
    assert_eq!(
        &*bytes,
        key.as_bytes(),
        "the sealed credential holds the same key"
    );

    assert_eq!(
        seal_key_file(&fx.key, &sealer).unwrap(),
        SealOutcome::AlreadyDone
    );
    let missing = fx.temp.path().join("evidence.key");
    assert_eq!(
        seal_key_file(&missing, &sealer).unwrap(),
        SealOutcome::NoKey
    );
    assert!(
        !sealed_key_path(&missing).exists(),
        "nothing is created for a missing key"
    );
}

#[test]
fn test_ksl3_interrupted_seal_resumes_only_when_both_copies_hold_the_same_key() {
    let fx = fixture();
    let key = MasterKey::load_or_create(&fx.key).unwrap();
    let sealer = FakeSealer::default();
    let sealed = sealed_key_path(&fx.key);

    // Crash after the credential was written, before the plain key was removed.
    write_private(
        &sealed,
        &FakeSealer::blob("soos-master.key", key.as_bytes()),
    );
    assert_eq!(
        seal_key_file(&fx.key, &sealer).unwrap(),
        SealOutcome::Resumed
    );
    assert!(!fx.key.exists());

    // A credential holding another key is never trusted over the plain key.
    let fx = fixture();
    let key = MasterKey::load_or_create(&fx.key).unwrap();
    let sealed = sealed_key_path(&fx.key);
    write_private(&sealed, &FakeSealer::blob("soos-master.key", &[9u8; 32]));
    let before = fs::read(&sealed).unwrap();
    let err = seal_key_file(&fx.key, &sealer).unwrap_err();
    assert!(
        matches!(err, BiometricStoreError::SealedKeyMismatch { .. }),
        "{err:?}"
    );
    assert_eq!(
        fs::read(&fx.key).unwrap(),
        key.as_bytes(),
        "plain key untouched"
    );
    assert_eq!(fs::read(&sealed).unwrap(), before, "credential untouched");
}

#[test]
fn test_ksl4_failed_seal_changes_nothing() {
    for sealer in [
        FakeSealer {
            fail_seal: true,
            ..FakeSealer::default()
        },
        FakeSealer {
            corrupt_seal: true,
            ..FakeSealer::default()
        },
        FakeSealer {
            fail_unseal: true,
            ..FakeSealer::default()
        },
    ] {
        let fx = fixture();
        let key = MasterKey::load_or_create(&fx.key).unwrap();
        assert!(seal_key_file(&fx.key, &sealer).is_err());
        assert_eq!(
            fs::read(&fx.key).unwrap(),
            key.as_bytes(),
            "plain key intact"
        );
        assert_eq!(mode(&fx.key), 0o600);
        assert_eq!(
            names(fx.temp.path()),
            vec!["master.key".to_string()],
            "no credential and no temporary file remain"
        );
    }
}

#[test]
fn test_ksl5_unseal_restores_the_plain_key_then_removes_the_credential() {
    let fx = fixture();
    let key = MasterKey::load_or_create(&fx.key).unwrap();
    let sealer = FakeSealer::default();
    seal_key_file(&fx.key, &sealer).unwrap();

    // A failed decrypt changes nothing.
    let failing = FakeSealer {
        fail_unseal: true,
        ..FakeSealer::default()
    };
    let sealed = sealed_key_path(&fx.key);
    let before = fs::read(&sealed).unwrap();
    assert!(unseal_key_file(&fx.key, &failing).is_err());
    assert_eq!(fs::read(&sealed).unwrap(), before);
    assert_eq!(names(fx.temp.path()), vec!["master.key.cred".to_string()]);

    assert_eq!(
        unseal_key_file(&fx.key, &sealer).unwrap(),
        SealOutcome::Done
    );
    assert_eq!(fs::read(&fx.key).unwrap(), key.as_bytes());
    assert_eq!(mode(&fx.key), 0o600);
    assert_eq!(names(fx.temp.path()), vec!["master.key".to_string()]);
    assert_eq!(
        MasterKey::load_existing(&fx.key).unwrap(),
        key,
        "the restored file passes the part A validation"
    );
    assert_eq!(
        unseal_key_file(&fx.key, &sealer).unwrap(),
        SealOutcome::AlreadyDone
    );

    // Interrupted unseal (both copies, same key): finished by removing the credential.
    write_private(
        &sealed,
        &FakeSealer::blob("soos-master.key", key.as_bytes()),
    );
    assert_eq!(
        unseal_key_file(&fx.key, &sealer).unwrap(),
        SealOutcome::Resumed
    );
    assert!(!sealed.exists());
}

#[test]
fn test_ksl6_sealed_key_is_read_only_from_a_safe_file() {
    let fx = fixture();
    let sealer = FakeSealer::default();
    assert!(
        unseal_key_if_sealed(&fx.key, &sealer).unwrap().is_none(),
        "missing"
    );
    write_private(&fx.key, &[3u8; 32]);
    assert!(
        unseal_key_if_sealed(&fx.key, &sealer).unwrap().is_none(),
        "plain"
    );
    assert_eq!(
        sealer.unseals.get(),
        0,
        "a plain store never calls systemd-creds"
    );

    let sealed = sealed_key_path(&fx.key);
    write_private(&sealed, &FakeSealer::blob("soos-master.key", &[3u8; 32]));
    let err = unseal_key_if_sealed(&fx.key, &sealer).unwrap_err();
    assert!(
        matches!(err, BiometricStoreError::KeySealIncomplete { .. }),
        "both copies present: fail closed until the command finishes ({err:?})"
    );
    fs::remove_file(&fx.key).unwrap();
    assert_eq!(
        &*unseal_key_if_sealed(&fx.key, &sealer).unwrap().unwrap(),
        &[3u8; 32]
    );

    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(
        unseal_key_if_sealed(&fx.key, &sealer).is_err(),
        "group bit refused"
    );
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o600)).unwrap();

    // Wrong plaintext length.
    fs::remove_file(&sealed).unwrap();
    write_private(&sealed, &FakeSealer::blob("soos-master.key", &[3u8; 31]));
    assert!(
        unseal_key_if_sealed(&fx.key, &sealer).is_err(),
        "31-byte key refused"
    );

    // Oversized credential.
    fs::remove_file(&sealed).unwrap();
    write_private(&sealed, &vec![b'A'; 64 * 1024]);
    assert!(
        unseal_key_if_sealed(&fx.key, &sealer).is_err(),
        "oversized refused"
    );

    // Symlinked credential.
    fs::remove_file(&sealed).unwrap();
    let target = fx.temp.path().join("elsewhere");
    write_private(&target, &FakeSealer::blob("soos-master.key", &[3u8; 32]));
    std::os::unix::fs::symlink(&target, &sealed).unwrap();
    assert!(
        unseal_key_if_sealed(&fx.key, &sealer).is_err(),
        "symlink refused"
    );
}

#[test]
fn test_ksl7_rekey_of_a_sealed_store_stays_sealed() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key).unwrap();
    let store = BiometricStore::new(&fx.bio, old_key.clone()).unwrap();
    store.enroll(&template(1, 0.1)).unwrap();
    store.enroll(&template(2, 0.2)).unwrap();
    drop(store);
    let sealer = FakeSealer::default();
    seal_key_file(&fx.key, &sealer).unwrap();

    let mut custody = SealedKeyCustody::new(&fx.key, &sealer).unwrap();
    let report = rekey_template_store_with(&fx.bio, &mut custody).unwrap();
    drop(custody);
    assert_eq!(report.rewritten, 2);
    assert!(!report.resumed);

    assert!(
        !fx.key.exists(),
        "no plain key is written by a sealed rotation"
    );
    assert!(!staged_key_path(&fx.key).exists());
    assert!(
        !staged_key_path(&sealed_key_path(&fx.key)).exists(),
        "staged credential committed"
    );
    assert_eq!(key_storage(&fx.key).unwrap(), KeyStorage::Sealed);
    assert_eq!(mode(&sealed_key_path(&fx.key)), 0o600);

    let new_bytes = unseal_key_if_sealed(&fx.key, &sealer).unwrap().unwrap();
    let new_key = MasterKey::from_bytes(*new_bytes);
    assert_ne!(new_key, old_key);
    let rotated = BiometricStore::new(&fx.bio, new_key).unwrap();
    assert_eq!(rotated.get(1).unwrap().unwrap().uid, 1);
    assert_eq!(rotated.get(2).unwrap().unwrap().uid, 2);
}

#[test]
fn test_ksl8_interrupted_sealed_rotation_is_pending_and_resumes() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key).unwrap();
    BiometricStore::new(&fx.bio, old_key)
        .unwrap()
        .enroll(&template(1, 0.3))
        .unwrap();
    let sealer = FakeSealer::default();
    seal_key_file(&fx.key, &sealer).unwrap();

    // Crash right after the staged credential was written.
    let staged = staged_key_path(&sealed_key_path(&fx.key));
    let staged_key = MasterKey::generate().unwrap();
    write_private(
        &staged,
        &FakeSealer::blob("soos-master.key", staged_key.as_bytes()),
    );
    assert!(
        rotation_pending(&fx.key),
        "a staged credential is an unfinished rotation for every key holder"
    );

    let mut custody = SealedKeyCustody::new(&fx.key, &sealer).unwrap();
    let report = rekey_template_store_with(&fx.bio, &mut custody).unwrap();
    drop(custody);
    assert!(report.resumed);
    assert!(!rotation_pending(&fx.key));
    let committed = unseal_key_if_sealed(&fx.key, &sealer).unwrap().unwrap();
    assert_eq!(
        &*committed,
        staged_key.as_bytes(),
        "the resumed staged key is committed"
    );
}

/// Review finding 5 (PR #667): a staged credential that no longer decrypts blocks the resumed
/// rotation with an operator hint naming the file; nothing is removed automatically.
#[test]
fn test_ksl8_undecryptable_staged_credential_names_the_file_and_the_remedy() {
    let fx = fixture();
    let old_key = MasterKey::load_or_create(&fx.key).unwrap();
    BiometricStore::new(&fx.bio, old_key)
        .unwrap()
        .enroll(&template(1, 0.3))
        .unwrap();
    let sealer = FakeSealer::default();
    seal_key_file(&fx.key, &sealer).unwrap();
    let staged = staged_key_path(&sealed_key_path(&fx.key));
    write_private(&staged, b"torn write");

    let mut custody = SealedKeyCustody::new(&fx.key, &sealer).unwrap();
    let err = rekey_template_store_with(&fx.bio, &mut custody).unwrap_err();
    drop(custody);
    let text = err.to_string();
    assert!(
        text.contains(&staged.display().to_string()),
        "the hint names the staged credential: {text}"
    );
    assert!(
        text.contains("soos-enroll rekey"),
        "the hint names the command to re-run: {text}"
    );
    assert!(
        staged.exists(),
        "the staged credential is never removed automatically"
    );
    assert!(rotation_pending(&fx.key));
}

/// KSL27 (GitHub #933): the two errors of a store with both forms name both files, say which form
/// a sealed store uses, and tell to keep both: a wrong removal loses the only copy of the key.
#[test]
fn test_ksl27_two_key_errors_name_both_files_and_the_form_of_a_sealed_store() {
    let key_path = PathBuf::from("/state/master.key");
    for err in [
        BiometricStoreError::KeySealIncomplete {
            key_path: key_path.clone(),
        },
        BiometricStoreError::SealedKeyMismatch { key_path },
    ] {
        let text = err.to_string();
        for needle in [
            "'/state/master.key'",
            "'/state/master.key.cred'",
            "a sealed store uses",
            "Delete neither",
        ] {
            assert!(text.contains(needle), "{needle}: {text}");
        }
    }
}
