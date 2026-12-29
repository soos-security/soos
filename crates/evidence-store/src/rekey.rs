//! Crash-safe rotation of the evidence key (GitHub #494, finding #635 XCRY-01; spec
//! AI/architect_spec_key_protection.md §3.6).
//!
//! Same protocol as `soos_biometric_store::rekey_template_store`: the new key is staged as
//! `<key>.next`, every snapshot is classified before any write, rewritten one by one (each
//! atomic, read back under the new key before its rename), all are verified, and only then is
//! the staged key renamed over the key file. A crash leaves every snapshot readable with one
//! of the two keys on disk; the next run resumes. The caller holds the exclusive key lock
//! (`soos_biometric_store::KeyLock`), so no daemon writes snapshots meanwhile; this function
//! takes the base-directory lock for the whole pass. No key byte is ever logged or returned.

use crate::config::EvidenceConfig;
use crate::crypto::{
    create_staged_key, decrypt_snapshot_payload, encrypt_snapshot_payload, open_key_for_rotation,
    read_staged_key, sync_parent_dir, MasterKey, PayloadFormat,
};
use crate::error::EvidenceStoreError;
use crate::frame::MAX_EVIDENCE_FILE_BYTES;
use crate::snapshot::{parse_date, EvidenceRecord};
use crate::store::{
    overwrite_file_contents, read_bounded_evidence, snapshot_binding, store_may_hold_snapshots,
    write_new_file, EvidenceStore, MAX_KEY_PROBE_ENTRIES,
};
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// Suffix of the staged evidence key (`evidence.key.next`); same value as
/// `soos_biometric_store::STAGED_KEY_SUFFIX`.
pub const STAGED_KEY_SUFFIX: &str = ".next";

/// Outcome of an evidence key rotation; counts only, never key material.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyRotationReport {
    /// Snapshots rewritten under the new key by this run.
    pub rewritten: usize,
    /// Snapshots already under the new key (resumed run).
    pub already_current: usize,
    /// `true` when an existing staged key from an interrupted run was resumed.
    pub resumed: bool,
    /// `true` when the old key inode was overwritten after the commit (best effort).
    pub old_key_overwritten: bool,
}

/// Path of the staged evidence key: `<key_path>.next`.
pub fn staged_key_path(key_path: &Path) -> PathBuf {
    let mut name = key_path.as_os_str().to_os_string();
    name.push(STAGED_KEY_SUFFIX);
    PathBuf::from(name)
}

/// Who keeps the evidence key during a rotation (GitHub #501, batch 17 part B): the plain key
/// file ([`PlainKeyCustody`], part A) or a sealed credential (adapter in `soos-enroll` over
/// `soos_biometric_store::SealedKeyCustody`). The protocol of [`rekey_snapshot_store_with`] is
/// the same for both.
pub trait RotationKeyCustody {
    /// Reads and validates the current key, keeping what the post-commit overwrite needs.
    ///
    /// # Errors
    ///
    /// `Io(NotFound)` without a key; validation and I/O errors.
    fn open_current(&mut self) -> Result<MasterKey, EvidenceStoreError>;
    /// Whether a staged key of an interrupted rotation exists.
    ///
    /// # Errors
    ///
    /// `Io` when the entry cannot be examined.
    fn staged_exists(&self) -> Result<bool, EvidenceStoreError>;
    /// Reads and validates the staged key (resume).
    ///
    /// # Errors
    ///
    /// Validation and I/O errors.
    fn read_staged(&mut self) -> Result<MasterKey, EvidenceStoreError>;
    /// Creates, persists and syncs a new staged key.
    ///
    /// # Errors
    ///
    /// CSPRNG and I/O errors; nothing is left behind.
    fn create_staged(&mut self) -> Result<MasterKey, EvidenceStoreError>;
    /// Destroys a staged key that no file uses (refused pre-flight); best effort.
    fn discard_staged(&mut self);
    /// Atomically replaces the current key by the staged key and syncs the directory.
    ///
    /// # Errors
    ///
    /// I/O errors (both keys stay on disk; the next run resumes).
    fn commit_staged(&mut self) -> Result<(), EvidenceStoreError>;
    /// Overwrites the retired key inode after the commit (best effort); `true` on success.
    fn overwrite_retired(&mut self) -> bool;
}

