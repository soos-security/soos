//! Atomic replacement of the daemon configuration file shared by the managed-block writers of
//! `soos-admin` (`camera ir-emitter configure`, GitHub #378, and `absence-lock`, GitHub #811).
//!
//! The original is read without following a symbolic link (a link is refused), bounded by
//! [`MAX_DAEMON_CONFIG_BYTES`]; the new text goes to a fresh temporary sibling (mode of the
//! original masked to 0644, or 0644 for a new file; owner of the original kept when running as
//! root), is synced, and replaces the target only if the target is still the file read (same
//! device, inode, size and mtime). The temporary file is removed on every failure. Every error
//! is built by the caller's constructor, so each command keeps its own error variant.

use std::fs::{File, OpenOptions};
use std::io::{Read as _, Write as _};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use soos_camera_v4l::diagnostics::sanitize_display_text;

use crate::daemon_config::MAX_DAEMON_CONFIG_BYTES;
use crate::error::AdminCliError;

/// Builds the caller's error from a message.
pub(crate) type ErrorFn = fn(String) -> AdminCliError;

/// Attempts at a fresh temporary file name.
const MAX_TEMP_ATTEMPTS: u32 = 16;

/// Displayable path: control characters and bidirectional overrides replaced.
pub(crate) fn sanitize_path_text(path: &Path) -> String {
    sanitize_display_text(&path.to_string_lossy())
}

/// Replaces `config_path` with `text` atomically (see the module documentation); `original` is
/// what [`read_original`] returned for it.
pub(crate) fn replace_file(
    config_path: &Path,
    text: &str,
    original: Option<&Original>,
    err: ErrorFn,
) -> Result<(), AdminCliError> {
    let dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = config_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| err(String::from("the configuration path has no file name")))?;
    let (tmp, file) = create_temp(dir, &name, err)?;
    let result = publish(file, &tmp, config_path, dir, text, original, err);
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// The original file as found: its text and identity.
pub(crate) struct Original {
    /// The text read.
    pub(crate) text: String,
    dev: u64,
    ino: u64,
    len: u64,
    mtime: (i64, i64),
    mode: u32,
    owner: (u32, u32),
}

impl Original {
    /// Whether the file belongs to `owner` and nobody else can write it.
    pub(crate) fn is_safe(&self, owner: u32) -> bool {
        self.owner.0 == owner && self.mode & 0o022 == 0
    }
}

/// Runs `with` on a file of its own beside `config_path` that holds `text` (mode 0600), and takes it
/// away again.
pub(crate) fn with_candidate<T>(
    config_path: &Path,
    text: &str,
    err: ErrorFn,
    with: impl FnOnce(&Path) -> T,
) -> Result<T, AdminCliError> {
    let dir = config_path.parent().unwrap_or_else(|| Path::new("."));
    let (tmp, mut file) = create_temp(dir, "check", err)?;
    let result = file
        .write_all(text.as_bytes())
        .map(|()| with(&tmp))
        .map_err(|e| err(format!("cannot write in {}: {e}", sanitize_path_text(dir))));
    let _ = std::fs::remove_file(&tmp);
    result
}

/// Reads `path` without following a symbolic link, bounded by [`MAX_DAEMON_CONFIG_BYTES`].
pub(crate) fn read_original(path: &Path, err: ErrorFn) -> Result<Option<Original>, AdminCliError> {
    let shown = sanitize_path_text(path);
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
            return Err(err(format!(
                "{shown} is a symbolic link; edit its target instead"
            )))
        }
        Err(e) => return Err(err(format!("cannot open {shown}: {e}"))),
    };
    let meta = file
        .metadata()
        .map_err(|e| err(format!("cannot examine {shown}: {e}")))?;
    if !meta.is_file() {
        return Err(err(format!("{shown} is not a regular file")));
    }
    if meta.len() > MAX_DAEMON_CONFIG_BYTES {
        return Err(err(format!(
            "{shown} is larger than {MAX_DAEMON_CONFIG_BYTES} bytes"
        )));
    }
    let mut bytes = Vec::new();
    file.take(MAX_DAEMON_CONFIG_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| err(format!("cannot read {shown}: {e}")))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_DAEMON_CONFIG_BYTES {
        return Err(err(format!(
            "{shown} is larger than {MAX_DAEMON_CONFIG_BYTES} bytes"
        )));
    }
    let text = String::from_utf8(bytes).map_err(|_| err(format!("{shown} is not UTF-8 text")))?;
    Ok(Some(Original {
        text,
        dev: meta.dev(),
        ino: meta.ino(),
        len: meta.len(),
        mtime: (meta.mtime(), meta.mtime_nsec()),
        mode: meta.mode(),
        owner: (meta.uid(), meta.gid()),
    }))
}

