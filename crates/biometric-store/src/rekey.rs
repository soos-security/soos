//! Crash-safe rotation of the master key (GitHub #494, finding #635 XCRY-01; spec
//! AI/architect_spec_key_protection.md §3.6).
//!
//! The old key stays on disk until every template has been rewritten under the new key and
//! read back: the new key is staged as `<key>.next`, the templates are rewritten one by one
//! (each atomic), all of them are verified, and only then is the staged key renamed over the
//! key file. A crash at any point leaves every template readable with one of the two keys on
//! disk, and the next run resumes. The caller holds the exclusive key lock
//! ([`crate::KeyLock::try_acquire_exclusive`]); this function takes the store lock for the
//! whole pass. No key byte is ever logged or returned in an error.

use crate::crypto::{create_staged_key, open_key_for_rotation, read_staged_key, MasterKey};
use crate::error::BiometricStoreError;
use crate::keys::staged_key_path;
use crate::store::{
    check_uid, is_template_file_name, overwrite_file_contents, store_may_hold_templates,
    BiometricStore, MAX_ENROLLMENT_PROBE_ENTRIES, TEMPLATE_EXTENSION,
};
use crate::template::BiometricTemplate;
use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// Outcome of a key rotation; counts only, never key material.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyRotationReport {
    /// Files rewritten under the new key by this run.
    pub rewritten: usize,
    /// Files already under the new key (resumed run).
    pub already_current: usize,
    /// `true` when an existing staged key from an interrupted run was resumed.
    pub resumed: bool,
    /// `true` when the old key inode was overwritten after the commit (best effort).
    pub old_key_overwritten: bool,
}

/// Who keeps the key during a rotation (GitHub #501, batch 17 part B): the plain key file
/// ([`PlainKeyCustody`], part A) or a sealed credential
/// ([`crate::sealing::SealedKeyCustody`]). The rotation protocol of
/// [`rekey_template_store_with`] is the same for both; only where the keys live changes.
pub trait RotationKeyCustody {
    /// Step 1: reads and validates the current key, keeping what the post-commit overwrite
    /// needs.
    ///
    /// # Errors
    ///
    /// `Io(NotFound)` without a key; validation and I/O errors.
    fn open_current(&mut self) -> Result<MasterKey, BiometricStoreError>;
    /// Whether a staged key of an interrupted rotation exists.
    ///
    /// # Errors
    ///
    /// `Io` when the entry cannot be examined.
    fn staged_exists(&self) -> Result<bool, BiometricStoreError>;
    /// Step 2 (resume): reads and validates the staged key.
    ///
    /// # Errors
    ///
    /// Validation and I/O errors.
    fn read_staged(&mut self) -> Result<MasterKey, BiometricStoreError>;
    /// Step 2 (fresh): creates, persists and syncs a new staged key.
    ///
    /// # Errors
    ///
    /// CSPRNG and I/O errors; nothing is left behind.
    fn create_staged(&mut self) -> Result<MasterKey, BiometricStoreError>;
    /// Destroys a staged key that no file uses (refused pre-flight); best effort.
    fn discard_staged(&mut self);
    /// Step 6: atomically replaces the current key by the staged key and syncs the directory.
    ///
    /// # Errors
    ///
    /// I/O errors (both keys stay on disk; the next run resumes).
    fn commit_staged(&mut self) -> Result<(), BiometricStoreError>;
    /// Overwrites the retired key inode after the commit (best effort); `true` on success.
    fn overwrite_retired(&mut self) -> bool;
}

/// Custody of a plain key file `K` with the staged key `K.next` (part A behaviour).
#[derive(Debug)]
pub struct PlainKeyCustody {
    key_path: PathBuf,
    staged: PathBuf,
    old_handle: Option<std::fs::File>,
}

impl PlainKeyCustody {
    /// Custody of the plain key file `key_path`.
    #[must_use]
    pub fn new(key_path: &Path) -> Self {
        Self {
            key_path: key_path.to_path_buf(),
            staged: staged_key_path(key_path),
            old_handle: None,
        }
    }
}

impl RotationKeyCustody for PlainKeyCustody {
    fn open_current(&mut self) -> Result<MasterKey, BiometricStoreError> {
        let (key, handle) = open_key_for_rotation(&self.key_path)?;
        self.old_handle = Some(handle);
        Ok(key)
    }

