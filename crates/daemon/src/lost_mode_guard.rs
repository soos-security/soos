//! The persistent state directory of the lost-mode latch and the lock on arming (GitHub #908,
//! owner decisions of 2026-12-23; ADR 2026-12-23 "Lost Mode Survives a Reboot, Locks on Arming
//! and Refuses the Remote Unlock").
//!
//! [`prepare_state_dir`] runs once at start: it creates or narrows
//! [`soos_presence_core::lost_mode::LOST_MODE_STATE_DIR`] (`0750`, the group of the runtime
//! directory, `root:soos` in production) without ever following a symbolic link, and never fails
//! the start: the latch probe stays fail closed per file whatever happens here.
//!
//! [`spawn_lost_mode_lock`] polls the latch (and evaluates the opt-in dead-man rule) every
//! [`LOST_MODE_POLL_INTERVAL_MS`] and, on an arming it observes, locks every seat session that is
//! not locked yet through the daemon's existing lock action ([`SessionLocker`], logind
//! `LockSession`, the walk-away lock and lock-on-removal action), bounded by
//! [`LOST_MODE_LOCK_TIMEOUT_MS`]. It only ever locks: no unlock call, no latch write other than
//! the dead-man rule's own arming. The three arming paths (the daemon request of the phone and of
//! local peers, `soos-admin lost-mode arm` writing the file as root, the dead-man rule) all end
//! in the same latch file, so they all lock the same way. A failed lock never touches the latch.
//!
//! Logs carry kinds and counts only: no path, no session id.

use std::fs::{DirBuilder, OpenOptions};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use soos_presence_core::lost_mode::{LostModeLockEdge, LOST_MODE_STATE_DIR_MODE};
use tokio::task::JoinHandle;
use tracing::{info, warn};

use crate::dead_man::DeadManRule;
use crate::lost_mode::LostMode;
use crate::{LockFailure, SessionLocker};

/// Poll interval of the lock on arming: an arming locks within about this long.
pub const LOST_MODE_POLL_INTERVAL_MS: u64 = 1_000;

/// Bound of one lock action (connect, listing and every `LockSession`).
pub const LOST_MODE_LOCK_TIMEOUT_MS: u64 = 3_000;

/// What [`prepare_state_dir`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateDirOutcome {
    /// The directory did not exist and was created.
    Created,
    /// Its mode or group was narrowed back.
    Repaired,
    /// Nothing to change.
    Unchanged,
}

/// Creates `state_dir` (one level, the parent must exist) or checks and narrows an existing one:
/// a real directory (never a symbolic link) owned by the effective user (root in production),
/// mode exactly [`LOST_MODE_STATE_DIR_MODE`], group of `runtime_dir` when that one stats. Every
/// check and fix-up goes through one descriptor opened with `O_DIRECTORY | O_NOFOLLOW`, so a
/// swapped entry is never followed. A failed re-grouping keeps the current group (never wider
/// than `0750`).
///
/// # Errors
/// The I/O error kind: `InvalidInput` for a symbolic link or a non-directory, `PermissionDenied`
/// for a foreign owner, otherwise the kind of the failed call.
pub fn prepare_state_dir(
    state_dir: &Path,
    runtime_dir: &Path,
) -> Result<StateDirOutcome, ErrorKind> {
    let mut outcome = StateDirOutcome::Unchanged;
    match std::fs::symlink_metadata(state_dir) {
        Ok(_) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {
            DirBuilder::new()
                .mode(LOST_MODE_STATE_DIR_MODE)
                .create(state_dir)
                .map_err(|e| e.kind())?;
            outcome = StateDirOutcome::Created;
        }
        Err(err) => return Err(err.kind()),
    }
    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(state_dir)
        .map_err(|e| match e.raw_os_error() {
            Some(libc::ELOOP | libc::ENOTDIR) => ErrorKind::InvalidInput,
            _ => e.kind(),
        })?;
    let meta = dir.metadata().map_err(|e| e.kind())?;
    if !meta.file_type().is_dir() {
        return Err(ErrorKind::InvalidInput);
    }
    if meta.uid() != nix::unistd::geteuid().as_raw() {
        return Err(ErrorKind::PermissionDenied);
    }
    let mut changed = false;
    if meta.permissions().mode() & 0o7777 != LOST_MODE_STATE_DIR_MODE {
        dir.set_permissions(std::fs::Permissions::from_mode(LOST_MODE_STATE_DIR_MODE))
            .map_err(|e| e.kind())?;
        changed = true;
    }
    if let Ok(runtime) = std::fs::metadata(runtime_dir) {
        if runtime.gid() != meta.gid() {
            match std::os::unix::fs::fchown(&dir, None, Some(runtime.gid())) {
                Ok(()) => changed = true,
                Err(err) => warn!(
                    error = ?err.kind(),
                    "Lost-mode state directory keeps its group; only its owner can probe it"
                ),
            }
        }
    }
    if changed && outcome == StateDirOutcome::Unchanged {
        outcome = StateDirOutcome::Repaired;
    }
    Ok(outcome)
}

/// The running lock-on-arming task.
#[derive(Debug)]
pub struct LostModeLockTask {
    task: JoinHandle<()>,
}

impl LostModeLockTask {
    /// Stops the task (a lock call in flight is abandoned; logind may still run it).
    pub fn stop(self) {
        self.task.abort();
    }
}

/// Starts the lock on arming. Must be called from within a Tokio runtime.
pub fn spawn_lost_mode_lock<L: SessionLocker>(
    latch: LostMode,
    dead_man: Option<Arc<DeadManRule>>,
    locker: L,
    interval: Duration,
) -> LostModeLockTask {
    // The start state is read now, at the call, not when the task first runs: an arming that
    // happens right after this call is a transition and locks.
    let mut edge = LostModeLockEdge::new(latch.is_engaged());
    let task = tokio::spawn(async move {
        loop {
            tokio::time::sleep(interval).await;
            let engaged =
                dead_man.as_ref().is_some_and(|rule| rule.enforce()) || latch.is_engaged();
            if !edge.observe(engaged) {
                continue;
            }
            let result = tokio::time::timeout(
                Duration::from_millis(LOST_MODE_LOCK_TIMEOUT_MS),
                locker.lock_seat_sessions(),
            )
            .await
            .unwrap_or(Err(LockFailure::Timeout));
            match result {
                Ok(sessions) => info!(sessions, "Lost mode armed: seat sessions asked to lock"),
                Err(error) => warn!(
                    error = %error,
                    "Lost mode armed but the seat sessions could not be locked; the latch stays armed"
                ),
            }
            edge.lock_result(result.is_ok());
        }
    });
    LostModeLockTask { task }
}
