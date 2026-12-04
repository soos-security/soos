//! Contractual tests for the terminal "password required" state of the escalating face
//! back-off (security review 2026-11-10, GitHub #507 / DDEC-01, owner ruling of 2026-12-03:
//! "exponential back-off ending in password required").
//!
//! After `N` *charged* spoof vetoes (vetoes beyond `free_vetoes`) the UID leaves the
//! time-bounded cool-down ladder: face stays refused with **no expiry and no decay** until an
//! explicit reset (`reset_uid`, driven by the daemon only for a root peer after a real
//! password success). Only spoof vetoes ever count (caveat `G202-01`); this type has no other
//! input. This whole file fails to compile until `with_password_required_after`,
//! `password_required` and the `bool` return of `reset_uid` exist.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use soos_policy::{BackoffDecision, FaceBackoff, FaceBackoffConfig};

const UID: u32 = 1000;
const OTHER_UID: u32 = 1001;
const SEC: u64 = 1_000_000_000;

fn config() -> FaceBackoffConfig {
    FaceBackoffConfig {
        free_vetoes: 2,
        base_cooldown_ns: SEC,
        max_cooldown_ns: 8 * SEC,
        decay_ns: 100 * SEC,
        max_tracked_uids: 4,
    }
}

/// Records `count` vetoes one second apart starting at `start_ns`; returns the next instant.
fn veto_n(backoff: &mut FaceBackoff, uid: u32, count: u32, start_ns: u64) -> u64 {
    let mut now = start_ns;
    for _ in 0..count {
        backoff.record_veto(uid, now);
        now += SEC;
    }
    now
}

#[test]
fn test_default_threshold_is_seven_charged_vetoes() {
    assert_eq!(FaceBackoffConfig::DEFAULT_PASSWORD_REQUIRED_VETOES, 7);
}

#[test]
fn test_without_the_builder_the_terminal_state_is_never_reached() {
    let mut backoff = FaceBackoff::new(config());
    let now = veto_n(&mut backoff, UID, 200, 0);
    assert!(!backoff.password_required(UID, now));
    assert!(
        matches!(backoff.check(UID, now), BackoffDecision::CoolingDown { .. }),
        "still the bounded ladder"
    );
}

#[test]
fn test_terminal_state_starts_at_the_nth_charged_veto_not_before() {
    // free 2 + threshold 3: vetoes 1..=2 free, 3..=4 charged, the 5th is the third charged.
    let mut backoff = FaceBackoff::new(config()).with_password_required_after(3);
    let now = veto_n(&mut backoff, UID, 4, 0);
    assert!(!backoff.password_required(UID, now));
    backoff.record_veto(UID, now);
    assert!(backoff.password_required(UID, now));
}

#[test]
fn test_terminal_state_refuses_forever_and_never_decays() {
    let mut backoff = FaceBackoff::new(config()).with_password_required_after(1);
    let now = veto_n(&mut backoff, UID, 3, 0);
    assert!(backoff.password_required(UID, now));
    // Far beyond decay_ns and beyond every finite cool-down.
    let much_later = now + 1_000_000 * SEC;
    assert!(backoff.password_required(UID, much_later));
    match backoff.check(UID, much_later) {
        BackoffDecision::CoolingDown { retry_after_ns, .. } => {
            assert!(retry_after_ns <= backoff.config().max_cooldown_ns);
            assert!(retry_after_ns > 0);
        }
        BackoffDecision::Allowed => panic!("the terminal state must keep refusing face"),
    }
    backoff.prune(much_later);
    assert!(backoff.password_required(UID, much_later), "prune keeps it");
}

#[test]
fn test_reset_clears_the_terminal_state_and_reports_it() {
    let mut backoff = FaceBackoff::new(config()).with_password_required_after(1);
    let now = veto_n(&mut backoff, UID, 3, 0);
    assert!(backoff.reset_uid(UID), "an entry was removed");
    assert!(!backoff.password_required(UID, now));
    assert_eq!(backoff.check(UID, now), BackoffDecision::Allowed);
    assert!(!backoff.reset_uid(UID), "nothing left to reset");
}

#[test]
fn test_reset_is_per_uid() {
    let mut backoff = FaceBackoff::new(config()).with_password_required_after(1);
    let now = veto_n(&mut backoff, UID, 3, 0);
    veto_n(&mut backoff, OTHER_UID, 3, 0);
    assert!(backoff.reset_uid(UID));
    assert!(backoff.password_required(OTHER_UID, now));
}

#[test]
fn test_reset_of_an_unknown_uid_is_a_no_op() {
    let mut backoff = FaceBackoff::new(config()).with_password_required_after(1);
    assert!(!backoff.reset_uid(4242));
}

#[test]
fn test_terminal_entry_is_never_evicted_at_capacity() {
    let mut cfg = config();
    cfg.max_tracked_uids = 1;
    let mut backoff = FaceBackoff::new(cfg).with_password_required_after(1);
    let now = veto_n(&mut backoff, UID, 3, 0);
    assert!(backoff.password_required(UID, now));
    // A veto against another UID must not walk the terminal entry out of the table.
    backoff.record_veto(OTHER_UID, now);
    assert!(backoff.password_required(UID, now));
}

#[test]
fn test_terminal_state_survives_the_codec_round_trip() {
    let mut backoff = FaceBackoff::new(config()).with_password_required_after(1);
    let now = veto_n(&mut backoff, UID, 3, 0);
    let encoded = backoff.encode_state(now);
    let (decoded, skipped) = FaceBackoff::decode_state(config(), &encoded, now + 1_000_000 * SEC);
    assert_eq!(skipped, 0);
    let decoded = decoded.with_password_required_after(1);
    assert!(
        decoded.password_required(UID, now + 1_000_000 * SEC),
        "a terminal entry is not forgotten at load time either"
    );
}

#[test]
fn test_disabling_the_threshold_drops_loaded_terminal_entries() {
    let mut backoff = FaceBackoff::new(config()).with_password_required_after(1);
    let now = veto_n(&mut backoff, UID, 3, 0);
    let encoded = backoff.encode_state(now);
    let (decoded, _) = FaceBackoff::decode_state(config(), &encoded, now);
    let decoded = decoded.with_password_required_after(0);
    assert!(!decoded.password_required(UID, now));
    assert_eq!(
        decoded.check(UID, now + 1_000_000 * SEC),
        BackoffDecision::Allowed
    );
}

#[test]
fn test_threshold_never_counts_free_vetoes() {
    // A huge free allowance means no veto is ever charged: the terminal state is unreachable.
    let mut cfg = config();
    cfg.free_vetoes = u32::MAX;
    let mut backoff = FaceBackoff::new(cfg).with_password_required_after(1);
    let now = veto_n(&mut backoff, UID, 50, 0);
    assert!(!backoff.password_required(UID, now));
    assert_eq!(backoff.check(UID, now), BackoffDecision::Allowed);
}
