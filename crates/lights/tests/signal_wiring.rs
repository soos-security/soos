//! The real `signal-hook` wiring of `soos-lights` (GitHub #743 part 3, architect spec
//! `AI/architect_spec_intruder_alarm.md` §3.2 step 5, Revision 9 finding 7; test contract
//! §3.11 test 9; matrix ITA40), in its own test binary with one test: it raises SIGTERM at
//! itself, so no process-wide handler affects the parallel tests of the other binaries.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use common::fake_server::FakeServer;
use common::fixtures;
use soos_lights::lifecycle::{install_signal_flag, run};
use soos_lights::{Clock, Log, SystemClock};

/// ITA40 (test 9): SIGTERM raises the stop flag and the loop returns 0.
#[test]
fn test_ita40_sigterm_raises_stop_flag_and_run_returns_zero() {
    let server = FakeServer::start(vec![fixtures::wooting()]);
    let dir = common::runtime_dir();
    let opts = common::options(&server, &dir);
    let stop = Arc::new(AtomicBool::new(false));
    install_signal_flag(&stop).unwrap();
    let flag = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let log: Arc<dyn Log> = Arc::new(common::RecLog::default());
        run(&opts, clock, flag, log)
    });
    thread::sleep(Duration::from_millis(300));
    assert!(!stop.load(Ordering::SeqCst));
    signal_hook::low_level::raise(signal_hook::consts::SIGTERM).unwrap();
    assert!(stop.load(Ordering::SeqCst), "SIGTERM raised the flag");
    let started = Instant::now();
    while !handle.is_finished() {
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "run returns after SIGTERM"
        );
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(handle.join().unwrap(), 0);
}