    fn staged_exists(&self) -> Result<bool, BiometricStoreError> {
        match std::fs::symlink_metadata(&self.staged) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(BiometricStoreError::Io(e)),
        }
    }

    fn read_staged(&mut self) -> Result<MasterKey, BiometricStoreError> {
        read_staged_key(&self.staged)
    }

    fn create_staged(&mut self) -> Result<MasterKey, BiometricStoreError> {
        create_staged_key(&self.staged)
    }

    fn discard_staged(&mut self) {
        discard_staged_key(&self.staged);
    }

    fn commit_staged(&mut self) -> Result<(), BiometricStoreError> {
        std::fs::rename(&self.staged, &self.key_path)?;
        crate::crypto::sync_parent_dir(&self.key_path)?;
        Ok(())
    }

    fn overwrite_retired(&mut self) -> bool {
        self.old_handle
            .as_ref()
            .is_some_and(|handle| overwrite_file_contents(handle).is_ok())
    }
}

/// Rotates the master key of the template store in `biometrics_dir` (see the module docs).
///
/// # Errors
///
/// - `Io(NotFound)` when `key_path` does not exist (nothing to rotate, nothing created);
/// - [`BiometricStoreError::EmptyStore`] when `biometrics_dir` is missing or holds no template
///   ([`refuse_empty_template_store`]): nothing is changed, a staged key included;
/// - [`BiometricStoreError::RekeyUndecryptable`] when a template decrypts with neither key:
///   nothing is rewritten and a staged key created by this run is destroyed;
/// - [`BiometricStoreError::RekeyIncomplete`] when a rewrite or the final verification fails:
///   both keys are kept and a new run resumes;
/// - key validation, lock and I/O errors, with nothing committed.
pub fn rekey_template_store(
    biometrics_dir: &Path,
    key_path: &Path,
) -> Result<KeyRotationReport, BiometricStoreError> {
    rekey_template_store_with(biometrics_dir, &mut PlainKeyCustody::new(key_path))
}

/// [`rekey_template_store`] with the keys kept by `custody` (plain file or sealed credential).
///
/// # Errors
///
/// As [`rekey_template_store`], plus the custody's own errors.
pub fn rekey_template_store_with(
    biometrics_dir: &Path,
    custody: &mut dyn RotationKeyCustody,
) -> Result<KeyRotationReport, BiometricStoreError> {
    rotate(biometrics_dir, custody, false)
}

/// [`rekey_template_store_with`] for a caller that confirmed that `biometrics_dir` may be
/// missing or hold no template: the key is then replaced without any file to rewrite.
///
/// # Errors
///
/// As [`rekey_template_store_with`], without [`BiometricStoreError::EmptyStore`].
pub fn rekey_template_store_allow_empty(
    biometrics_dir: &Path,
    custody: &mut dyn RotationKeyCustody,
) -> Result<KeyRotationReport, BiometricStoreError> {
    rotate(biometrics_dir, custody, true)
}

/// Refuses a template directory that is missing or holds no template (GitHub #949): rotating
/// its key would destroy the only key of a store that lives in another directory. A directory
/// that cannot be read passes here and stops the rotation itself.
///
/// # Errors
///
/// [`BiometricStoreError::EmptyStore`].
pub fn refuse_empty_template_store(biometrics_dir: &Path) -> Result<(), BiometricStoreError> {
    if store_may_hold_templates(biometrics_dir) {
        return Ok(());
    }
    Err(BiometricStoreError::EmptyStore {
        dir: biometrics_dir.to_path_buf(),
    })
}

fn rotate(
    biometrics_dir: &Path,
    custody: &mut dyn RotationKeyCustody,
    allow_empty: bool,
) -> Result<KeyRotationReport, BiometricStoreError> {
    let old_key = custody.open_current()?;
    if !allow_empty {
        refuse_empty_template_store(biometrics_dir)?;
    }
    let (new_key, resumed) = if custody.staged_exists()? {
        (custody.read_staged()?, true)
    } else {
        (custody.create_staged()?, false)
    };

    let mut report = KeyRotationReport {
        resumed,
        ..KeyRotationReport::default()
    };
    let rotated = rotate_templates(biometrics_dir, &old_key, &new_key, &mut report);
    // The directory may have changed since the first check.
    let empty = report.rewritten == 0 && report.already_current == 0;
    match rotated {
        Ok(()) if empty && !allow_empty => {
            if !resumed {
                custody.discard_staged();
            }
            return Err(BiometricStoreError::EmptyStore {
                dir: biometrics_dir.to_path_buf(),
            });
        }
        Ok(()) => {}
        Err(Phase::Preflight(e)) => {
            if !resumed {
                custody.discard_staged();
            }
            return Err(e);
        }
        Err(Phase::Rewrite(e)) => {
            return Err(BiometricStoreError::RekeyIncomplete(e.to_string()));
        }
    }
    drop(old_key);
    drop(new_key);

    // Commit: the staged key replaces the current key atomically.
    custody.commit_staged()?;
    report.old_key_overwritten = custody.overwrite_retired();
    Ok(report)
}

/// Failure phase of a rotation: before any write, or after files were rewritten.
enum Phase {
    Preflight(BiometricStoreError),
    Rewrite(BiometricStoreError),
}

