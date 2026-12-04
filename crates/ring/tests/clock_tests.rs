//! The clock seam (spec section 3.5, finding 3): `SystemClock` and the virtual `ManualClock`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use soos_ring::{Clock, ClockTime, ManualClock, Signal, SystemClock};

#[test]
fn test_rng_manual_clock_starts_at_zero_and_moves_only_on_advance() {
    let clock = ManualClock::new();
    assert_eq!(clock.now(), ClockTime(Duration::ZERO));
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(
        clock.now(),
        ClockTime(Duration::ZERO),
        "real time must not move a virtual clock"
    );
    clock.advance(Duration::from_secs(5));
    assert_eq!(clock.now(), ClockTime(Duration::from_secs(5)));
    clock.advance(Duration::from_millis(250));
    assert_eq!(clock.now(), ClockTime(Duration::from_millis(5250)));
}

#[test]
fn test_rng_manual_clock_wait_returns_false_once_virtual_time_passed() {
    let clock = ManualClock::new();
    let waiter = {
        let clock = Arc::clone(&clock);
        std::thread::spawn(move || clock.wait_signal(&Signal::default(), Duration::from_secs(10)))
    };
    // Keep advancing until the waiter finishes, however late it was scheduled: its target is
    // fixed when it first runs, so a fixed number of advances could miss it. The real-time
    // ceiling turns a hang into a failure.
    let start = Instant::now();
    while !waiter.is_finished() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the waiter never observed the virtual time"
        );
        clock.advance(Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        !waiter.join().unwrap(),
        "the timeout elapsed on the virtual clock"
    );
}

#[test]
fn test_rng_system_clock_is_monotonic_and_really_waits() {
    let clock = SystemClock;
    let a = clock.now();
    std::thread::sleep(Duration::from_millis(20));
    let b = clock.now();
    assert!(
        b >= ClockTime(a.0 + Duration::from_millis(20)),
        "{a:?} then {b:?}"
    );
    let t = Instant::now();
    assert!(!clock.wait_signal(&Signal::default(), Duration::from_millis(30)));
    assert!(
        t.elapsed() >= Duration::from_millis(30),
        "wait_signal must wait the timeout"
    );
}
