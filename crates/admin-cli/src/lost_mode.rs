//! `soos-admin lost-mode`: status, arm and clear of the daemon's lost-mode latch (security
//! review 2026-11-10, PPHY-02 / GitHub #570).
//!
//! The latch itself is `soos_daemon::lost_mode::LostMode`: the presence or absence of
//! `<state_dir>/lost-mode` (persistent, `/var/lib/soos/latch`, GitHub #908) or
//! `<runtime_dir>/lost-mode` (`/run/soos`: armed before the upgrade, or by the fallback of an
//! unusable state directory), probed fail closed in both. This module duplicates the fail-closed
//! probe and the file name/mode constants rather than depending on `soos-daemon` (a non-root
//! diagnostic CLI must never link the daemon's Tokio/camera/inference dependency graph);
//! parity is pinned by `tests/lost_mode_tests.rs`.

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::AdminCliError;
use crate::network_lock::FileAction;

/// Runtime directory of the latch; equals the daemon's `[socket] socket_dir` default.
pub const DEFAULT_RUNTIME_FLAG_DIR: &str = "/run/soos";

/// Latch file name; equals `soos_daemon::lost_mode::LOST_MODE_FLAG`.
pub const LOST_MODE_FLAG: &str = "lost-mode";

/// Mode of the latch file: readable by `root:soos`, written by root only. Equals
/// `soos_daemon::lost_mode::LOST_MODE_FLAG_MODE`.
pub const LOST_MODE_FLAG_MODE: u32 = 0o640;

/// `true` when the latch exists as any entry, and on any stat error other than `NotFound`
/// (fail closed, identical to the daemon and PAM rule, security review 2026-11-10, PAM-02 /
/// GitHub #559).
#[must_use]
pub fn is_armed(runtime_dir: &Path) -> bool {
    match std::fs::symlink_metadata(runtime_dir.join(LOST_MODE_FLAG)) {
        Ok(_) => true,
        Err(err) => err.kind() != ErrorKind::NotFound,
    }
}

/// Creates the latch with mode [`LOST_MODE_FLAG_MODE`]. Idempotent: an already-armed latch
/// is left untouched and reported as [`FileAction::Written`] too (the postcondition, "the
/// latch is armed", holds either way).
///
/// # Errors
/// [`AdminCliError::LostMode`] when the runtime directory is missing or the create fails for
/// a reason other than the file already existing.
pub fn arm(runtime_dir: &Path) -> Result<FileAction, AdminCliError> {
    let path = runtime_dir.join(LOST_MODE_FLAG);
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(LOST_MODE_FLAG_MODE)
        .open(&path)
    {
        Ok(_) => Ok(FileAction::Written),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(FileAction::Written),
        Err(err) => Err(AdminCliError::LostMode(format!(
            "failed to arm lost mode at '{}': {err}",
            path.display()
        ))),
    }
}

/// Removes the latch. Idempotent ([`FileAction::Absent`] when it was not armed).
///
/// # Errors
/// [`AdminCliError::LostMode`] when the unlink fails for a reason other than `NotFound`.
pub fn clear(runtime_dir: &Path) -> Result<FileAction, AdminCliError> {
    let path = runtime_dir.join(LOST_MODE_FLAG);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(FileAction::Removed),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(FileAction::Absent),
        Err(err) => Err(AdminCliError::LostMode(format!(
            "failed to clear lost mode at '{}': {err}",
            path.display()
        ))),
    }
}

/// Persistent directory of the latch (GitHub #908); equals
/// `soos_presence_core::lost_mode::LOST_MODE_STATE_DIR`.
pub const DEFAULT_STATE_FLAG_DIR: &str = "/var/lib/soos/latch";

/// Mode of [`DEFAULT_STATE_FLAG_DIR`]; equals
/// `soos_presence_core::lost_mode::LOST_MODE_STATE_DIR_MODE`.
pub const STATE_FLAG_DIR_MODE: u32 = 0o750;

/// The two locations of the latch (GitHub #908): the persistent state directory, where arming
/// writes, and the runtime directory, where a latch armed before the upgrade (or by the
/// fallback of an unusable state directory) may still be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatchDirs {
    /// Daemon runtime directory (`/run/soos`).
    pub runtime: PathBuf,
    /// Persistent state directory (`/var/lib/soos/latch`).
    pub state: PathBuf,
}

