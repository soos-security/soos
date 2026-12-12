//! Owner-checked state-file primitives, moved verbatim from `soos-remote`'s `credentials.rs`
//! (GitHub #671 PR 8): `pub(crate)` became `pub`, the I/O part of the credential store error
//! became [`StateFileError`], and [`write_atomic`] takes the companion's CSPRNG as a closure
//! so this crate needs no cryptography dependency.
//!
//! Reads open the file `O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC` and check type,
//! owner, mode and size on the same descriptor before a bounded read. Writes go through a
//! `0600` temp file created exclusively in the same directory, `fsync`, `rename` and a
//! directory `fsync`, under an exclusive `flock` on `<path>.lock` held by the caller; the
//! parent directory is never created. Nothing here logs.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::ops::Deref;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use nix::errno::Errno;
use nix::fcntl::{Flock, FlockArg, OFlag};

/// `(dev, ino, len, mtime_sec, mtime_nsec)` of the last read; a different stamp ⇒ reload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    dev: u64,
    ino: u64,
    len: u64,
    mtime: i64,
    mtime_nsec: i64,
}

impl FileStamp {
    fn of(metadata: &std::fs::Metadata) -> Self {
        Self {
            dev: metadata.dev(),
            ino: metadata.ino(),
            len: metadata.len(),
            mtime: metadata.mtime(),
            mtime_nsec: metadata.mtime_nsec(),
        }
    }
}

/// Opens `path` for a bounded read under the store's file rules and returns the bytes and
/// the stamp; `Ok(None)` when the file does not exist. Shared with the enrollment code file.
///
/// # Errors
///
/// [`StateFileError::Io`], [`StateFileError::Insecure`], [`StateFileError::TooLarge`].
pub fn read_owned_file(
    path: &Path,
    uid: u32,
    bound: usize,
) -> Result<Option<(Vec<u8>, FileStamp)>, StateFileError> {
    read_owned_file_with_capacity(path, uid, bound, bound.min(4096))
}

/// [`read_owned_file`] into a buffer of `capacity` bytes up front: a store holding a secret
/// passes `bound + 1`, so the bounded read never reallocates (no unwiped copy is left).
///
/// # Errors
///
/// [`StateFileError::Io`], [`StateFileError::Insecure`], [`StateFileError::TooLarge`].
pub fn read_owned_file_with_capacity(
    path: &Path,
    uid: u32,
    bound: usize,
    capacity: usize,
) -> Result<Option<(Vec<u8>, FileStamp)>, StateFileError> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags((OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC).bits())
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(match e.raw_os_error().map(Errno::from_raw) {
                Some(Errno::ELOOP) => StateFileError::Insecure,
                _ => StateFileError::Io,
            })
        }
    };
    let metadata = file.metadata().map_err(|_| StateFileError::Io)?;
    if !metadata.is_file() {
        return Err(StateFileError::Insecure);
    }
    if metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
        return Err(StateFileError::Insecure);
    }
    let limit = u64::try_from(bound).unwrap_or(u64::MAX);
    if metadata.len() > limit {
        return Err(StateFileError::TooLarge);
    }
    let mut bytes = Vec::with_capacity(capacity);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| StateFileError::Io)?;
    if bytes.len() > bound {
        return Err(StateFileError::TooLarge);
    }
    Ok(Some((bytes, FileStamp::of(&metadata))))
}

/// The parent directory must exist, be owned by `uid` and not be group- or world-writable.
///
/// # Errors
///
/// [`StateFileError::Io`], [`StateFileError::Insecure`].
pub fn check_parent_dir(path: &Path, uid: u32) -> Result<PathBuf, StateFileError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or(StateFileError::Io)?;
    let metadata = std::fs::metadata(parent).map_err(|_| StateFileError::Io)?;
    if !metadata.is_dir() {
        return Err(StateFileError::Io);
    }
    if metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
        return Err(StateFileError::Insecure);
    }
    Ok(parent.to_path_buf())
}

