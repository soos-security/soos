//! Contract tests for the `[auth] elevation` table (security review 2026-11-10, DIPC-04 /
//! GitHub #512): default is `"allow"` (today's behaviour, owner decision pending), `"deny"`
//! opts in, any other value is a hard config error at load time, never a silent default.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use soos_daemon::config::{DaemonConfig, ElevationPolicy, DEFAULT_ELEVATION_POLICY};
use soos_daemon::error::DaemonError;

fn assert_toml_rejected(toml: &str, expected_setting: &str) {
    match DaemonConfig::from_toml_str(toml) {
        Err(DaemonError::Config(msg)) => assert!(
            msg.contains(expected_setting),
            "error for `{toml}` must name `{expected_setting}`: {msg}"
        ),
        Err(other) => panic!("`{toml}` must yield DaemonError::Config, got {other:?}"),
        Ok(_) => panic!("`{toml}` must be refused, but was accepted"),
    }
}

fn accepted(toml: &str) -> DaemonConfig {
    DaemonConfig::from_toml_str(toml)
        .unwrap_or_else(|e| panic!("`{toml}` must be accepted, got {e:?}"))
}

/// The shipped default equals the owner's recorded decision (ADR 2026-09-30): face is not
/// scoped away from `sudo` until the owner rules otherwise.
#[test]
fn test_dipc04_default_is_allow() {
    assert_eq!(DEFAULT_ELEVATION_POLICY, ElevationPolicy::Allow);
    let config = DaemonConfig::default();
    assert_eq!(config.auth.elevation, ElevationPolicy::Allow);
}

/// An absent file, an empty file and an empty `[auth]` table all give the default.
#[test]
fn test_dipc04_absent_or_empty_gives_the_default() {
    for toml in ["", "[auth]\n"] {
        let config = accepted(toml);
        assert_eq!(config.auth.elevation, ElevationPolicy::Allow, "`{toml}`");
    }
}

/// `"deny"` opts in, ASCII case-insensitively.
#[test]
fn test_dipc04_deny_is_accepted_case_insensitively() {
    for raw in ["deny", "Deny", "DENY", "DeNy"] {
        let toml = format!("[auth]\nelevation = \"{raw}\"\n");
        let config = accepted(&toml);
        assert_eq!(config.auth.elevation, ElevationPolicy::Deny, "`{toml}`");
    }
}

/// `"allow"` is accepted case-insensitively too (an explicit no-op).
#[test]
fn test_dipc04_allow_is_accepted_case_insensitively() {
    for raw in ["allow", "Allow", "ALLOW"] {
        let toml = format!("[auth]\nelevation = \"{raw}\"\n");
        let config = accepted(&toml);
        assert_eq!(config.auth.elevation, ElevationPolicy::Allow, "`{toml}`");
    }
}

/// Any other value is a hard config error, never a silent fallback to either policy.
#[test]
fn test_dipc04_unknown_value_is_a_hard_error() {
    for raw in ["", "maybe", "Deny ", " deny", "disable", "0", "1"] {
        let toml = format!("[auth]\nelevation = \"{raw}\"\n");
        assert_toml_rejected(&toml, "[auth] elevation");
    }
}
