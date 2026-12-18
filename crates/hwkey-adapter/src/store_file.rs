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
use sha2::{Digest, Sha256};
use soos_hwkey::{CredentialStore, StoreError, VolumeId, MAX_STORE_BYTES};

/// Production directory.
pub const HWKEY_DIR: &str = "/var/lib/soos/hwkey";
/// Store file name.
pub const STORE_FILE: &str = "credentials";
/// Lock file name.
const LOCK_FILE: &str = ".lock";
/// Prefix of the lock file of one plain stick's rotation (held across its three phases),
/// followed by [`stick_lock_tag`] of the stick's filesystem UUID (GitHub #817 PR 5: one lock
/// per stick volume, so an enrolment and an unlock of the same volume serialise even under two
/// key ids).
pub const STICK_LOCK_PREFIX: &str = ".stick-lock-";
/// Domain separation of [`stick_lock_tag`].
const STICK_LOCK_DOMAIN: &[u8] = b"soos-hwkey-stick-lock-v1\0";
/// The single rotation lock file of #817 PR 4, replaced by the per-stick ones; removed by
/// [`CredentialStoreFile::prune_stick_locks`].
const LEGACY_STICK_LOCK_FILE: &str = ".stick-lock";
/// Most directory entries [`CredentialStoreFile::prune_stick_locks`] looks at.
pub const MAX_PRUNE_ENTRIES: usize = 1024;
/// Temporary file of an in-flight write.
const TEMP_FILE: &str = ".credentials.tmp";
/// Mode of the files.
pub const FILE_MODE: u32 = 0o600;
/// Mode of the directory.
pub const DIR_MODE: u32 = 0o700;
/// Longest wait for the lock (the store lock, and by default a stick's rotation lock).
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

/// A held rotation lock of one plain stick ([`CredentialStoreFile::stick_lock`]); released on
/// drop.
#[derive(Debug)]
pub struct StickLock {
    _lock: Flock<File>,
}

/// The store file of one directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialStoreFile {
    dir: PathBuf,
    stick_lock_timeout: Duration,
}

impl CredentialStoreFile {
    /// A store in `dir` (a temporary directory in tests). Performs no I/O.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            stick_lock_timeout: LOCK_TIMEOUT,
        }
    }

    /// Overrides the longest wait for a stick's rotation lock ([`LOCK_TIMEOUT`] by default;
    /// tests use a long one to hold a rotation as if its stick hung).
    #[must_use]
    pub fn with_stick_lock_timeout(mut self, timeout: Duration) -> Self {
        self.stick_lock_timeout = timeout;
        self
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

    /// The exclusive rotation lock of the plain stick on `volume` (review MAJOR-1 of #817 PR 4;
    /// one lock per stick since PR 5, keyed on the volume since the second part of PR 5),
    /// waited for at most the stick lock timeout ([`LOCK_TIMEOUT`] by default): whoever
    /// rotates that stick's pad (an unlock, an enrolment) holds it across the verification, the
    /// write to the stick and the commit, so two rotations of one stick never interleave, even
    /// when a timed-out attempt's thread is still writing or the enrolment of a new key id
    /// targets the volume of an older record, while a hung stick never holds back another one.
    /// The file name carries a digest of the UUID ([`stick_lock_name`]), never the UUID. It is
    /// released when the returned guard is dropped (or the holding process ends). Creates the
    /// directory `0700` when missing.
    ///
    /// # Errors
    /// [`StoreFileError::Busy`] when another rotation of this stick holds it, or a file check
    /// error.
    pub fn stick_lock(&self, volume: &VolumeId) -> Result<StickLock, StoreFileError> {
        self.ensure_dir()?;
        let name = stick_lock_name(volume);
        Ok(StickLock {
            _lock: self.lock_named(&name, self.stick_lock_timeout)?,
        })
    }

    /// Removes the rotation lock files of stick volumes that are no longer in the store (after
    /// `soos-admin key purge`), the single lock file of #817 PR 4 and the per-key-id lock files
    /// of the first part of PR 5 (their suffix is no volume tag). A lock file somebody holds is
    /// kept. At most [`MAX_PRUNE_ENTRIES`] directory entries are looked at. Returns
    /// how many files were removed.
    ///
    /// # Errors
    /// A file check error of the directory or the store.
    pub fn prune_stick_locks(&self) -> Result<usize, StoreFileError> {
        if !self.check_dir()? {
            return Ok(0);
        }
        let _store_lock = self.lock()?;
        let store = self.read_store()?;
        let live: Vec<String> = store
            .stick_volumes()
            .into_iter()
            .map(stick_lock_tag)
            .collect();
        let mut removed = 0usize;
        for entry in fs::read_dir(&self.dir)?.take(MAX_PRUNE_ENTRIES) {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let stale = if name == LEGACY_STICK_LOCK_FILE {
                true
            } else if let Some(tag) = name.strip_prefix(STICK_LOCK_PREFIX) {
                !live.iter().any(|t| t == tag)
            } else {
                false
            };
            if !stale || !entry.file_type()?.is_file() {
                continue;
            }
            // Removed only while held: a rotation that holds it keeps it.
            if let Ok(held) = self.lock_named(&name, Duration::ZERO) {
                fs::remove_file(self.dir.join(&name))?;
                drop(held);
                removed = removed.saturating_add(1);
            }
        }
        Ok(removed)
    }

    fn lock(&self) -> Result<Flock<File>, StoreFileError> {
        self.lock_named(LOCK_FILE, LOCK_TIMEOUT)
    }

    /// Opens (creating it `0600` when missing) and locks `name`, waiting at most `timeout`.
    /// After the `flock` succeeds the path must still name the locked inode: a file unlinked
    /// meanwhile by [`Self::prune_stick_locks`] (which removes a lock file only while it holds
    /// it) is let go and the path opened again, so two holders never lock two different inodes
    /// under one name.
    fn lock_named(&self, name: &str, timeout: Duration) -> Result<Flock<File>, StoreFileError> {
        let path = self.dir.join(name);
        let deadline = Instant::now()
            .checked_add(timeout)
            .unwrap_or_else(Instant::now);
        loop {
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
            let mut file = file;
            let lock = loop {
                match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
                    Ok(lock) => break lock,
                    Err((back, _)) => {
                        if Instant::now() >= deadline {
                            return Err(StoreFileError::Busy);
                        }
                        file = back;
                        thread::sleep(LOCK_RETRY);
                    }
                }
            };
            if same_inode(&path, &metadata) {
                return Ok(lock);
            }
            drop(lock);
            if Instant::now() >= deadline {
                return Err(StoreFileError::Busy);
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

/// `true` when `path` (not followed) is still the inode described by `locked`.
fn same_inode(path: &Path, locked: &fs::Metadata) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|now| now.dev() == locked.dev() && now.ino() == locked.ino())
}

/// The lock tag of a stick volume: the lowercase hex SHA-256 of a domain-separated UUID, so the
/// lock file names have one fixed form and never carry the UUID itself.
#[must_use]
pub fn stick_lock_tag(volume: &VolumeId) -> String {
    let digest = Sha256::new()
        .chain_update(STICK_LOCK_DOMAIN)
        .chain_update(volume.as_str().as_bytes())
        .finalize();
    digest.iter().fold(String::with_capacity(64), |mut out, b| {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// The rotation lock file name of the stick on `volume` ([`STICK_LOCK_PREFIX`] and
/// [`stick_lock_tag`]).
#[must_use]
pub fn stick_lock_name(volume: &VolumeId) -> String {
    format!("{STICK_LOCK_PREFIX}{}", stick_lock_tag(volume))
}