/// `true` when the latch is armed in either location, fail closed in both.
#[must_use]
pub fn is_armed_any(dirs: &LatchDirs) -> bool {
    is_armed(&dirs.state) || is_armed(&dirs.runtime)
}

/// Creates the state directory when it is missing (mode [`STATE_FLAG_DIR_MODE`] set explicitly
/// despite the umask, group of the runtime directory when it stats), then checks it through one
/// `O_DIRECTORY | O_NOFOLLOW` descriptor: a real directory owned by the effective user.
fn ensure_state_dir(dirs: &LatchDirs) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

    match std::fs::symlink_metadata(&dirs.state) {
        Ok(_) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {
            std::fs::DirBuilder::new()
                .mode(STATE_FLAG_DIR_MODE)
                .create(&dirs.state)
                .map_err(|e| e.to_string())?;
        }
        Err(err) => return Err(err.to_string()),
    }
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&dirs.state)
        .map_err(|e| format!("not a real directory: {e}"))?;
    let meta = dir.metadata().map_err(|e| e.to_string())?;
    if !meta.file_type().is_dir() || meta.uid() != nix::unistd::geteuid().as_raw() {
        return Err("not a directory owned by this user".to_string());
    }
    if meta.permissions().mode() & 0o7777 != STATE_FLAG_DIR_MODE {
        dir.set_permissions(std::fs::Permissions::from_mode(STATE_FLAG_DIR_MODE))
            .map_err(|e| e.to_string())?;
    }
    if let Ok(runtime) = std::fs::metadata(&dirs.runtime) {
        if runtime.gid() != meta.gid() {
            // A failed re-grouping keeps the directory root-only: never wider.
            let _ = std::os::unix::fs::fchown(&dir, None, Some(runtime.gid()));
        }
    }
    Ok(())
}

/// Outcome of [`arm_persistent`] beyond [`FileAction::Written`]: whether only the runtime
/// latch could be written (armed until the next reboot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmLocation {
    /// The persistent latch is armed (it survives a reboot).
    Persistent,
    /// Only the runtime latch could be armed: a reboot clears it.
    RuntimeOnly,
}

/// Arms the persistent latch, creating the state directory when it is missing. When the state
/// directory is refused (a symbolic link, a non-directory, a foreign owner) or the write fails,
/// falls back to the runtime latch, like the daemon: arming never fails where it worked before.
///
/// # Errors
/// [`AdminCliError::LostMode`] when no location can be armed.
pub fn arm_persistent_at(dirs: &LatchDirs) -> Result<ArmLocation, AdminCliError> {
    let persistent = ensure_state_dir(dirs)
        .map_err(|e| AdminCliError::LostMode(format!("state directory refused: {e}")))
        .and_then(|()| arm(&dirs.state));
    match persistent {
        Ok(_) => Ok(ArmLocation::Persistent),
        Err(first) => match arm(&dirs.runtime) {
            Ok(_) => Ok(ArmLocation::RuntimeOnly),
            Err(_) => Err(first),
        },
    }
}

/// [`arm_persistent_at`] reported as a [`FileAction`] (the postcondition, "the latch is armed",
/// holds either way).
///
/// # Errors
/// [`AdminCliError::LostMode`] when no location can be armed.
pub fn arm_persistent(dirs: &LatchDirs) -> Result<FileAction, AdminCliError> {
    arm_persistent_at(dirs).map(|_| FileAction::Written)
}

/// Removes the latch from both locations: [`FileAction::Removed`] when either existed.
///
/// # Errors
/// [`AdminCliError::LostMode`] when an unlink fails for a reason other than `NotFound`.
pub fn clear_all(dirs: &LatchDirs) -> Result<FileAction, AdminCliError> {
    let hint = |err: AdminCliError| match err {
        AdminCliError::LostMode(text) => AdminCliError::LostMode(format!(
            "{text}; if '{}' is not a directory, remove that entry by hand as root, then run \
             'sudo soos-admin lost-mode clear' again",
            dirs.state.display()
        )),
        other => other,
    };
    let state = clear(&dirs.state).map_err(hint);
    let runtime = clear(&dirs.runtime);
    match (state?, runtime?) {
        (FileAction::Absent, FileAction::Absent) => Ok(FileAction::Absent),
        _ => Ok(FileAction::Removed),
    }
}

