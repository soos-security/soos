//! The credential store file: one root-owned `0600` file in a `0700` directory under
//! `/var/lib/soos/hwkey/` (ADR 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on
//! Removal").
//!
//! - Every path is checked with `symlink_metadata` and opened with `O_NOFOLLOW`: a symlinked
//!   directory, store or lock file is refused, never followed.
//! - The directory and the files must belong to the effective user (root in production) and
//!   grant nothing to group or others; anything else is refused (fail closed, never read as
//!   "no key enrolled").
//! - [`CredentialStoreFile::update`] holds an exclusive `flock` on the lock file (bounded by a
//!   deadline, never an unbounded wait), loads, applies the change, writes a temporary file
//!   (`create_new`, `0600`, `sync_all`), renames it over the store and syncs the directory: a
//!   crash leaves the old store or the new one, never a mix, and nothing behind on failure.
//! - Nothing is logged here; errors carry no path, credential id or key.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use nix::fcntl::{Flock, FlockArg};
use soos_hwkey::{CredentialStore, StoreError, MAX_STORE_BYTES};

/// Production directory.
pub const HWKEY_DIR: &str = "/var/lib/soos/hwkey";
/// Store file name.
pub const STORE_FILE: &str = "credentials";
/// Lock file name.
const LOCK_FILE: &str = ".lock";
/// Lock file of a plain-stick rotation (held across its three phases).
const STICK_LOCK_FILE: &str = ".stick-lock";
/// Temporary file of an in-flight write.
const TEMP_FILE: &str = ".credentials.tmp";
/// Mode of the files.
pub const FILE_MODE: u32 = 0o600;
/// Mode of the directory.
pub const DIR_MODE: u32 = 0o700;
/// Longest wait for the lock.
pub const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
/// Pause between two lock attempts.
const LOCK_RETRY: Duration = Duration::from_millis(20);

/// A refused store file operation. Carries no path or credential material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StoreFileError {
    /// An entry is a symbolic link.
    #[error("key store entry is a symbolic link")]
    Symlink,
    /// An entry has the wrong file type.
    #[error("key store entry has the wrong type")]
    WrongType,
    /// An entry grants access to group or others.
    #[error("key store permissions are too open")]
    Permissions,
    /// An entry belongs to another user.
    #[error("key store has the wrong owner")]
    Owner,
    /// The lock was not obtained in time.
    #[error("key store is busy")]
    Busy,
    /// The content was refused by the store rules.
    #[error("key store refused: {0}")]
    Store(StoreError),
    /// Another I/O failure.
    #[error("key store I/O failed: {0:?}")]
    Io(ErrorKind),
}

impl From<std::io::Error> for StoreFileError {
    fn from(error: std::io::Error) -> Self {
        if error.raw_os_error() == Some(libc::ELOOP) {
            Self::Symlink
        } else {
            Self::Io(error.kind())
        }
    }
}

impl From<StoreError> for StoreFileError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

/// A held plain-stick rotation lock ([`CredentialStoreFile::stick_lock`]); released on drop.
#[derive(Debug)]
pub struct StickLock {
    _lock: Flock<File>,
}

/// The store file of one directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialStoreFile {
    dir: PathBuf,
}

impl CredentialStoreFile {
    /// A store in `dir` (a temporary directory in tests). Performs no I/O.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The production store under [`HWKEY_DIR`].
    #[must_use]
    pub fn system() -> Self {
        Self::new(HWKEY_DIR)
    }

    /// Path of the store file.
    #[must_use]
    pub fn store_path(&self) -> PathBuf {
        self.dir.join(STORE_FILE)
    }

    /// The store; empty when the directory or the file does not exist.
    ///
    /// # Errors
    /// Every [`StoreFileError`] but [`StoreFileError::Busy`].
    pub fn load(&self) -> Result<CredentialStore, StoreFileError> {
        if !self.check_dir()? {
            return Ok(CredentialStore::new());
        }
        self.read_store()
    }

    /// Applies `change` under the lock and writes the result atomically; creates the
    /// directory `0700` when missing. Nothing is written when `change` fails.
    ///
    /// # Errors
    /// Every [`StoreFileError`], or the error of `change` as [`StoreFileError::Store`].
    pub fn update<T>(
        &self,
        change: impl FnOnce(&mut CredentialStore) -> Result<T, StoreError>,
    ) -> Result<T, StoreFileError> {
        self.ensure_dir()?;
        let _lock = self.lock()?;
        let mut store = self.read_store()?;
        let value = change(&mut store)?;
        self.write_store(&store)?;
        Ok(value)
    }

