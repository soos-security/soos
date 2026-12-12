//! Contract tests for the `[auth] elevation` table (security review 2026-11-10, DIPC-04 /
//! GitHub #512): the default is `"deny"` (owner ruling, ADR 2026-12-03: privilege-granting
//! services are opt-in), `"allow"` opts in, any other value is a hard config error at load
//! time, never a silent default.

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

/// The shipped default is the owner's ruling (ADR 2026-12-03): face is scoped away from
/// `sudo`, `su`, `runuser` and `polkit-1` until the owner opts in. The constant, the enum's
/// own default and the config default must all agree.
#[test]
fn test_dipc04_default_is_deny() {
    assert_eq!(DEFAULT_ELEVATION_POLICY, ElevationPolicy::Deny);
    assert_eq!(ElevationPolicy::default(), DEFAULT_ELEVATION_POLICY);
    let config = DaemonConfig::default();
    assert_eq!(config.auth.elevation, ElevationPolicy::Deny);
}

/// An absent file, an empty file and an empty `[auth]` table all give the default.
#[test]
fn test_dipc04_absent_or_empty_gives_the_default() {
    for toml in ["", "[auth]\n"] {
        let config = accepted(toml);
        assert_eq!(config.auth.elevation, ElevationPolicy::Deny, "`{toml}`");
    }
}

/// `"deny"` is accepted ASCII case-insensitively (an explicit no-op: it is the default).
#[test]
fn test_dipc04_deny_is_accepted_case_insensitively() {
    for raw in ["deny", "Deny", "DENY", "DeNy"] {
        let toml = format!("[auth]\nelevation = \"{raw}\"\n");
        let config = accepted(&toml);
        assert_eq!(config.auth.elevation, ElevationPolicy::Deny, "`{toml}`");
    }
}

/// `"allow"` is the opt-in, accepted ASCII case-insensitively.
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
