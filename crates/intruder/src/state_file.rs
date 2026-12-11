//! The armed-state file `remote-intruder-alarm.json` next to `remote.toml` (spec §1b.4).
//!
//! - [`read_state`]: `O_NOFOLLOW | O_CLOEXEC`, then fstat checks (regular file, owned by
//!   `uid`, `mode & 0o077 == 0`, at most `MAX_STATE_FILE_BYTES`), a read through
//!   `take(MAX_STATE_FILE_BYTES + 1)`, `v == STATE_FILE_VERSION`, unknown fields refused.
//! - [`write_state`]: the parent directory owned by `uid` and not group- or other-writable;
//!   a temp file with `O_EXCL | O_NOFOLLOW` and mode 0600, write, fsync, rename, fsync the
//!   directory; the temp file is removed on error.
//!
//! Missing means disarmed. TDD red phase: every function is deliberately incomplete.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Who armed or disarmed last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArmSource {
    /// `soos-gui` on the PC.
    Pc,
    /// The phone card (Part 1c).
    Phone,
}

/// The file content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmedState {
    /// Always `STATE_FILE_VERSION`.
    pub v: u32,
    /// Armed or not.
    pub armed: bool,
    /// When it changed, unix ms.
    pub changed_unix_ms: u64,
    /// Who changed it.
    pub by: ArmSource,
}

/// Identity of one version of the file (the engine re-reads it when the stamp changes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    /// `st_dev`.
    pub dev: u64,
    /// `st_ino`.
    pub ino: u64,
    /// `st_size`.
    pub len: u64,
    /// `st_mtime` in ns.
    pub mtime_ns: i128,
}

/// Why the file was refused. Fixed texts, never a path or a content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StateFileError {
    /// Not a regular file (a symbolic link, a FIFO, a directory).
    #[error("intruder alarm state file is not a regular file")]
    NotRegular,
    /// Not owned by the expected uid.
    #[error("intruder alarm state file has the wrong owner")]
    WrongOwner,
    /// Group or other permission bits are set.
    #[error("intruder alarm state file mode is too open")]
    InsecureMode,
    /// Larger than `MAX_STATE_FILE_BYTES`.
    #[error("intruder alarm state file is too large")]
    TooLarge,
    /// Not a valid version-1 document.
    #[error("intruder alarm state file is malformed")]
    Malformed,
    /// The directory is not owned by the uid or is group- or other-writable.
    #[error("intruder alarm state directory is unsafe")]
    UnsafeDir,
    /// Any other I/O error.
    #[error("intruder alarm state file I/O error")]
    Io,
}

/// Reads the file; `Ok(None)` when it is missing.
///
/// # Errors
/// Every [`StateFileError`] but `UnsafeDir`.
pub fn read_state(
    path: &Path,
    uid: u32,
) -> Result<Option<(ArmedState, FileStamp)>, StateFileError> {
    // TDD red stub: always "missing".
    let _ = (path, uid);
    Ok(None)
}

/// The stamp of the file without reading it; `Ok(None)` when it is missing.
///
/// # Errors
/// [`StateFileError::Io`].
pub fn stamp(path: &Path) -> Result<Option<FileStamp>, StateFileError> {
    // TDD red stub.
    let _ = path;
    Ok(None)
}

/// Writes the file atomically with mode 0600.
///
/// # Errors
/// [`StateFileError::UnsafeDir`], [`StateFileError::NotRegular`], [`StateFileError::Io`].
pub fn write_state(
    path: &Path,
    uid: u32,
    armed: bool,
    by: ArmSource,
    now_unix_ms: u64,
) -> Result<(), StateFileError> {
    // TDD red stub: nothing is written.
    let _ = (path, uid, armed, by, now_unix_ms);
    Err(StateFileError::Io)
}

/// `<dir of remote_toml>/STATE_FILE_NAME`; `None` when `remote_toml` has no parent.
#[must_use]
pub fn state_path_next_to(remote_toml: &Path) -> Option<PathBuf> {
    // TDD red stub.
    let _ = remote_toml;
    None
}
