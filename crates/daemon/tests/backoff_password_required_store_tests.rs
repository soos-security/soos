//! Contractual tests for the terminal "password required" state of the persisted face
//! back-off store (GitHub #507 / DDEC-01, owner ruling of 2026-12-03).
//!
//! The terminal state must survive a daemon restart (a restart used to clear the whole
//! budget), and a reset must be persisted too; a reset of an untracked UID must not write.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use soos_daemon::backoff_store::{FaceBackoffStore, FACE_BACKOFF_FILE_NAME};
use soos_policy::{BackoffDecision, FaceBackoffConfig};
use tempfile::TempDir;

const SEC: u64 = 1_000_000_000;
const UID: u32 = 1000;

fn config() -> FaceBackoffConfig {
    FaceBackoffConfig {
        free_vetoes: 0,
        base_cooldown_ns: SEC,
        max_cooldown_ns: 8 * SEC,
        decay_ns: 100 * SEC,
        max_tracked_uids: 16,
    }
}

#[test]
fn test_terminal_state_survives_a_restart_and_never_decays() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().join("state");
    let store = FaceBackoffStore::open(&dir, config(), 0).with_password_required_after(2);
    store.record_veto(UID, 10 * SEC);
    assert!(!store.password_required(UID, 10 * SEC));
    store.record_veto(UID, 11 * SEC);
    assert!(store.password_required(UID, 11 * SEC));

    let much_later = 1_000_000 * SEC;
    let reopened =
        FaceBackoffStore::open(&dir, config(), much_later).with_password_required_after(2);
    assert!(
        reopened.password_required(UID, much_later),
        "the terminal state must outlive a restart and the decay window"
    );
    assert!(matches!(
        reopened.check(UID, much_later),
        BackoffDecision::CoolingDown { .. }
    ));
}

#[test]
fn test_reset_clears_and_persists() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().join("state");
    let store = FaceBackoffStore::open(&dir, config(), 0).with_password_required_after(1);
    store.record_veto(UID, SEC);
    assert!(store.password_required(UID, SEC));

    assert!(store.reset(UID, 2 * SEC), "an entry existed");
    assert!(!store.password_required(UID, 2 * SEC));
    assert_eq!(store.check(UID, 2 * SEC), BackoffDecision::Allowed);

    let reopened = FaceBackoffStore::open(&dir, config(), 3 * SEC).with_password_required_after(1);
    assert_eq!(
        reopened.check(UID, 3 * SEC),
        BackoffDecision::Allowed,
        "the reset must be on disk, not only in memory"
    );
}

#[test]
fn test_reset_of_an_untracked_uid_writes_nothing() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().join("state");
    let store = FaceBackoffStore::open(&dir, config(), 0).with_password_required_after(1);
    assert!(!store.reset(UID, SEC));
    assert!(
        !dir.join(FACE_BACKOFF_FILE_NAME).exists(),
        "a routine password success must cost no disk write"
    );
}

#[test]
fn test_disabling_the_threshold_releases_a_persisted_terminal_state() {
    let temp = TempDir::new().unwrap();
    let dir = temp.path().join("state");
    let store = FaceBackoffStore::open(&dir, config(), 0).with_password_required_after(1);
    store.record_veto(UID, SEC);
    assert!(store.password_required(UID, SEC));

    let reopened = FaceBackoffStore::open(&dir, config(), 2 * SEC).with_password_required_after(0);
    assert!(!reopened.password_required(UID, 2 * SEC));
}
