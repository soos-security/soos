//! The pairing store: one root-owned `0600` record in a `0700` directory under
//! `/var/lib/soos/proximity/` (ADR 2026-12-12 "BLE Proximity Token Foundation" item (7)).
//!
//! - Every path is checked with `symlink_metadata` and the record is opened with `O_NOFOLLOW`:
//!   a symlinked directory or record is refused, never followed.
//! - The directory and the record must belong to the daemon's effective user (root in
//!   production) and grant nothing to group or others; anything else is refused (fail closed,
//!   never read as "not paired").
//! - A save writes a temporary file with `create_new` and mode `0600`, `sync_all`s it, renames it
//!   over the record and syncs the directory: a crash leaves the old record or the new one,
//!   never a mix, and a failed save leaves no temporary file behind.
//! - The record holds the device identity, its public key and, since v2, the thresholds
//!   calibrated by `soos-admin proximity pair` (GitHub #682); never a secret.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use soos_proximity::{
    decode_pairing_record, encode_pairing_record, PairedDevice, PairingRecord, RecordError,
    MAX_RECORD_LEN,
};

/// Production directory of the store.
pub const PROXIMITY_DIR: &str = "/var/lib/soos/proximity";
/// Record file name inside the directory.
pub const PAIRING_FILE: &str = "device";
/// Mode of the record.
pub const PAIRING_FILE_MODE: u32 = 0o600;
/// Mode of the directory.
pub const PROXIMITY_DIR_MODE: u32 = 0o700;
/// Temporary file of an in-flight save (same directory, so the rename is atomic).
const TEMP_FILE: &str = ".device.tmp";

/// A refused store operation. Carries no path, address or key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// The directory or the record is a symbolic link.
    #[error("proximity store entry is a symbolic link")]
    Symlink,
    /// The store path exists but is not a directory.
    #[error("proximity store is not a directory")]
    NotADirectory,
    /// The record exists but is not a regular file.
    #[error("proximity pairing record is not a regular file")]
    NotARegularFile,
    /// The directory or the record grants access to group or others.
    #[error("proximity store permissions are too open")]
    Permissions,
    /// The directory or the record belongs to another user.
    #[error("proximity store has the wrong owner")]
    Owner,
    /// The record is larger than the codec allows.
    #[error("proximity pairing record is too large")]
    TooLarge,
    /// The record content is invalid.
    #[error("proximity pairing record is invalid: {0}")]
    Record(RecordError),
    /// Another I/O failure.
    #[error("proximity store I/O failed: {0:?}")]
    Io(ErrorKind),
}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        if error.raw_os_error() == Some(libc::ELOOP) {
            Self::Symlink
        } else {
            Self::Io(error.kind())
        }
    }
}

/// The pairing store of one directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingStore {
    dir: PathBuf,
}

impl PairingStore {
    /// A store in `dir` (a temporary directory in tests). Performs no I/O.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The production store under [`PROXIMITY_DIR`].
    #[must_use]
    pub fn system() -> Self {
        Self::new(PROXIMITY_DIR)
    }

    /// Path of the record.
    #[must_use]
    pub fn record_path(&self) -> PathBuf {
        self.dir.join(PAIRING_FILE)
    }

    /// The paired device; `Ok(None)` when the directory or the record does not exist.
    ///
    /// # Errors
    /// Any entry that is a symlink, has another owner, a too open mode, the wrong type, an
    /// oversized or invalid content, or an I/O failure.
    pub fn load(&self) -> Result<Option<PairedDevice>, StoreError> {
        self.load_record()
            .map(|record| record.map(|record| *record.device()))
    }

    /// The pairing record (device and calibrated thresholds); `Ok(None)` when the directory or
    /// the record does not exist.
    ///
    /// # Errors
    /// The same refusals as [`Self::load`].
    pub fn load_record(&self) -> Result<Option<PairingRecord>, StoreError> {
        if !self.check_dir()? {
            return Ok(None);
        }
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(self.record_path())
        {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let metadata = file.metadata()?;
        if !metadata.file_type().is_file() {
            return Err(StoreError::NotARegularFile);
        }
        check_owner_and_mode(&metadata, PAIRING_FILE_MODE)?;
        let limit = u64::try_from(MAX_RECORD_LEN).unwrap_or(u64::MAX);
        if metadata.len() > limit {
            return Err(StoreError::TooLarge);
        }
        let mut bytes = Vec::with_capacity(MAX_RECORD_LEN);
        file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_RECORD_LEN {
            return Err(StoreError::TooLarge);
        }
        decode_pairing_record(&bytes)
            .map(Some)
            .map_err(StoreError::Record)
    }

    /// Writes the record atomically, creating the directory `0700` when it is missing.
    ///
    /// # Errors
    /// A symlinked, foreign or too open directory, or an I/O failure; nothing is left behind.
    pub fn save(&self, device: &PairedDevice) -> Result<(), StoreError> {
        self.save_record(&PairingRecord::new(*device, None))
    }

    /// Writes a pairing record (v2 with thresholds, v1 without) atomically, as [`Self::save`].
    ///
    /// # Errors
    /// The same refusals as [`Self::save`]; nothing is left behind.
    pub fn save_record(&self, record: &PairingRecord) -> Result<(), StoreError> {
        if !self.check_dir()? {
            DirBuilder::new()
                .mode(PROXIMITY_DIR_MODE)
                .create(&self.dir)?;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(PROXIMITY_DIR_MODE))?;
            if !self.check_dir()? {
                return Err(StoreError::Io(ErrorKind::NotFound));
            }
        }
        let temp = self.dir.join(TEMP_FILE);
        // A stale temporary file of an interrupted save (or anything planted there) is removed,
        // never opened: `remove_file` unlinks a symlink itself.
        match fs::remove_file(&temp) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let result = write_synced(&temp, encode_pairing_record(record).as_bytes())
            .and_then(|()| fs::rename(&temp, self.record_path()).map_err(StoreError::from))
            .and_then(|()| File::open(&self.dir)?.sync_all().map_err(StoreError::from));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    /// Removes the record; `Ok(false)` when there was none.
    ///
    /// # Errors
    /// A symlinked, foreign or too open directory, or an I/O failure.
    pub fn remove(&self) -> Result<bool, StoreError> {
        if !self.check_dir()? {
            return Ok(false);
        }
        match fs::remove_file(self.record_path()) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// `Ok(false)` when the directory does not exist; `Ok(true)` when it is a trusted
    /// directory; an error otherwise.
    fn check_dir(&self) -> Result<bool, StoreError> {
        let metadata = match fs::symlink_metadata(&self.dir) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            return Err(StoreError::Symlink);
        }
        if !file_type.is_dir() {
            return Err(StoreError::NotADirectory);
        }
        check_owner_and_mode(&metadata, PROXIMITY_DIR_MODE)?;
        Ok(true)
    }
}

/// The entry belongs to the effective user and grants nothing beyond `expected`.
fn check_owner_and_mode(metadata: &fs::Metadata, expected: u32) -> Result<(), StoreError> {
    if metadata.uid() != nix::unistd::geteuid().as_raw() {
        return Err(StoreError::Owner);
    }
    if metadata.permissions().mode() & 0o7777 != expected {
        return Err(StoreError::Permissions);
    }
    Ok(())
}

/// Creates `path` (`create_new`, `O_NOFOLLOW`, mode `0600`), writes `bytes` and syncs.
fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(PAIRING_FILE_MODE)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    // The umask can only remove bits; set the exact mode on the open descriptor.
    file.set_permissions(fs::Permissions::from_mode(PAIRING_FILE_MODE))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}
