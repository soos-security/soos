//! Contractual tests for the `PasswordSucceeded` reset of the face back-off (GitHub #507 /
//! DDEC-01, owner ruling of 2026-12-03, caveat `G202-01`).
//!
//! The terminal "password required" state ends only on a reset signal, and a reset signal
//! any peer can send is forgeable. The daemon therefore accepts it **only from a root peer**
//! (kernel `SO_PEERCRED` UID 0) and only for the UID the event names. An unprivileged peer,
//! even one naming its own UID, resets nothing: otherwise a spoofing attacker running as the
//! owner could clear the escalation that exists to stop it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use std::path::PathBuf;
use std::sync::Arc;

use soos_daemon::backoff_store::FaceBackoffStore;
use soos_daemon::config::DispatcherConfig;
use soos_daemon::dispatcher::ConnectionDispatcher;
use soos_daemon::health::HealthState;
use soos_policy::FaceBackoffConfig;
use soos_protocol::types::{Event, EventKind, CURRENT_VERSION};

const SEC: u64 = 1_000_000_000;
const OWNER: u32 = 1000;
const OTHER: u32 = 1001;

fn config() -> FaceBackoffConfig {
    FaceBackoffConfig {
        free_vetoes: 0,
        base_cooldown_ns: SEC,
        max_cooldown_ns: 8 * SEC,
        decay_ns: 100 * SEC,
        max_tracked_uids: 16,
    }
}

fn event(kind: EventKind, uid: Option<u32>) -> Event {
    Event {
        version: CURRENT_VERSION,
        kind,
        request_id: None,
        uid,
        service: "sudo".to_string(),
        timestamp_monotonic_ns: 1,
    }
}

/// A dispatcher over an in-memory store whose owner UID is already in the terminal state.
fn locked_out_fixture() -> (ConnectionDispatcher, Arc<FaceBackoffStore>) {
    let store = Arc::new(FaceBackoffStore::new_in_memory(config()).with_password_required_after(1));
    store.record_veto(OWNER, 10 * SEC);
    store.record_veto(OTHER, 10 * SEC);
    assert!(store.password_required(OWNER, 10 * SEC));
    let health = Arc::new(HealthState::new());
    let dispatcher = ConnectionDispatcher::new(
        DispatcherConfig {
            max_concurrent_connections: 8,
            connection_timeout: std::time::Duration::from_millis(500),
            enforce_active_session: false,
            logind_sessions_dir: PathBuf::from("/nonexistent"),
        },
        health,
    )
    .with_face_backoff_store(Arc::clone(&store));
    (dispatcher, store)
}

#[tokio::test]
async fn test_root_peer_password_success_resets_only_the_named_uid() {
    let (dispatcher, store) = locked_out_fixture();
    let reset = dispatcher
        .apply_password_succeeded(0, &event(EventKind::PasswordSucceeded, Some(OWNER)))
        .await;
    assert!(reset);
    assert!(!store.password_required(OWNER, 10 * SEC));
    assert!(
        store.password_required(OTHER, 10 * SEC),
        "another UID's escalation is untouched"
    );
}

#[tokio::test]
async fn test_unprivileged_peer_cannot_reset_even_its_own_uid() {
    let (dispatcher, store) = locked_out_fixture();
    let reset = dispatcher
        .apply_password_succeeded(OWNER, &event(EventKind::PasswordSucceeded, Some(OWNER)))
        .await;
    assert!(!reset);
    assert!(store.password_required(OWNER, 10 * SEC));
}

#[tokio::test]
async fn test_unprivileged_peer_cannot_reset_a_foreign_uid() {
    let (dispatcher, store) = locked_out_fixture();
    let reset = dispatcher
        .apply_password_succeeded(OTHER, &event(EventKind::PasswordSucceeded, Some(OWNER)))
        .await;
    assert!(!reset);
    assert!(store.password_required(OWNER, 10 * SEC));
}

#[tokio::test]
async fn test_root_peer_without_a_target_uid_resets_nothing() {
    let (dispatcher, store) = locked_out_fixture();
    let reset = dispatcher
        .apply_password_succeeded(0, &event(EventKind::PasswordSucceeded, None))
        .await;
    assert!(!reset);
    assert!(store.password_required(OWNER, 10 * SEC));
}

#[tokio::test]
async fn test_password_failed_event_never_resets() {
    let (dispatcher, store) = locked_out_fixture();
    let reset = dispatcher
        .apply_password_succeeded(0, &event(EventKind::PasswordFailed, Some(OWNER)))
        .await;
    assert!(!reset);
    assert!(store.password_required(OWNER, 10 * SEC));
}

#[tokio::test]
async fn test_root_peer_reset_of_an_untracked_uid_reports_nothing_to_do() {
    let (dispatcher, _store) = locked_out_fixture();
    let reset = dispatcher
        .apply_password_succeeded(0, &event(EventKind::PasswordSucceeded, Some(4242)))
        .await;
    assert!(!reset);
}
