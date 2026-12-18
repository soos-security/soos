//! Lock on removal of a physical security key (GitHub #817; ADR 2026-12-12 "Physical Security
//! Key Transport and Enrolment"; `[hwkey] lock_on_removal`, off by default).
//!
//! The pure decisions live in `soos-hwkey` and the bounded I/O in `soos-hwkey-adapter`
//! ([`RemovalMonitor`]): this module only runs the monitor on a dedicated thread every
//! [`REMOVAL_POLL_INTERVAL_MS`] (sysfs and hidraw are blocking file I/O, each bounded by its
//! own deadline), logs state changes once, writes the runtime status file
//! `<socket_dir>/hwkey-status`, and turns a [`RemovalAction::Lock`] into the daemon's existing
//! dedicated lock action ([`SessionLocker`], logind `LockSession` through `ZbusLogind`), bounded
//! by [`LOCK_ON_REMOVAL_TIMEOUT_MS`]. It never unlocks. An unreadable sysfs never locks: the
//! key counts as present and the status reads `unknown` (owner decision of 2026-12-12).
//!
//! Logs carry enums only: no credential id, public key, device path or session id.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use soos_hwkey::RemovalAction;
use soos_hwkey_adapter::{ArmChange, DeviceOpener, RemovalMonitor, RemovalStatus, StepReport};
use tokio::sync::mpsc as async_mpsc;
use tokio::task::JoinHandle;
use tracing::{info, warn};

use crate::{LockFailure, SessionLocker};

pub use soos_hwkey_adapter::REMOVAL_POLL_INTERVAL_MS;

/// Bound of one lock action (connect, listing and every `LockSession`).
pub const LOCK_ON_REMOVAL_TIMEOUT_MS: u64 = 3_000;
/// Status file name inside the daemon's runtime directory.
pub const HWKEY_STATUS_FILE: &str = "hwkey-status";
/// Mode of the status file (root and the group of the runtime directory read it).
pub const HWKEY_STATUS_FILE_MODE: u32 = 0o640;
/// Temporary file of an in-flight status write.
const HWKEY_STATUS_TEMP_FILE: &str = ".hwkey-status.tmp";

/// One poll of the monitor (implemented by [`RemovalMonitor`]; scripted in tests).
pub trait RemovalStepper: Send + 'static {
    /// One poll at monotonic `now_ms`.
    fn step(&mut self, now_ms: u64) -> StepReport;

    /// One poll that checks `stop` between device probes (review MINOR-2 of #817 PR 2), so a
    /// daemon stop never waits for more than one probe. Defaults to [`Self::step`].
    fn step_with_stop(&mut self, now_ms: u64, stop: &dyn Fn() -> bool) -> StepReport {
        let _ = stop;
        self.step(now_ms)
    }
}

impl<O: DeviceOpener + Send + 'static> RemovalStepper for RemovalMonitor<O> {
    fn step(&mut self, now_ms: u64) -> StepReport {
        RemovalMonitor::step(self, now_ms)
    }

    fn step_with_stop(&mut self, now_ms: u64, stop: &dyn Fn() -> bool) -> StepReport {
        RemovalMonitor::step_with_stop(self, now_ms, stop)
    }
}

/// The status file body: one line, an enum only.
#[must_use]
pub fn encode_status(status: RemovalStatus) -> String {
    format!("lock_on_removal={}\n", status.as_str())
}

/// Writes the status atomically into `dir` (temporary file, `O_NOFOLLOW`, rename). The file takes
/// the group of the runtime directory before the rename, as the proximity status file does:
/// `root:soos` in production, like `/run/soos` (`0750 root:soos`), so the members of the socket
/// group (`soos-gui`, `soos-admin status` without sudo) read it and nobody else does. A failed
/// re-grouping (an unprivileged harness) keeps the creator's group: never wider.
///
/// # Errors
/// The I/O error kind only (no path).
pub fn write_status(dir: &Path, status: RemovalStatus) -> Result<(), ErrorKind> {
    let temp = dir.join(HWKEY_STATUS_TEMP_FILE);
    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.kind()),
    }
    let group = fs::metadata(dir).map(|meta| meta.gid()).ok();
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(HWKEY_STATUS_FILE_MODE)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&temp)?;
        if let Some(gid) = group {
            // Best effort: on failure the file keeps the creator's group (narrower, not wider).
            let _ = std::os::unix::fs::fchown(&file, None, Some(gid));
        }
        file.write_all(encode_status(status).as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, dir.join(HWKEY_STATUS_FILE))
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(error.kind());
    }
    Ok(())
}

