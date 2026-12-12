//! Configuration errors of `soos-admission` (GitHub #671, PR 5 of the split of the daemon;
//! matrix SPL15).
//!
//! `PeerLimitsConfig::validate` returned `DaemonError::Config(message)` before the move; it now
//! returns `AdmissionConfigError(message)`, which the daemon maps back to
//! `DaemonError::Config(message)`. These tests pin each message byte for byte, so the daemon's
//! configuration errors cannot drift through the move.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::time::Duration;

use soos_admission::limits::PeerLimitsConfig;
use soos_admission::AdmissionConfigError;

#[test]
fn test_spl15_admission_config_error_displays_its_message_alone() {
    let error = AdmissionConfigError("[peer_limits] event_window_ms must be at least 1".into());
    assert_eq!(
        error.to_string(),
        "[peer_limits] event_window_ms must be at least 1"
    );
    assert_eq!(error.0, "[peer_limits] event_window_ms must be at least 1");
}

#[test]
fn test_spl15_peer_limits_validate_messages_are_unchanged() {
    let base = PeerLimitsConfig::default();
    let cases: [(PeerLimitsConfig, usize, &str); 6] = [
        (
            base.clone(),
            0,
            "[dispatcher] max_concurrent_connections must be at least 1",
        ),
        (
            PeerLimitsConfig {
                reserved_root_connections: 8,
                ..base.clone()
            },
            8,
            "[peer_limits] reserved_root_connections (8) must be lower than [dispatcher] \
             max_concurrent_connections (8)",
        ),
        (
            PeerLimitsConfig {
                max_connections_per_uid: 0,
                ..base.clone()
            },
            8,
            "[peer_limits] max_connections_per_uid must be at least 1",
        ),
        (
            PeerLimitsConfig {
                max_requests_per_connection: 0,
                ..base.clone()
            },
            8,
            "[peer_limits] max_requests_per_connection must be at least 1",
        ),
        (
            PeerLimitsConfig {
                max_connection_lifetime: Duration::ZERO,
                ..base.clone()
            },
            8,
            "[peer_limits] max_connection_lifetime_ms must be at least 1",
        ),
        (
            PeerLimitsConfig {
                event_window: Duration::ZERO,
                ..base.clone()
            },
            8,
            "[peer_limits] event_window_ms must be at least 1",
        ),
    ];
    for (config, capacity, expected) in cases {
        let error = config
            .validate(capacity)
            .expect_err("an unsafe value is rejected");
        assert_eq!(error, AdmissionConfigError(expected.to_string()));
        assert_eq!(error.to_string(), expected);
    }
    base.validate(8).expect("the defaults are valid");
}