    fn ensure_dir(&self) -> Result<(), StoreFileError> {
        if self.check_dir()? {
            return Ok(());
        }
        DirBuilder::new().mode(DIR_MODE).create(&self.dir)?;
        fs::set_permissions(&self.dir, fs::Permissions::from_mode(DIR_MODE))?;
        if self.check_dir()? {
            Ok(())
        } else {
            Err(StoreFileError::Io(ErrorKind::NotFound))
        }
    }

    /// The exclusive plain-stick rotation lock (review MAJOR-1 of #817 PR 4), waited for at
    /// most [`LOCK_TIMEOUT`]: whoever rotates a stick's pad (an unlock, an enrolment) holds it
    /// across the verification, the write to the stick and the commit, so two rotations never
    /// interleave, even when a timed-out attempt's thread is still writing. It is released when
    /// the returned guard is dropped (or the holding process ends). Creates the directory
    /// `0700` when missing.
    ///
    /// # Errors
    /// [`StoreFileError::Busy`] when another rotation holds it, or a file check error.
    pub fn stick_lock(&self) -> Result<StickLock, StoreFileError> {
        self.ensure_dir()?;
        Ok(StickLock {
            _lock: self.lock_named(STICK_LOCK_FILE)?,
        })
    }

    fn lock(&self) -> Result<Flock<File>, StoreFileError> {
        self.lock_named(LOCK_FILE)
    }

    fn lock_named(&self, name: &str) -> Result<Flock<File>, StoreFileError> {
        let path = self.dir.join(name);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(FILE_MODE)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&path)?;
        let metadata = file.metadata()?;
        if !metadata.file_type().is_file() {
            return Err(StoreFileError::WrongType);
        }
        check_owner_and_mode(&metadata, FILE_MODE)?;
        let deadline = Instant::now()
            .checked_add(LOCK_TIMEOUT)
            .unwrap_or_else(Instant::now);
        let mut file = file;
        loop {
            match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
                Ok(lock) => return Ok(lock),
                Err((back, _)) => {
                    if Instant::now() >= deadline {
                        return Err(StoreFileError::Busy);
                    }
                    file = back;
                    thread::sleep(LOCK_RETRY);
                }
            }
        }
    }

    fn read_store(&self) -> Result<CredentialStore, StoreFileError> {
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(self.store_path())
        {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(CredentialStore::new()),
            Err(error) => return Err(error.into()),
        };
        let metadata = file.metadata()?;
        if !metadata.file_type().is_file() {
            return Err(StoreFileError::WrongType);
        }
        check_owner_and_mode(&metadata, FILE_MODE)?;
        let limit = u64::try_from(MAX_STORE_BYTES).unwrap_or(u64::MAX);
        if metadata.len() > limit {
            return Err(StoreError::TooLarge.into());
        }
        let mut bytes = Vec::new();
        file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
        Ok(CredentialStore::decode(&bytes)?)
    }

    fn write_store(&self, store: &CredentialStore) -> Result<(), StoreFileError> {
        let temp = self.dir.join(TEMP_FILE);
        // A stale temporary file (or anything planted there) is unlinked, never opened.
        match fs::remove_file(&temp) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let result = write_synced(&temp, store.encode().as_bytes())
            .and_then(|()| fs::rename(&temp, self.store_path()).map_err(StoreFileError::from))
            .and_then(|()| {
                File::open(&self.dir)?
                    .sync_all()
                    .map_err(StoreFileError::from)
            });
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    /// `Ok(false)` when the directory does not exist; `Ok(true)` when it is trusted.
    fn check_dir(&self) -> Result<bool, StoreFileError> {
        let metadata = match fs::symlink_metadata(&self.dir) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        if metadata.file_type().is_symlink() {
            return Err(StoreFileError::Symlink);
        }
        if !metadata.file_type().is_dir() {
            return Err(StoreFileError::WrongType);
        }
        check_owner_and_mode(&metadata, DIR_MODE)?;
        Ok(true)
    }
}

/// The entry belongs to the effective user and has exactly the `expected` mode.
fn check_owner_and_mode(metadata: &fs::Metadata, expected: u32) -> Result<(), StoreFileError> {
    if metadata.uid() != nix::unistd::geteuid().as_raw() {
        return Err(StoreFileError::Owner);
    }
    if metadata.permissions().mode() & 0o7777 != expected {
        return Err(StoreFileError::Permissions);
    }
    Ok(())
}

/// Creates `path` (`create_new`, `O_NOFOLLOW`, mode `0600`), writes `bytes` and syncs.
fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), StoreFileError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_MODE)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(FILE_MODE))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}
