//! Contract tests of the unlocked-session remote camera view indicator of `soos-gui` (GitHub #763,
//! second slice; ADR 2026-12-12 "On-Screen Remote View Indicator"; matrix RVI10).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use soos_gui::remote_view::{
    remote_view_notice, RemoteViewMonitor, RemoteViewSource, REMOTE_VIEW_NOTICE,
    REMOTE_VIEW_POLL_INTERVAL_MS,
};
use soos_lockstatus::poll::Poller;

/// A source whose flag the test sets; it answers after `delay`.
struct Scripted {
    flag: Arc<AtomicBool>,
    polls: Arc<AtomicUsize>,
    delay: Duration,
}

impl RemoteViewSource for Scripted {
    fn poll(&mut self) -> (bool, Duration) {
        self.polls.fetch_add(1, Ordering::SeqCst);
        (self.flag.load(Ordering::SeqCst), self.delay)
    }
}

fn wait_for(cond: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    cond()
}

/// RVI10: the monitor publishes the polled flag, asks for a repaint on every change and never on a
/// stable flag, and starts with `false` (nothing shown before the first answer).
#[test]
fn test_rvi_monitor_publishes_the_flag_and_repaints_on_change() {
    let flag = Arc::new(AtomicBool::new(false));
    let polls = Arc::new(AtomicUsize::new(0));
    let repaints = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&repaints);
    let monitor = RemoteViewMonitor::spawn(
        Box::new(Scripted {
            flag: Arc::clone(&flag),
            polls: Arc::clone(&polls),
            delay: Duration::from_millis(10),
        }),
        Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }),
    )
    .unwrap();
    assert!(!monitor.is_active());
    assert!(wait_for(|| polls.load(Ordering::SeqCst) >= 3));
    assert!(!monitor.is_active());
    assert_eq!(
        repaints.load(Ordering::SeqCst),
        0,
        "a stable flag repaints nothing"
    );

    flag.store(true, Ordering::SeqCst);
    assert!(wait_for(|| monitor.is_active()), "the flag reaches the GUI");
    assert!(wait_for(|| repaints.load(Ordering::SeqCst) == 1));

    flag.store(false, Ordering::SeqCst);
    assert!(wait_for(|| !monitor.is_active()), "the flag clears");
    assert!(wait_for(|| repaints.load(Ordering::SeqCst) == 2));
}

/// RVI10: dropping the monitor stops its thread promptly even in a long back-off delay.
#[test]
fn test_rvi_monitor_drop_is_prompt_during_a_long_delay() {
    let polls = Arc::new(AtomicUsize::new(0));
    let monitor = RemoteViewMonitor::spawn(
        Box::new(Scripted {
            flag: Arc::new(AtomicBool::new(false)),
            polls: Arc::clone(&polls),
            delay: Duration::from_secs(30),
        }),
        Arc::new(|| {}),
    )
    .unwrap();
    assert!(wait_for(|| polls.load(Ordering::SeqCst) == 1));
    let start = Instant::now();
    drop(monitor);
    assert!(
        start.elapsed() < Duration::from_millis(1000),
        "drop joins promptly"
    );
    assert_eq!(
        polls.load(Ordering::SeqCst),
        1,
        "no poll before the delay ends"
    );
}

/// RVI10: the notice exists only while the flag is set and says only that a view is served.
#[test]
fn test_rvi_notice_text() {
    assert_eq!(remote_view_notice(false), None);
    assert_eq!(remote_view_notice(true), Some(REMOTE_VIEW_NOTICE));
    assert!(REMOTE_VIEW_NOTICE.starts_with("Remote camera view"));
    let lower = REMOTE_VIEW_NOTICE.to_ascii_lowercase();
    for forbidden in ["passkey", "uid", "funnel", "tailnet", "address", "frame"] {
        assert!(!lower.contains(forbidden), "notice names {forbidden}");
    }
    assert_eq!(REMOTE_VIEW_POLL_INTERVAL_MS, 1000);
}

/// RVI10: the production source is the coordinated `soos-lockstatus` poller; an unreachable
/// daemon reads `false` and backs off at least one poll interval.
#[test]
fn test_rvi_lockstatus_poller_source_fails_closed_to_no_notice() {
    let dir = tempfile::tempdir().unwrap();
    let mut poller = Poller::new(
        dir.path().join("absent.sock"),
        Some(dir.path().to_path_buf()),
        nix::unistd::getuid().as_raw(),
        REMOTE_VIEW_POLL_INTERVAL_MS,
    );
    let (active, delay) = RemoteViewSource::poll(&mut poller);
    assert!(!active);
    assert!(delay >= Duration::from_millis(REMOTE_VIEW_POLL_INTERVAL_MS));
}