/// Custody of a plain evidence key file `K` with the staged key `K.next` (part A behaviour).
#[derive(Debug)]
pub struct PlainKeyCustody {
    key_path: PathBuf,
    staged: PathBuf,
    old_handle: Option<File>,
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
    fn open_current(&mut self) -> Result<MasterKey, EvidenceStoreError> {
        let (key, handle) = open_key_for_rotation(&self.key_path)?;
        self.old_handle = Some(handle);
        Ok(key)
    }

    fn staged_exists(&self) -> Result<bool, EvidenceStoreError> {
        match fs::symlink_metadata(&self.staged) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(EvidenceStoreError::Io(e)),
        }
    }

    fn read_staged(&mut self) -> Result<MasterKey, EvidenceStoreError> {
        read_staged_key(&self.staged)
    }

    fn create_staged(&mut self) -> Result<MasterKey, EvidenceStoreError> {
        create_staged_key(&self.staged)
    }

    fn discard_staged(&mut self) {
        discard_staged_key(&self.staged);
    }

    fn commit_staged(&mut self) -> Result<(), EvidenceStoreError> {
        fs::rename(&self.staged, &self.key_path)?;
        sync_parent_dir(&self.key_path)?;
        Ok(())
    }

    fn overwrite_retired(&mut self) -> bool {
        self.old_handle
            .as_ref()
            .is_some_and(|handle| overwrite_file_contents(handle).is_ok())
    }
}

/// Rotates the evidence key of the snapshot store in `base_dir` (see the module docs).
///
/// # Errors
///
/// - `Io(NotFound)` when `key_path` does not exist (nothing to rotate, nothing created);
/// - [`EvidenceStoreError::EmptyStore`] when `base_dir` is missing or holds no snapshot
///   ([`refuse_empty_snapshot_store`]): nothing is changed, a staged key included;
/// - `InvalidPath` when a partition or a snapshot is a symbolic link
///   ([`refuse_linked_snapshots`]), with nothing changed either;
/// - [`EvidenceStoreError::RekeyUndecryptable`] when a snapshot decrypts with neither key:
///   nothing is rewritten and a staged key created by this run is destroyed;
/// - [`EvidenceStoreError::RekeyIncomplete`] when a rewrite or the final verification fails:
///   both keys are kept and a new run resumes;
/// - key validation, lock and I/O errors, with nothing committed.
pub fn rekey_snapshot_store(
    base_dir: &Path,
    key_path: &Path,
) -> Result<KeyRotationReport, EvidenceStoreError> {
    rekey_snapshot_store_with(base_dir, key_path, &mut PlainKeyCustody::new(key_path))
}

/// [`rekey_snapshot_store`] with the keys kept by `custody` (plain file or sealed credential).
/// `key_path` names the evidence key in the store configuration only; it is not read here.
///
/// # Errors
///
/// As [`rekey_snapshot_store`], plus the custody's own errors.
pub fn rekey_snapshot_store_with(
    base_dir: &Path,
    key_path: &Path,
    custody: &mut dyn RotationKeyCustody,
) -> Result<KeyRotationReport, EvidenceStoreError> {
    rotate(base_dir, key_path, custody, false)
}

/// [`rekey_snapshot_store_with`] for a caller that confirmed that `base_dir` may be missing or
/// hold no snapshot: the key is then replaced without any file to rewrite.
///
/// # Errors
///
/// As [`rekey_snapshot_store_with`], without [`EvidenceStoreError::EmptyStore`].
pub fn rekey_snapshot_store_allow_empty(
    base_dir: &Path,
    key_path: &Path,
    custody: &mut dyn RotationKeyCustody,
) -> Result<KeyRotationReport, EvidenceStoreError> {
    rotate(base_dir, key_path, custody, true)
}

