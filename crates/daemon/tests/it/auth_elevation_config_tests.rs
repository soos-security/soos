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

// GitHub #927: `[auth] extra_face_services`.

const EXTRA_KEY: &str = "[auth] extra_face_services";

#[test]
fn test_efs9_extra_face_services_default_to_none() {
    for toml in ["", "[auth]\n", "[auth]\nextra_face_services = []\n"] {
        assert!(accepted(toml).auth.extra_face_services.is_empty(), "{toml}");
    }
}

/// The key is applied, known to the unknown-key check, and leaves the default policy alone.
#[test]
fn test_efs9_extra_face_services_are_read() {
    let config = accepted("[auth]\nextra_face_services = [\"mylock\", \"other.lock\"]\n");
    assert_eq!(config.auth.extra_face_services, ["mylock", "other.lock"]);
    assert_eq!(config.auth.elevation, ElevationPolicy::Deny);
    assert!(config.warnings.is_empty(), "{:?}", config.warnings);
}

/// A privilege tool, one of its aliases or a malformed name refuses the whole file, and the
/// error never repeats the value.
#[test]
fn test_efs9_privilege_tools_and_malformed_names_are_a_hard_error() {
    for name in [
        "sudo",
        "sudo-i",
        "su",
        "su-l",
        "runuser",
        "runuser-l",
        "polkit-1",
        "doas",
        "please",
        "",
        ".hidden",
        "../sudo",
        "my lock",
        "my\\nlock",
    ] {
        let toml = format!("[auth]\nextra_face_services = [\"mylock\", \"{name}\"]\n");
        assert_toml_rejected(&toml, EXTRA_KEY);
    }
    let long = "a".repeat(65);
    assert_toml_rejected(
        &format!("[auth]\nextra_face_services = [\"{long}\"]\n"),
        EXTRA_KEY,
    );
    let Err(err) = DaemonConfig::from_toml_str("[auth]\nextra_face_services = [\"zz/zz\"]\n")
    else {
        panic!("must be refused");
    };
    assert!(!err.to_string().contains("zz/zz"), "{err}");
}

#[test]
fn test_efs9_extra_face_services_are_bounded() {
    let list = |n: usize| {
        let names: Vec<String> = (0..n).map(|i| format!("\"lock{i}\"")).collect();
        format!("[auth]\nextra_face_services = [{}]\n", names.join(", "))
    };
    assert_eq!(accepted(&list(16)).auth.extra_face_services.len(), 16);
    assert_toml_rejected(&list(17), EXTRA_KEY);
}

#[test]
fn test_efs9_wrong_type_is_refused() {
    for value in ["\"mylock\"", "[1]", "true"] {
        let toml = format!("[auth]\nextra_face_services = {value}\n");
        assert!(DaemonConfig::from_toml_str(&toml).is_err(), "{toml}");
    }
}
