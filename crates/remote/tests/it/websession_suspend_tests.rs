//! GitHub #610 (RUNL-04): web-session idle and absolute lifetimes count suspend time.
//!
//! The store compares `Instant` values; the server feeds it `suspend_aware_now()`, which adds
//! the time spent in suspend (`CLOCK_BOOTTIME - CLOCK_MONOTONIC`) to the monotonic clock.
//! `suspend_adjusted` is the pure form used to test it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::time::Duration;

use soos_remote::websession::{
    session_token_hash, suspend_adjusted, suspend_aware_now, Touch, WebSessionStore,
};
use soos_remote::{SESSION_COOKIE_NAME, SESSION_TOKEN_BYTES, WEB_SESSION_IDLE_MS};
use tokio::time::Instant;

fn hash_of(cookie_value: &str) -> [u8; 32] {
    let header = format!("{SESSION_COOKIE_NAME}={cookie_value}");
    session_token_hash(&[("cookie", header.as_bytes())]).unwrap()
}

#[test]
fn test_runl04_suspend_counts_toward_idle_lifetime() {
    let t0 = Instant::now();
    let mut store = WebSessionStore::new();
    // Created at boot = mono = 1000 s (no suspend yet).
    let created = suspend_adjusted(t0, 1_000_000, 1_000_000);
    let issued = store
        .create(created, [7u8; SESSION_TOKEN_BYTES], [9u8; 32])
        .unwrap();
    let hash = hash_of(&issued.set_cookie_value());

    // One awake second later, but the machine slept for an hour in between.
    let awake = t0 + Duration::from_secs(1);
    let later = suspend_adjusted(awake, 1_000_000 + 3_601_000, 1_001_000);
    assert!(later.duration_since(created) > Duration::from_millis(WEB_SESSION_IDLE_MS));
    assert!(
        store.validate(later, &hash, Touch::Refresh).is_none(),
        "session outlived the idle limit"
    );
}

#[test]
fn test_runl04_no_suspend_keeps_session_alive() {
    let t0 = Instant::now();
    let mut store = WebSessionStore::new();
    let created = suspend_adjusted(t0, 5_000, 5_000);
    let issued = store
        .create(created, [3u8; SESSION_TOKEN_BYTES], [4u8; 32])
        .unwrap();
    let hash = hash_of(&issued.set_cookie_value());
    let later = suspend_adjusted(t0 + Duration::from_secs(60), 65_000, 65_000);
    assert!(store.validate(later, &hash, Touch::Refresh).is_some());
}

#[test]
fn test_runl04_clock_skew_never_moves_backwards() {
    let t0 = Instant::now();
    // A boot clock reading below the monotonic one (impossible, or a failed read) adds nothing.
    assert_eq!(suspend_adjusted(t0, 10, 500), t0);
    assert!(suspend_aware_now() >= Instant::now() - Duration::from_millis(1));
}

#[test]
fn test_runl04_server_uses_the_suspend_aware_clock() {
    let src =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/server.rs")).unwrap();
    assert!(!src.contains(".validate(Instant::now()"));
    assert!(!src.contains(".create(Instant::now()"));
    assert!(src.matches("suspend_aware_now()").count() >= 2);
}

#[test]
fn test_runl04_suspend_aware_clock_never_goes_backwards() {
    let mut previous = suspend_aware_now();
    for _ in 0..1000 {
        let next = suspend_aware_now();
        assert!(next >= previous);
        previous = next;
    }
}
