//! The armed-state file `remote-intruder-alarm.json` next to `remote.toml` (spec §1b.4).
//!
//! - [`read_state`]: `O_NOFOLLOW | O_CLOEXEC`, then fstat checks (regular file, owned by
//!   `uid`, `mode & 0o077 == 0`, at most `MAX_STATE_FILE_BYTES`), a read through
//!   `take(MAX_STATE_FILE_BYTES + 1)`, `v == STATE_FILE_VERSION`, unknown fields refused.
//! - [`write_state`]: the parent directory owned by `uid` and not group- or other-writable;
//!   a temp file with `O_EXCL | O_NOFOLLOW` and mode 0600, write, fsync, rename, fsync the
//!   directory; the temp file is removed on error.
//!
//! Missing means disarmed. Every open uses `O_NONBLOCK`, so a FIFO planted at the path never
//! blocks the caller (auditor constraint C3).

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{MAX_STATE_FILE_BYTES, STATE_FILE_NAME, STATE_FILE_VERSION};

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

/// Opens `path` without following a final symbolic link and without blocking, then fstats it.
/// `Ok(None)` when it is missing.
fn open_checked(path: &Path) -> Result<Option<(File, Metadata)>, StateFileError> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENXIO)) => {
            return Err(StateFileError::NotRegular)
        }
        Err(_) => return Err(StateFileError::Io),
    };
    let meta = file.metadata().map_err(|_| StateFileError::Io)?;
    if !meta.file_type().is_file() {
        return Err(StateFileError::NotRegular);
    }
    Ok(Some((file, meta)))
}

fn stamp_of(meta: &Metadata) -> FileStamp {
    FileStamp {
        dev: meta.dev(),
        ino: meta.ino(),
        len: meta.len(),
        mtime_ns: i128::from(meta.mtime())
            .saturating_mul(1_000_000_000)
            .saturating_add(i128::from(meta.mtime_nsec())),
    }
}

/// The open, fstat and bounded-read body shared by [`read_state`] and the threshold reader
/// (GitHub #839): no final link followed, no blocking, a regular file owned by `uid` with
/// `mode & 0o077 == 0` and at most `max` bytes (checked by fstat, then through
/// `take(max + 1)`). `Ok(None)` when it is missing.
pub(crate) fn read_owned_bounded(
    path: &Path,
    uid: u32,
    max: u64,
) -> Result<Option<(Vec<u8>, FileStamp)>, StateFileError> {
    let Some((file, meta)) = open_checked(path)? else {
        return Ok(None);
    };
    if meta.uid() != uid {
        return Err(StateFileError::WrongOwner);
    }
    if meta.mode() & 0o077 != 0 {
        return Err(StateFileError::InsecureMode);
    }
    if meta.len() > max {
        return Err(StateFileError::TooLarge);
    }
    let limit = max.saturating_add(1);
    let mut buf = Vec::with_capacity(usize::try_from(limit).unwrap_or(0));
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|_| StateFileError::Io)?;
    if u64::try_from(buf.len()).unwrap_or(u64::MAX) > max {
        return Err(StateFileError::TooLarge);
    }
    Ok(Some((buf, stamp_of(&meta))))
}

/// Reads the file; `Ok(None)` when it is missing.
///
/// # Errors
/// Every [`StateFileError`] but `UnsafeDir`.
pub fn read_state(
    path: &Path,
    uid: u32,
) -> Result<Option<(ArmedState, FileStamp)>, StateFileError> {
    let Some((buf, file_stamp)) = read_owned_bounded(path, uid, MAX_STATE_FILE_BYTES)? else {
        return Ok(None);
    };
    let state: ArmedState = serde_json::from_slice(&buf).map_err(|_| StateFileError::Malformed)?;
    if state.v != STATE_FILE_VERSION {
        return Err(StateFileError::Malformed);
    }
    Ok(Some((state, file_stamp)))
}

/// The stamp of the file without reading it; `Ok(None)` when it is missing.
///
/// # Errors
/// [`StateFileError::Io`], or [`StateFileError::NotRegular`] for a link, a FIFO or a
/// directory.
pub fn stamp(path: &Path) -> Result<Option<FileStamp>, StateFileError> {
    Ok(open_checked(path)?.map(|(_, meta)| stamp_of(&meta)))
}

/// How many unique temp names are tried before giving up.
const TEMP_ATTEMPTS: u32 = 3;