/// Removes the status file (daemon stop); a missing file is fine.
pub fn remove_status(dir: &Path) {
    let _ = fs::remove_file(dir.join(HWKEY_STATUS_FILE));
    let _ = fs::remove_file(dir.join(HWKEY_STATUS_TEMP_FILE));
}

/// Logs what changed in one step (each change once).
fn log_step(report: &StepReport, previous: RemovalStatus) {
    match report.change {
        ArmChange::Armed => info!(
            "Security key verified: unplugging it now locks the session (lock on removal armed)"
        ),
        ArmChange::Revoked => info!("The armed security key was revoked: lock on removal disarmed"),
        ArmChange::None => {}
    }
    if report.status == previous {
        return;
    }
    match report.status {
        RemovalStatus::Unknown => warn!(
            state = report.status.as_str(),
            "Security key presence is unknown (sysfs unreadable): the key counts as present and \
             nothing locks"
        ),
        RemovalStatus::Present if previous == RemovalStatus::Unknown => {
            info!("Security key presence readable again");
        }
        _ => {}
    }
}

/// The running lock-on-removal runner.
pub struct RemovalRunner {
    stop: mpsc::Sender<()>,
    stop_flag: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
    locker: JoinHandle<()>,
}

impl std::fmt::Debug for RemovalRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemovalRunner").finish_non_exhaustive()
    }
}

/// Starts the runner: `stepper` polls every `interval` on its own thread, and each
/// [`RemovalAction::Lock`] calls `locker` once, bounded by [`LOCK_ON_REMOVAL_TIMEOUT_MS`].
/// Must be called from within a Tokio runtime.
///
/// # Errors
/// The I/O error kind when the thread cannot be spawned.
pub fn spawn_removal_runner<S: RemovalStepper, L: SessionLocker>(
    mut stepper: S,
    locker: L,
    interval: Duration,
    status_dir: Option<PathBuf>,
) -> Result<RemovalRunner, ErrorKind> {
    let (lock_tx, mut lock_rx) = async_mpsc::channel::<()>(1);
    let locker_task = tokio::spawn(async move {
        while lock_rx.recv().await.is_some() {
            let _ = lock_now(&locker).await;
        }
    });
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_flag = Arc::clone(&stop_flag);
    let thread = std::thread::Builder::new()
        .name("soos-hwkey-removal".into())
        .spawn(move || {
            let start = Instant::now();
            let mut previous = RemovalStatus::Disarmed;
            let mut written: Option<RemovalStatus> = None;
            loop {
                let now_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
                let report =
                    stepper.step_with_stop(now_ms, &|| thread_flag.load(Ordering::Acquire));
                if thread_flag.load(Ordering::Acquire) {
                    break;
                }
                log_step(&report, previous);
                previous = report.status;
                if report.action == RemovalAction::Lock {
                    info!("The verified security key was unplugged: locking the seat sessions");
                    // A lock already pending covers this one too.
                    let _ = lock_tx.try_send(());
                }
                if let Some(dir) = status_dir.as_ref() {
                    if written != Some(report.status) {
                        if let Err(kind) = write_status(dir, report.status) {
                            warn!(error = ?kind, "Security key status file could not be written");
                        }
                        written = Some(report.status);
                    }
                }
                match stop_rx.recv_timeout(interval) {
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            if let Some(dir) = status_dir.as_ref() {
                remove_status(dir);
            }
        })
        .map_err(|e| e.kind());
    match thread {
        Ok(thread) => Ok(RemovalRunner {
            stop: stop_tx,
            stop_flag,
            thread,
            locker: locker_task,
        }),
        Err(kind) => {
            locker_task.abort();
            Err(kind)
        }
    }
}

impl RemovalRunner {
    /// Stops the runner: the thread ends within one poll (joined on a blocking task bounded by
    /// `budget`), the lock task is aborted.
    pub async fn stop(self, budget: Duration) {
        self.stop_flag.store(true, Ordering::Release);
        let _ = self.stop.send(());
        let thread = self.thread;
        let _ =
            tokio::time::timeout(budget, tokio::task::spawn_blocking(move || thread.join())).await;
        self.locker.abort();
    }
}

/// One bounded lock action.
async fn lock_now<L: SessionLocker>(locker: &L) -> Result<usize, LockFailure> {
    let result = tokio::time::timeout(
        Duration::from_millis(LOCK_ON_REMOVAL_TIMEOUT_MS),
        locker.lock_seat_sessions(),
    )
    .await
    .unwrap_or(Err(LockFailure::Timeout));
    match result {
        Ok(sessions) => info!(sessions, "Lock on removal requested"),
        Err(error) => warn!(error = %error, "Lock on removal failed; the session stays as is"),
    }
    result
}