fn rotate_templates(
    dir: &Path,
    old_key: &MasterKey,
    new_key: &MasterKey,
    report: &mut KeyRotationReport,
) -> Result<(), Phase> {
    let old_store = match BiometricStore::open_existing(dir, old_key.clone()) {
        Ok(store) => store,
        Err(BiometricStoreError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(());
        }
        Err(e) => return Err(Phase::Preflight(e)),
    };
    let new_store =
        BiometricStore::open_existing(dir, new_key.clone()).map_err(Phase::Preflight)?;
    let _lock = new_store.lock_store().map_err(Phase::Preflight)?;

    // Pre-flight: classify every template, write nothing.
    let uids = list_template_uids(dir).map_err(Phase::Preflight)?;
    let mut to_rewrite = Vec::new();
    for &uid in &uids {
        if readable_template(&new_store, uid) {
            report.already_current = report.already_current.saturating_add(1);
        } else if readable_template(&old_store, uid) {
            to_rewrite.push(uid);
        } else {
            return Err(Phase::Preflight(BiometricStoreError::RekeyUndecryptable {
                path: template_path(dir, uid),
            }));
        }
    }

    // Rewrite each template under the new key and read it back.
    for uid in to_rewrite {
        rewrite_template(&old_store, &new_store, uid).map_err(Phase::Rewrite)?;
        report.rewritten = report.rewritten.saturating_add(1);
    }

    // Verify: every template decrypts with the new key before the commit.
    for &uid in &uids {
        if !readable_template(&new_store, uid) {
            return Err(Phase::Rewrite(BiometricStoreError::RekeyIncomplete(
                format!(
                    "template '{}' is not readable with the new key",
                    template_path(dir, uid).display()
                ),
            )));
        }
    }
    Ok(())
}

/// Whether the template of `uid` decrypts and decodes under the key of `store`.
fn readable_template(store: &BiometricStore, uid: u32) -> bool {
    matches!(store.get(uid), Ok(Some(_)))
}

/// Re-encrypts one template from `old_store` into `new_store` (atomic replace of the file
/// that was read) and checks that the new file decodes to the same template.
fn rewrite_template(
    old_store: &BiometricStore,
    new_store: &BiometricStore,
    uid: u32,
) -> Result<(), BiometricStoreError> {
    let Some((plaintext, _format, identity)) = old_store.read_decrypted_with_identity(uid)? else {
        return Err(BiometricStoreError::RekeyIncomplete(format!(
            "template of UID {uid} vanished during the rotation"
        )));
    };
    let template = BiometricTemplate::from_cbor(&plaintext)?;
    drop(plaintext);
    check_uid(uid, template.uid)?;
    new_store.write_template(&template, Some(&identity))?;
    let Some(written) = new_store.get(uid)? else {
        return Err(BiometricStoreError::RekeyIncomplete(format!(
            "template of UID {uid} is missing after its rewrite"
        )));
    };
    if written.to_cbor()? != template.to_cbor()? {
        return Err(BiometricStoreError::RekeyIncomplete(format!(
            "template of UID {uid} differs after its rewrite"
        )));
    }
    Ok(())
}

/// UIDs of the canonical template names of `dir` (any entry type: a symlink or directory
/// under a template name is read, refused and stops the rotation), ascending. At most
/// [`MAX_ENROLLMENT_PROBE_ENTRIES`] entries are examined; more is an error.
fn list_template_uids(dir: &Path) -> Result<Vec<u32>, BiometricStoreError> {
    let mut uids = Vec::new();
    for (examined, entry) in std::fs::read_dir(dir)?.enumerate() {
        if examined >= MAX_ENROLLMENT_PROBE_ENTRIES {
            return Err(BiometricStoreError::InvalidPath(format!(
                "Biometrics directory holds more than {MAX_ENROLLMENT_PROBE_ENTRIES} entries"
            )));
        }
        let name = entry?.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if is_template_file_name(name) {
            if let Some(uid) = name
                .strip_suffix(TEMPLATE_EXTENSION)
                .and_then(|stem| stem.parse::<u32>().ok())
            {
                uids.push(uid);
            }
        }
    }
    uids.sort_unstable();
    Ok(uids)
}

fn template_path(dir: &Path, uid: u32) -> PathBuf {
    dir.join(format!("{uid}{TEMPLATE_EXTENSION}"))
}

/// Destroys a staged key that no file uses yet (refused pre-flight): overwritten in place,
/// then unlinked; best effort, a symlink is never followed.
fn discard_staged_key(staged: &Path) {
    if let Ok(file) = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(staged)
    {
        let _ = overwrite_file_contents(&file);
    }
    let _ = std::fs::remove_file(staged);
    let _ = crate::crypto::sync_parent_dir(staged);
}