/// Creates a fresh temp file `.{name}.{pid}.{nanos}.{attempt}.tmp` in `dir`, mode 0600, never
/// following a link.
fn create_temp(dir: &Path, name: &str) -> Result<(File, PathBuf), StateFileError> {
    let pid = std::process::id();
    for attempt in 0..TEMP_ATTEMPTS {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let tmp = dir.join(format!(".{name}.{pid}.{nanos}.{attempt}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&tmp)
        {
            Ok(file) => return Ok((file, tmp)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => return Err(StateFileError::Io),
        }
    }
    Err(StateFileError::Io)
}

/// Writes the document to the temp file, fsyncs it when `Synced`, and renames it over `path`.
fn fill_and_rename(
    file: &mut File,
    tmp: &Path,
    path: &Path,
    uid: u32,
    bytes: &[u8],
    durability: Durability,
) -> Result<(), StateFileError> {
    let meta = file.metadata().map_err(|_| StateFileError::Io)?;
    if meta.uid() != uid || meta.mode() & 0o777 != 0o600 {
        return Err(StateFileError::Io);
    }
    file.write_all(bytes).map_err(|_| StateFileError::Io)?;
    if durability == Durability::Synced {
        file.sync_all().map_err(|_| StateFileError::Io)?;
        count_fsync();
    }
    fs::rename(tmp, path).map_err(|_| StateFileError::Io)
}

/// Whether the shared atomic writer fsyncs (spec §2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Durability {
    /// Fsync of the temp file and of the directory after the rename (`write_state`).
    Synced,
    /// No fsync (the runtime alarm signal on tmpfs).
    Volatile,
}

#[cfg(test)]
thread_local! {
    /// Test-only fsync counter of the shared writer (spec §2.2, Revision 6): thread-local, so
    /// the parallel unit tests do not interfere.
    static FSYNC_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Records one successful real `sync_all` (test builds only; auditor constraint C4).
#[cfg(test)]
fn count_fsync() {
    FSYNC_COUNT.with(|c| c.set(c.get().saturating_add(1)));
}

#[cfg(not(test))]
fn count_fsync() {}

/// The temp-file, rename and directory code shared by both writers (spec §2.2): `dir` owned by
/// `uid` and not group- or other-writable; a temp file `O_EXCL | O_NOFOLLOW` mode 0600; write;
/// with `Synced`, fsync of the temp file; rename over `dir/name`; with `Synced`, fsync of the
/// directory. The temp file is removed on any error before or during the rename.
pub(crate) fn write_atomic_owned(
    dir: &Path,
    name: &str,
    uid: u32,
    bytes: &[u8],
    durability: Durability,
) -> Result<(), StateFileError> {
    let dir_meta = fs::metadata(dir).map_err(|_| StateFileError::UnsafeDir)?;
    if !dir_meta.is_dir() || dir_meta.uid() != uid || dir_meta.mode() & 0o022 != 0 {
        return Err(StateFileError::UnsafeDir);
    }
    let path = dir.join(name);
    let (mut file, tmp) = create_temp(dir, name)?;
    let written = fill_and_rename(&mut file, &tmp, &path, uid, bytes, durability);
    drop(file);
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if durability == Durability::Volatile {
        return Ok(());
    }
    // Make the rename durable; a failure here leaves a complete file in place.
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
        .open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|_| StateFileError::Io)?;
    count_fsync();
    Ok(())
}

/// Writes the file atomically with mode 0600 (fsync of the file and of the directory).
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
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or(StateFileError::Io)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(StateFileError::Io)?;
    let bytes = serde_json::to_vec(&ArmedState {
        v: STATE_FILE_VERSION,
        armed,
        changed_unix_ms: now_unix_ms,
        by,
    })
    .map_err(|_| StateFileError::Io)?;
    write_atomic_owned(parent, name, uid, &bytes, Durability::Synced)
}

/// `<dir of remote_toml>/STATE_FILE_NAME`; `None` when `remote_toml` has no parent.
#[must_use]
pub fn state_path_next_to(remote_toml: &Path) -> Option<PathBuf> {
    remote_toml
        .parent()
        .filter(|_| remote_toml.file_name().is_some())
        .map(|dir| dir.join(STATE_FILE_NAME))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::arithmetic_side_effects,
        reason = "Contractual unit test utilizes direct assertions and unwrap"
    )]
    use std::os::unix::fs::PermissionsExt;

    use super::{write_state, ArmSource, FSYNC_COUNT};
    use crate::alarm_signal::{write_alarm_signal, AlarmSignal};
    use crate::STATE_FILE_NAME;

    fn fsyncs() -> u64 {
        FSYNC_COUNT.with(std::cell::Cell::get)
    }

    /// ITA27 (spec §2.6 test 5b, Revision 6): one `write_state` fsyncs twice (the temp file
    /// and the directory); one `write_alarm_signal` never fsyncs.
    #[test]
    fn test_ita27_state_file_is_synced_and_alarm_signal_is_not() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let uid = nix::unistd::getuid().as_raw();

        let before = fsyncs();
        write_state(
            &dir.path().join(STATE_FILE_NAME),
            uid,
            true,
            ArmSource::Pc,
            1_700_000_000_000,
        )
        .unwrap();
        assert_eq!(
            fsyncs() - before,
            2,
            "write_state fsyncs the temp file and the directory"
        );

        let before = fsyncs();
        assert_eq!(
            write_alarm_signal(
                dir.path(),
                uid,
                &AlarmSignal::flashing(1_700_000_000_000, 1_700_000_000_000)
            ),
            Ok(()),
            "the alarm signal is written"
        );
        assert_eq!(fsyncs() - before, 0, "the alarm signal is never fsynced");
    }
}
