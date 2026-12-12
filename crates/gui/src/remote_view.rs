//! Remote camera view indicator while the session is unlocked (GitHub #763, ADR 2026-12-12
//! "On-Screen Remote View Indicator").
//!
//! The daemon raises a device-wide remote view flag while it serves `soos-remote` live camera
//! frames and answers it in every `LockState` snapshot. The lock-screen adapters show it while the
//! session is locked; this monitor shows it in `soos-gui`, so the person at the unlocked PC sees it
//! too (`camera_view_unlocked = true`). It polls through the coordinated `soos-lockstatus` poller:
//! one lock file and one shared cache per user, so the GUI never adds a daemon connection or a
//! `LockState` request beyond the per-user budget of the lock-screen clients. Every failure reads
//! `false` (nothing shown), like the lock-screen adapters.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use soos_lockstatus::poll::Poller;

/// Poll interval of the GUI monitor: the notice appears at most about one second (plus the
/// 250 ms shared cache) after the daemon raised the flag.
pub const REMOTE_VIEW_POLL_INTERVAL_MS: u64 = 1000;

/// The notice shown while the flag is set. It says only that a view is served: never who views,
/// from where, or what the camera sees.
pub const REMOTE_VIEW_NOTICE: &str = "Remote camera view: soos-remote is showing this PC's \
     camera on another device right now.";

/// Sleep granularity of the monitor thread, so dropping the monitor never waits for a back-off.
const MONITOR_TICK: Duration = Duration::from_millis(50);

/// One poll of the remote view flag: the flag and the delay before the next poll.
pub trait RemoteViewSource: Send + 'static {
    /// Polls once; a failure answers `false`.
    fn poll(&mut self) -> (bool, Duration);
}

impl RemoteViewSource for Poller {
    fn poll(&mut self) -> (bool, Duration) {
        let (view, delay) = Poller::poll(self);
        (view.remote_view, delay)
    }
}

/// The notice for the current flag, `None` when no view is served.
#[must_use]
pub fn remote_view_notice(active: bool) -> Option<&'static str> {
    active.then_some(REMOTE_VIEW_NOTICE)
}

/// Background thread publishing the remote view flag.
pub struct RemoteViewMonitor {
    active: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl RemoteViewMonitor {
    /// Spawns the monitor over `source`; `on_change` runs (on the monitor thread) every time the
    /// published flag changes, for example to request a repaint.
    ///
    /// # Errors
    ///
    /// Returns the OS error if the thread cannot be spawned.
    pub fn spawn(
        mut source: Box<dyn RemoteViewSource>,
        on_change: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<Self> {
        let active = Arc::new(AtomicBool::new(false));
        let running = Arc::new(AtomicBool::new(true));
        let thread_active = Arc::clone(&active);
        let thread_running = Arc::clone(&running);
        let handle = thread::Builder::new()
            .name("soos-gui-remote-view".to_string())
            .spawn(move || {
                while thread_running.load(Ordering::Acquire) {
                    let (flag, delay) = source.poll();
                    if thread_active.swap(flag, Ordering::AcqRel) != flag {
                        tracing::info!(active = flag, "remote camera view indicator changed");
                        on_change();
                    }
                    let until = Instant::now().checked_add(delay);
                    while thread_running.load(Ordering::Acquire)
                        && until.is_some_and(|t| Instant::now() < t)
                    {
                        thread::sleep(MONITOR_TICK);
                    }
                }
            })?;
        Ok(Self {
            active,
            running,
            handle: Some(handle),
        })
    }

    /// Spawns the monitor over the daemon socket of this user, through the coordinated
    /// `soos-lockstatus` poller (`$XDG_RUNTIME_DIR` lock file and cache).
    ///
    /// # Errors
    ///
    /// Returns the OS error if the thread cannot be spawned.
    pub fn system(on_change: Arc<dyn Fn() + Send + Sync>) -> std::io::Result<Self> {
        let poller = Poller::new(
            PathBuf::from(soos_lockstatus::DEFAULT_SOCKET_PATH),
            std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
            soos_lockstatus::current_uid(),
            REMOTE_VIEW_POLL_INTERVAL_MS,
        );
        Self::spawn(Box::new(poller), on_change)
    }

    /// The last published flag. Lock-free; safe to call every frame.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}

impl Drop for RemoteViewMonitor {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