/// Writes `bytes` to `path` atomically: a temp file `<name>.tmp-<8 hex>` created exclusively
/// with mode `0600` (never `chmod` afterwards) and `O_NOFOLLOW` in the same directory,
/// `write_all`, `sync_all`, `rename` over `path`, then a best-effort directory `fsync`. On
/// any failure the temp file is removed and `path` is untouched. `random` is the companion's
/// CSPRNG seam, a shared pointer to a fill closure (`soos_web_crypto::RandomSource`); its
/// failure is [`StateFileError::Io`] and nothing is created.
///
/// # Errors
///
/// [`StateFileError::Io`].
pub fn write_atomic<R, E>(
    path: &Path,
    dir: &Path,
    bytes: &[u8],
    random: &R,
) -> Result<(), StateFileError>
where
    R: Deref,
    R::Target: Fn(&mut [u8]) -> Result<(), E>,
{
    let mut suffix = [0u8; 4];
    (**random)(&mut suffix).map_err(|_| StateFileError::Io)?;
    let hex: String = suffix.iter().map(|b| format!("{b:02x}")).collect();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(StateFileError::Io)?;
    let temp = dir.join(format!("{name}.tmp-{hex}"));
    let written = (|| -> Result<(), StateFileError> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags((OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC).bits())
            .open(&temp)
            .map_err(|_| StateFileError::Io)?;
        file.write_all(bytes).map_err(|_| StateFileError::Io)?;
        file.sync_all().map_err(|_| StateFileError::Io)?;
        std::fs::rename(&temp, path).map_err(|_| StateFileError::Io)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
        return written;
    }
    // The new bytes are in place; a failing directory fsync cannot undo the rename.
    if let Ok(directory) = OpenOptions::new()
        .read(true)
        .custom_flags((OFlag::O_DIRECTORY | OFlag::O_CLOEXEC).bits())
        .open(dir)
    {
        let _ = directory.sync_all();
    }
    Ok(())
}

/// Checks the parent directory of `path`, then one non-blocking attempt at the exclusive
/// lock on `<path>.lock`: `Ok(None)` when another holder has it. The lock file is opened
/// `O_CREAT | O_NOFOLLOW | O_CLOEXEC` with mode `0600`; a symlink is refused. Shared by the
/// passkey store and the Web Push store.
///
/// # Errors
///
/// [`StateFileError::Io`], [`StateFileError::Insecure`].
pub fn try_lock_file(path: &Path, uid: u32) -> Result<Option<StoreLock>, StateFileError> {
    check_parent_dir(path, uid)?;
    let mut name = path.as_os_str().to_os_string();
    name.push(".lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags((OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC | OFlag::O_NONBLOCK).bits())
        .open(PathBuf::from(name))
        .map_err(|e| match e.raw_os_error().map(Errno::from_raw) {
            Some(Errno::ELOOP) => StateFileError::Insecure,
            _ => StateFileError::Io,
        })?;
    let metadata = file.metadata().map_err(|_| StateFileError::Io)?;
    if !metadata.is_file() || metadata.uid() != uid {
        return Err(StateFileError::Insecure);
    }
    match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
        Ok(lock) => Ok(Some(StoreLock(lock))),
        Err((_, Errno::EWOULDBLOCK)) => Ok(None),
        Err(_) => Err(StateFileError::Io),
    }
}

/// An exclusive lock on `<path>.lock`, released on drop.
pub struct StoreLock(#[allow(dead_code, reason = "Held only for its Drop (unlock)")] Flock<File>);

impl fmt::Debug for StoreLock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StoreLock")
    }
}

/// State-file failure: the I/O part of the companion's store errors (each store maps it onto
/// its own error, `soos_remote::credentials::StoreError` variant for variant).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StateFileError {
    /// The file or its directory cannot be read or written.
    #[error("state file unreadable")]
    Io,
    /// Owner, mode, file type or a symlink.
    #[error("state file permissions are insecure")]
    Insecure,
    /// Larger than the caller's bound.
    #[error("state file too large")]
    TooLarge,
}