/// `true` when `path` still is the file read (or still absent).
fn unchanged(path: &Path, original: Option<&Original>) -> bool {
    match (std::fs::symlink_metadata(path), original) {
        (Err(e), None) => e.kind() == std::io::ErrorKind::NotFound,
        (Ok(meta), Some(o)) => {
            meta.is_file()
                && meta.dev() == o.dev
                && meta.ino() == o.ino
                && meta.len() == o.len
                && (meta.mtime(), meta.mtime_nsec()) == o.mtime
        }
        _ => false,
    }
}

/// Creates a fresh temporary sibling of `path`.
fn create_temp(dir: &Path, name: &str, err: ErrorFn) -> Result<(PathBuf, File), AdminCliError> {
    let pid = std::process::id();
    for attempt in 0..MAX_TEMP_ATTEMPTS {
        let tmp = dir.join(format!(".{name}.soos-admin.{pid}.{attempt}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&tmp)
        {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(err(format!(
                    "cannot create a temporary file in {}: {e}",
                    sanitize_path_text(dir)
                )))
            }
        }
    }
    Err(err(format!(
        "no free temporary file name in {}",
        sanitize_path_text(dir)
    )))
}

/// Writes, syncs, re-checks and renames the temporary file.
fn publish(
    mut file: File,
    tmp: &Path,
    target: &Path,
    dir: &Path,
    text: &str,
    original: Option<&Original>,
    err: ErrorFn,
) -> Result<(), AdminCliError> {
    let shown = sanitize_path_text(target);
    let io = |e: std::io::Error| err(format!("cannot write {shown}: {e}"));
    file.write_all(text.as_bytes()).map_err(io)?;
    let mode = original.map_or(0o644, |o| o.mode & 0o644);
    file.set_permissions(std::fs::Permissions::from_mode(mode))
        .map_err(io)?;
    if let Some(o) = original {
        if nix::unistd::geteuid().is_root() {
            std::os::unix::fs::fchown(&file, Some(o.owner.0), Some(o.owner.1)).map_err(io)?;
        }
    }
    file.sync_all().map_err(io)?;
    drop(file);
    if !unchanged(target, original) {
        return Err(err(format!(
            "{shown} changed while it was being updated; nothing was written"
        )));
    }
    std::fs::rename(tmp, target).map_err(io)?;
    File::open(dir).and_then(|d| d.sync_all()).map_err(io)?;
    Ok(())
}

/// `text` without the managed block delimited by the exact lines `begin` and `end` (the
/// markers included); `None` when the markers are unbalanced, repeated or out of order.
pub(crate) fn strip_managed_block(text: &str, begin: &str, end: &str) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let is = |line: &str, marker: &str| line.trim_end_matches(['\n', '\r']) == marker;
    let begins: Vec<usize> = (0..lines.len())
        .filter(|i| lines.get(*i).is_some_and(|l| is(l, begin)))
        .collect();
    let ends: Vec<usize> = (0..lines.len())
        .filter(|i| lines.get(*i).is_some_and(|l| is(l, end)))
        .collect();
    match (begins.as_slice(), ends.as_slice()) {
        ([], []) => Some(text.to_string()),
        ([first], [last]) if first < last => Some(
            lines
                .iter()
                .enumerate()
                .filter(|(i, _)| i < first || i > last)
                .map(|(_, l)| *l)
                .collect(),
        ),
        _ => None,
    }
}
