//! Key lock and staged-key paths shared by every holder of a store key (GitHub #494, finding
//! #635 XCRY-01; ADR 2026-12-02 "Key Rotation, No Silent Key Minting and Root CLI Page
//! Locking").
//!
//! Every process that holds a store key and may write with it (`soos-daemon`, `soos-enroll`,
//! `soos-gui` on the system store) takes a **shared** `flock` on `<key dir>/.keys.lock` for as
//! long as it keeps the key; `soos-enroll rekey` takes it **exclusively** and fails at once
//! when a holder is alive. A rotation therefore never retires a key that a running process
//! could still write with. The lock file never holds data.

use crate::crypto::create_missing_key_parents;
use crate::error::BiometricStoreError;
use nix::errno::Errno;
use nix::fcntl::{Flock, FlockArg};
use std::fmt;
use std::fs::{File, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// File name of the key lock, created next to the master key (`/var/lib/soos/.keys.lock`).
pub const KEY_LOCK_FILE_NAME: &str = ".keys.lock";

/// Suffix of the staged key written by a rotation (`master.key.next`, `evidence.key.next`).
pub const STAGED_KEY_SUFFIX: &str = ".next";

/// Poll interval of a contended shared key lock.
const KEY_LOCK_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Path of the key lock for a master key path: `<parent>/.keys.lock`.
pub fn key_lock_path(master_key_path: &Path) -> PathBuf {
    master_key_path.with_file_name(KEY_LOCK_FILE_NAME)
}

/// Path of the staged key of a rotation: `<key_path>.next`.
pub fn staged_key_path(key_path: &Path) -> PathBuf {
    let mut name = key_path.as_os_str().to_os_string();
    name.push(STAGED_KEY_SUFFIX);
    PathBuf::from(name)
}

/// Whether a staged key (an unfinished rotation) exists for `key_path`: the plain
/// `<key>.next` or, for a sealed store, the staged credential `<key>.cred.next` (GitHub #501).
/// A symlink counts.
pub fn rotation_pending(key_path: &Path) -> bool {
    std::fs::symlink_metadata(staged_key_path(key_path)).is_ok()
        || std::fs::symlink_metadata(staged_key_path(&crate::sealing::sealed_key_path(key_path)))
            .is_ok()
}

/// Held `flock` on the key lock file; released on drop.
pub struct KeyLock {
    _flock: Flock<File>,
}

impl fmt::Debug for KeyLock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeyLock")
    }
}

impl KeyLock {
    /// Takes the shared key lock, polling for at most `wait` (`Duration::ZERO`: one attempt).
    ///
    /// # Errors
    ///
    /// [`BiometricStoreError::KeyRotationInProgress`] while a rotation holds the lock past
    /// `wait`; [`BiometricStoreError::KeyError`] for an unsafe lock file; `Io` otherwise.
    pub fn acquire_shared(lock_path: &Path, wait: Duration) -> Result<Self, BiometricStoreError> {
        let mut file = open_lock_file(lock_path)?;
        let started = Instant::now();
        loop {
            match Flock::lock(file, FlockArg::LockSharedNonblock) {
                Ok(flock) => return Ok(Self { _flock: flock }),
                Err((returned, Errno::EAGAIN | Errno::EINTR)) => {
                    let waited = started.elapsed();
                    if waited >= wait {
                        return Err(BiometricStoreError::KeyRotationInProgress);
                    }
                    std::thread::sleep(KEY_LOCK_POLL_INTERVAL.min(wait.saturating_sub(waited)));
                    file = returned;
                }
                Err((_, errno)) => {
                    return Err(BiometricStoreError::Io(std::io::Error::from(errno)))
                }
            }
        }
    }

    /// Takes the exclusive key lock in one attempt (rotation).
    ///
    /// # Errors
    ///
    /// [`BiometricStoreError::KeyInUse`] when any holder is alive;
    /// [`BiometricStoreError::KeyError`] for an unsafe lock file; `Io` otherwise.
    pub fn try_acquire_exclusive(lock_path: &Path) -> Result<Self, BiometricStoreError> {
        let file = open_lock_file(lock_path)?;
        match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
            Ok(flock) => Ok(Self { _flock: flock }),
            Err((_, Errno::EAGAIN | Errno::EINTR)) => Err(BiometricStoreError::KeyInUse),
            Err((_, errno)) => Err(BiometricStoreError::Io(std::io::Error::from(errno))),
        }
    }
}

/// Opens (creating if needed, mode `0600`) the key lock file without following a symlink and
/// validates the open descriptor: regular file, owned by root or the effective UID, no group
/// or world permission bit. Missing parents are created like key parents.
fn open_lock_file(lock_path: &Path) -> Result<File, BiometricStoreError> {
    if let Some(parent) = lock_path.parent() {
        create_missing_key_parents(parent)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(lock_path)?;
    let meta = file.metadata()?;
    if !meta.file_type().is_file() {
        return Err(BiometricStoreError::KeyError(format!(
            "Key lock '{}' is not a regular file",
            lock_path.display()
        )));
    }
    let euid = nix::unistd::geteuid().as_raw();
    if meta.uid() != 0 && meta.uid() != euid {
        return Err(BiometricStoreError::KeyError(format!(
            "Key lock '{}' is owned by UID {}; only root or UID {euid} is trusted",
            lock_path.display(),
            meta.uid()
        )));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(BiometricStoreError::KeyError(format!(
            "Key lock '{}' has mode {:o}; group or world permission bits are forbidden",
            lock_path.display(),
            meta.mode() & 0o7777
        )));
    }
    Ok(file)
}