/// Read-only report of [`is_armed`].
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LostModeReport {
    /// Whether the latch is armed.
    pub armed: bool,
    /// The latch file path that was probed (the persistent latch with [`Self::probe_dirs`]).
    pub path: PathBuf,
    /// The runtime latch, only when present (armed before the upgrade, or by the fallback).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legacy_path: Option<PathBuf>,
}

impl LostModeReport {
    /// Reports the latch state of both locations (GitHub #908).
    #[must_use]
    pub fn probe_dirs(dirs: &LatchDirs) -> Self {
        let legacy = is_armed(&dirs.runtime).then(|| dirs.runtime.join(LOST_MODE_FLAG));
        Self {
            armed: is_armed_any(dirs),
            path: dirs.state.join(LOST_MODE_FLAG),
            legacy_path: legacy,
        }
    }

    /// Reports the latch state of `runtime_dir`.
    #[must_use]
    pub fn probe(runtime_dir: &Path) -> Self {
        Self {
            armed: is_armed(runtime_dir),
            path: runtime_dir.join(LOST_MODE_FLAG),
            legacy_path: None,
        }
    }

    /// Human-readable aligned table (mirrors `network_lock::NetworkLockReport`).
    #[must_use]
    pub fn format_table(&self) -> String {
        let mut text = format!(
            "Lost mode:   {}\nLatch path:  {}\n",
            if self.armed { "ARMED" } else { "not armed" },
            self.path.display()
        );
        if let Some(legacy) = self.legacy_path.as_ref() {
            use std::fmt::Write as _;
            let _ = writeln!(
                text,
                "Also armed:  {} (cleared by a reboot or 'lost-mode clear')",
                legacy.display()
            );
        }
        text
    }

    /// Machine-readable JSON.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    /// `0` when not armed, `1` when armed (mirrors `NetworkLockReport::exit_code`).
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        i32::from(self.armed)
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Unit tests of the lost-mode latch use direct assertions"
)]
mod tests {
    use super::*;

    #[test]
    fn is_armed_false_when_absent() {
        let temp = tempfile::tempdir().unwrap();
        assert!(!is_armed(temp.path()));
    }

    #[test]
    fn arm_then_is_armed_true() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(arm(temp.path()).unwrap(), FileAction::Written);
        assert!(is_armed(temp.path()));
    }

    #[test]
    fn arm_is_idempotent() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(arm(temp.path()).unwrap(), FileAction::Written);
        assert_eq!(arm(temp.path()).unwrap(), FileAction::Written);
    }

    #[test]
    fn clear_removes_an_armed_latch() {
        let temp = tempfile::tempdir().unwrap();
        arm(temp.path()).unwrap();
        assert_eq!(clear(temp.path()).unwrap(), FileAction::Removed);
        assert!(!is_armed(temp.path()));
    }

    #[test]
    fn clear_is_idempotent() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(clear(temp.path()).unwrap(), FileAction::Absent);
    }

    #[test]
    fn is_armed_fails_closed_on_dangling_symlink() {
        let temp = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(
            temp.path().join("never-exists"),
            temp.path().join(LOST_MODE_FLAG),
        )
        .unwrap();
        assert!(is_armed(temp.path()));
    }

    #[test]
    fn arm_fails_when_runtime_dir_is_missing() {
        let temp = tempfile::tempdir().unwrap();
        assert!(arm(&temp.path().join("does-not-exist")).is_err());
    }

    #[test]
    fn report_reflects_state() {
        let temp = tempfile::tempdir().unwrap();
        assert!(!LostModeReport::probe(temp.path()).armed);
        assert_eq!(LostModeReport::probe(temp.path()).exit_code(), 0);
        arm(temp.path()).unwrap();
        assert!(LostModeReport::probe(temp.path()).armed);
        assert_eq!(LostModeReport::probe(temp.path()).exit_code(), 1);
    }
}