/// Refuses an evidence base directory that is missing or holds no snapshot (GitHub #949):
/// rotating its key would destroy the only key of a store that lives in another directory. A
/// directory that cannot be read passes here and stops the rotation itself.
///
/// # Errors
///
/// [`EvidenceStoreError::EmptyStore`].
pub fn refuse_empty_snapshot_store(base_dir: &Path) -> Result<(), EvidenceStoreError> {
    if store_may_hold_snapshots(base_dir) {
        return Ok(());
    }
    Err(EvidenceStoreError::EmptyStore {
        dir: base_dir.to_path_buf(),
    })
}

/// Refuses a partition or a snapshot that is a symbolic link (GitHub #949): the store does not
/// follow it, so what it leads to would stay under the replaced key. A missing base directory
/// passes, and so does one that is not a real directory: the rotation refuses that itself.
///
/// # Errors
///
/// `InvalidPath` naming the link, or when the store holds more than [`MAX_KEY_PROBE_ENTRIES`]
/// entries; `Io` when a directory cannot be read.
pub fn refuse_linked_snapshots(base_dir: &Path) -> Result<(), EvidenceStoreError> {
    match fs::symlink_metadata(base_dir) {
        Ok(meta) if meta.file_type().is_dir() => {}
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => return Ok(()),
    }
    let mut examined: usize = 0;
    for partition in fs::read_dir(base_dir)? {
        let partition = partition?;
        let name = partition.file_name();
        if !name.to_str().is_some_and(|name| parse_date(name).is_ok()) {
            continue;
        }
        let file_type = partition.file_type()?;
        if file_type.is_symlink() {
            return Err(linked(&partition.path()));
        }
        if !file_type.is_dir() {
            continue;
        }
        for file in fs::read_dir(partition.path())? {
            let file = file?;
            examined = examined.saturating_add(1);
            if examined > MAX_KEY_PROBE_ENTRIES {
                return Err(too_many(base_dir));
            }
            let path = file.path();
            if path.extension().is_some_and(|ext| ext == "enc") && file.file_type()?.is_symlink() {
                return Err(linked(&path));
            }
        }
    }
    Ok(())
}

fn linked(path: &Path) -> EvidenceStoreError {
    EvidenceStoreError::InvalidPath(format!(
        "'{}' is a symbolic link; the evidence store does not follow it, and the snapshots it \
         leads to would lose their key. Move them into the store or remove the link",
        path.display()
    ))
}

