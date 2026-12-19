//! The baseline file (GitHub #819 PR 4, owner decision of 2026-12-19): the only file the helper
//! ever writes. `<XDG_STATE_HOME>/soos/sonar-baseline` (else `<HOME>/.local/state/soos/`), in the
//! owner's own state directory, mode 0600, written atomically (a fresh temp created with
//! `create_new` 0600 in the same directory, synced, renamed over the file, the directory synced),
//! at most [`MAX_BASELINE_BYTES`]. Reading refuses a link, a non-regular file, another owner, any
//! group or other permission bit, and a larger file; the open file must be the one checked.
//! The record is the echo magnitudes of [`crate::baseline`], never audio.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::baseline::MAX_BASELINE_BYTES;
use crate::error::BaselineError;

/// The baseline file name inside the `soos` state directory.
pub const BASELINE_FILE_NAME: &str = "sonar-baseline";

/// Where the baseline is kept and read; the seam of the command line.
pub trait BaselineStore {
    /// The stored record, at most [`MAX_BASELINE_BYTES`].
    ///
    /// # Errors
    ///
    /// A [`BaselineError`]; [`BaselineError::Missing`] when nothing was saved.
    fn load(&mut self) -> Result<Vec<u8>, BaselineError>;

    /// Replaces the stored record with `bytes`.
    ///
    /// # Errors
    ///
    /// A [`BaselineError`]; the previous record is then unchanged.
    fn save(&mut self, bytes: &[u8]) -> Result<(), BaselineError>;

    /// The absolute path of the stored record, when the store is a file (printed by the command
    /// line so the owner sees where `--calibrate` saved and where `--monitor` looked).
    fn location(&self) -> Option<PathBuf> {
        None
    }
}

/// The `soos` state directory: `<XDG_STATE_HOME>/soos` when `XDG_STATE_HOME` is absolute, else
/// `<HOME>/.local/state/soos` when `HOME` is absolute, else `None` (a relative value is ignored,
/// as the XDG specification requires). The same rule as `soos-lights`.
#[must_use]
pub fn state_dir(xdg_state_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    if let Some(base) = xdg_state_home.map(Path::new).filter(|p| p.is_absolute()) {
        return Some(base.join("soos"));
    }
    home.map(Path::new)
        .filter(|p| p.is_absolute())
        .map(|h| h.join(".local").join("state").join("soos"))
}

/// The production store: one file in the owner's state directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStore {
    dir: Option<PathBuf>,
    uid: u32,
}

impl FileStore {
    /// A store in `dir` (`None`: no usable state directory) owned by `uid`. No I/O.
    #[must_use]
    pub const fn new(dir: Option<PathBuf>, uid: u32) -> Self {
        Self { dir, uid }
    }

    /// The baseline path, when there is a state directory.
    #[must_use]
    pub fn path(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(BASELINE_FILE_NAME))
    }

    fn dir(&self) -> Result<&Path, BaselineError> {
        self.dir.as_deref().ok_or(BaselineError::NoStateDir)
    }
}

/// `dir` is a real directory (not a link) owned by `uid` with no group or other write bit (the
/// rule of the shared `soos` state directory).
fn check_dir(dir: &Path, uid: u32) -> Result<(), BaselineError> {
    let meta = fs::symlink_metadata(dir).map_err(|e| match e.kind() {
        ErrorKind::NotFound => BaselineError::Missing,
        _ => BaselineError::Io,
    })?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o022 != 0 {
        return Err(BaselineError::Unsafe);
    }
    Ok(())
}

/// Creates each missing component of the absolute `dir` alone, mode 0700 (never a recursive
/// create), then applies [`check_dir`] to `dir` itself: the rule [`FileStore::load`] applies.
/// An existing ancestor is resolved like any path the reader opens (a link such as
/// `/home -> var/home` is followed and must lead to a directory); only the `soos` directory
/// itself must not be a link (GitHub #819 PR 4 review: the writer and the reader apply the same
/// rule).
fn ensure_dir(dir: &Path, uid: u32) -> Result<(), BaselineError> {
    if !dir.is_absolute() {
        return Err(BaselineError::NoStateDir);
    }
    let mut path = PathBuf::new();
    for component in dir.components() {
        match component {
            Component::RootDir | Component::Normal(_) => path.push(component.as_os_str()),
            Component::CurDir => continue,
            Component::ParentDir | Component::Prefix(_) => return Err(BaselineError::NoStateDir),
        }
        let is_last = path.as_path() == dir;
        let found = if is_last {
            fs::symlink_metadata(&path)
        } else {
            fs::metadata(&path)
        };
        match found {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(BaselineError::Unsafe),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                match DirBuilder::new().mode(0o700).create(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                    Err(_) => return Err(BaselineError::Io),
                }
            }
            Err(_) => return Err(BaselineError::Io),
        }
    }
    check_dir(dir, uid)
}

/// A per-process counter that makes every temp name unique.
static TEMP_COUNTER: AtomicU32 = AtomicU32::new(0);

impl BaselineStore for FileStore {
    fn location(&self) -> Option<PathBuf> {
        self.path()
    }

    fn load(&mut self) -> Result<Vec<u8>, BaselineError> {
        let dir = self.dir()?;
        check_dir(dir, self.uid)?;
        let path = dir.join(BASELINE_FILE_NAME);
        let meta = fs::symlink_metadata(&path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => BaselineError::Missing,
            _ => BaselineError::Io,
        })?;
        if !meta.is_file() || meta.uid() != self.uid || meta.mode() & 0o077 != 0 {
            return Err(BaselineError::Unsafe);
        }
        let limit = u64::try_from(MAX_BASELINE_BYTES).unwrap_or(u64::MAX);
        if meta.len() > limit {
            return Err(BaselineError::TooLarge);
        }
        let file = File::open(&path).map_err(|_| BaselineError::Io)?;
        // The file opened must be the file checked (no swap between the check and the open).
        let opened = file.metadata().map_err(|_| BaselineError::Io)?;
        if !opened.is_file() || opened.dev() != meta.dev() || opened.ino() != meta.ino() {
            return Err(BaselineError::Unsafe);
        }
        let mut bytes = Vec::with_capacity(MAX_BASELINE_BYTES);
        file.take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|_| BaselineError::Io)?;
        if bytes.len() > MAX_BASELINE_BYTES {
            return Err(BaselineError::TooLarge);
        }
        Ok(bytes)
    }

    fn save(&mut self, bytes: &[u8]) -> Result<(), BaselineError> {
        if bytes.len() > MAX_BASELINE_BYTES {
            return Err(BaselineError::TooLarge);
        }
        let dir = self.dir()?.to_path_buf();
        ensure_dir(&dir, self.uid)?;
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(
            ".{BASELINE_FILE_NAME}.{}.{n}.tmp",
            std::process::id()
        ));
        // `create_new` (O_CREAT | O_EXCL) never follows a link and never reuses a file.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|_| BaselineError::Io)?;
        let written = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(&tmp, dir.join(BASELINE_FILE_NAME)));
        drop(file);
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
            return Err(BaselineError::Io);
        }
        File::open(&dir)
            .and_then(|d| d.sync_all())
            .map_err(|_| BaselineError::Io)
    }
}
