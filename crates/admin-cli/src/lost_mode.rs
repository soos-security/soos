//! `soos-admin lost-mode`: status, arm and clear of the daemon's lost-mode latch (security
//! review 2026-11-10, PPHY-02 / GitHub #570).
//!
//! The latch itself is `soos_daemon::lost_mode::LostMode`: the presence or absence of
//! `<runtime_dir>/lost-mode`, probed fail closed. This module duplicates the fail-closed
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

/// Read-only report of [`is_armed`].
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LostModeReport {
    /// Whether the latch is armed.
    pub armed: bool,
    /// The latch file path that was probed.
    pub path: PathBuf,
}

impl LostModeReport {
    /// Reports the latch state of `runtime_dir`.
    #[must_use]
    pub fn probe(runtime_dir: &Path) -> Self {
        Self {
            armed: is_armed(runtime_dir),
            path: runtime_dir.join(LOST_MODE_FLAG),
        }
    }

    /// Human-readable aligned table (mirrors `network_lock::NetworkLockReport`).
    #[must_use]
    pub fn format_table(&self) -> String {
        format!(
            "Lost mode:   {}\nLatch path:  {}\n",
            if self.armed { "ARMED" } else { "not armed" },
            self.path.display()
        )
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