fn rotate(
    base_dir: &Path,
    key_path: &Path,
    custody: &mut dyn RotationKeyCustody,
    allow_empty: bool,
) -> Result<KeyRotationReport, EvidenceStoreError> {
    let old_key = custody.open_current()?;
    refuse_linked_snapshots(base_dir)?;
    if !allow_empty {
        refuse_empty_snapshot_store(base_dir)?;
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
    let rotated = rotate_snapshots(base_dir, key_path, &old_key, &new_key, &mut report);
    // The directory may have changed since the first check.
    let empty = report.rewritten == 0 && report.already_current == 0;
    match rotated {
        Ok(()) if empty && !allow_empty => {
            if !resumed {
                custody.discard_staged();
            }
            return Err(EvidenceStoreError::EmptyStore {
                dir: base_dir.to_path_buf(),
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
            return Err(EvidenceStoreError::RekeyIncomplete(e.to_string()));
        }
    }
    drop(old_key);
    drop(new_key);

    custody.commit_staged()?;
    report.old_key_overwritten = custody.overwrite_retired();
    Ok(report)
}

/// Failure phase of a rotation: before any write, or after files were rewritten.
enum Phase {
    Preflight(EvidenceStoreError),
    Rewrite(EvidenceStoreError),
}

fn rotate_snapshots(
    base: &Path,
    key_path: &Path,
    old_key: &MasterKey,
    new_key: &MasterKey,
    report: &mut KeyRotationReport,
) -> Result<(), Phase> {
    match fs::symlink_metadata(base) {
        Ok(meta) if meta.file_type().is_dir() => {}
        Ok(_) => {
            return Err(Phase::Preflight(EvidenceStoreError::InvalidPath(format!(
                "Evidence base directory '{}' is a symlink or not a directory",
                base.display()
            ))));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(Phase::Preflight(EvidenceStoreError::Io(e))),
    }
    let store = EvidenceStore::new(
        EvidenceConfig::enabled_with_dir(base.to_path_buf(), key_path.to_path_buf()),
        new_key.clone(),
    );
    let _lock = store.lock_base_dir().map_err(Phase::Preflight)?;

    let files = list_snapshot_files(&store, base).map_err(Phase::Preflight)?;
    let mut to_rewrite = Vec::new();
    for path in &files {
        if read_snapshot(new_key, path).is_ok() {
            report.already_current = report.already_current.saturating_add(1);
        } else if read_snapshot(old_key, path).is_ok() {
            to_rewrite.push(path);
        } else {
            return Err(Phase::Preflight(EvidenceStoreError::RekeyUndecryptable {
                path: path.clone(),
            }));
        }
    }

    for path in to_rewrite {
        reseal_snapshot(path, old_key, new_key).map_err(Phase::Rewrite)?;
        report.rewritten = report.rewritten.saturating_add(1);
    }

    for path in &files {
        if read_snapshot(new_key, path).is_err() {
            return Err(Phase::Rewrite(EvidenceStoreError::RekeyIncomplete(
                format!(
                    "snapshot '{}' is not readable with the new key",
                    path.display()
                ),
            )));
        }
    }
    Ok(())
}

/// Every snapshot file of the real `YYYY-MM-DD` partitions (symlinks skipped, as by the
/// store), in order; at most [`MAX_KEY_PROBE_ENTRIES`] files.
fn list_snapshot_files(
    store: &EvidenceStore,
    base: &Path,
) -> Result<Vec<PathBuf>, EvidenceStoreError> {
    let mut dates = Vec::new();
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        if let Some(name) = entry.file_name().to_str() {
            if parse_date(name).is_ok() {
                dates.push(name.to_string());
            }
        }
        if dates.len() > MAX_KEY_PROBE_ENTRIES {
            return Err(too_many(base));
        }
    }
    dates.sort();
    let mut files = Vec::new();
    for date in dates {
        files.extend(store.list_snapshots_for_date(&date)?);
        if files.len() > MAX_KEY_PROBE_ENTRIES {
            return Err(too_many(base));
        }
    }
    Ok(files)
}

fn too_many(base: &Path) -> EvidenceStoreError {
    EvidenceStoreError::InvalidPath(format!(
        "Evidence store '{}' holds more than {MAX_KEY_PROBE_ENTRIES} entries",
        base.display()
    ))
}

/// Opens a snapshot without following a symlink (regular file only).
fn open_snapshot(path: &Path) -> Result<File, EvidenceStoreError> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(EvidenceStoreError::InvalidPath(format!(
            "Snapshot path '{}' is not a regular file",
            path.display()
        )));
    }
    Ok(file)
}

/// Decrypts and decodes the snapshot at `path` under `key`; a legacy record must carry the
/// snapshot id of its file name (as the migration requires before binding it).
fn read_snapshot(
    key: &MasterKey,
    path: &Path,
) -> Result<(Zeroizing<Vec<u8>>, PayloadFormat), EvidenceStoreError> {
    let data = read_bounded_evidence(open_snapshot(path)?)?;
    decrypt_bound_checked(key, path, &data)
}

fn decrypt_bound_checked(
    key: &MasterKey,
    path: &Path,
    data: &[u8],
) -> Result<(Zeroizing<Vec<u8>>, PayloadFormat), EvidenceStoreError> {
    let (date, snapshot_id) = snapshot_binding(path);
    let (plaintext, format) = decrypt_snapshot_payload(key, date, snapshot_id, data)?;
    let record = EvidenceRecord::from_cbor(&plaintext)?;
    if format == PayloadFormat::LegacyV1 && record.snapshot_id != snapshot_id {
        return Err(EvidenceStoreError::CorruptPayload(format!(
            "legacy snapshot '{}' records another id; refusing to bind it",
            path.display()
        )));
    }
    Ok((plaintext, format))
}

/// Re-encrypts one snapshot under `new_key`: temporary file in the partition (`O_EXCL`,
/// `0600`, synced), read back and decrypted with `new_key`, renamed over the original only if
/// the path still holds the inode that was read, partition synced; the old inode is then
/// overwritten best effort.
fn reseal_snapshot(
    path: &Path,
    old_key: &MasterKey,
    new_key: &MasterKey,
) -> Result<(), EvidenceStoreError> {
    let file = open_snapshot(path)?;
    let opened = file.metadata()?;
    let data = read_bounded_evidence(file)?;
    let (plaintext, _format) = decrypt_bound_checked(old_key, path, &data)?;
    drop(data);

    let previous = OpenOptions::new()
        .write(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)?;
    let previous_meta = previous.metadata()?;
    if !previous_meta.is_file()
        || previous_meta.ino() != opened.ino()
        || previous_meta.dev() != opened.dev()
    {
        return Err(changed(path));
    }

    let (date, snapshot_id) = snapshot_binding(path);
    let sealed = encrypt_snapshot_payload(new_key, date, snapshot_id, &plaintext)?;
    if u64::try_from(sealed.len()).unwrap_or(u64::MAX) > MAX_EVIDENCE_FILE_BYTES {
        return Err(EvidenceStoreError::CorruptPayload(format!(
            "re-encrypted snapshot '{}' would exceed {MAX_EVIDENCE_FILE_BYTES} bytes",
            path.display()
        )));
    }
    let dir = path.parent().ok_or_else(|| {
        EvidenceStoreError::InvalidPath(format!(
            "Snapshot path '{}' has no parent directory",
            path.display()
        ))
    })?;
    let mut rand_bytes = [0u8; 8];
    getrandom::fill(&mut rand_bytes)
        .map_err(|e| EvidenceStoreError::Crypto(format!("CSPRNG error: {e}")))?;
    // Same name shape as the migration, so the startup sweep recognises an orphan.
    let tmp_path = dir.join(format!(
        ".tmp.migrate.{snapshot_id}.{}.{:016x}",
        std::process::id(),
        u64::from_ne_bytes(rand_bytes)
    ));
    let staged = write_new_file(&tmp_path, &sealed).and_then(|()| {
        let written = read_bounded_evidence(open_snapshot(&tmp_path)?)?;
        let (check, _) = decrypt_snapshot_payload(new_key, date, snapshot_id, &written)?;
        if check != plaintext {
            return Err(EvidenceStoreError::RekeyIncomplete(format!(
                "snapshot '{}' differs after its re-encryption",
                path.display()
            )));
        }
        let unchanged = fs::symlink_metadata(path).is_ok_and(|now| {
            now.file_type().is_file() && now.ino() == opened.ino() && now.dev() == opened.dev()
        });
        if !unchanged {
            return Err(changed(path));
        }
        fs::rename(&tmp_path, path).map_err(EvidenceStoreError::Io)
    });
    if let Err(e) = staged {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    File::open(dir)?.sync_all()?;
    // The resealed file is committed; the overwrite of the old ciphertext is best effort.
    let _ = overwrite_file_contents(&previous);
    Ok(())
}

fn changed(path: &Path) -> EvidenceStoreError {
    EvidenceStoreError::InvalidPath(format!(
        "Snapshot path '{}' changed during the key rotation",
        path.display()
    ))
}

/// Destroys a staged key no file uses yet (refused pre-flight): overwritten in place, then
/// unlinked; best effort, a symlink is never followed.
fn discard_staged_key(staged: &Path) {
    if let Ok(file) = OpenOptions::new()
        .write(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(staged)
    {
        let _ = overwrite_file_contents(&file);
    }
    let _ = fs::remove_file(staged);
    let _ = sync_parent_dir(staged);
}
