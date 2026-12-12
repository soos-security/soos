//! `[pipeline.face_backoff] password_required_vetoes` (GitHub #507, owner ruling of
//! 2026-12-03): on by default, tunable, and never silently disabled by a `0`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite uses direct assertions"
)]

use soos_daemon::config::DaemonConfig;
use soos_policy::FaceBackoffConfig;

#[test]
fn test_default_enables_the_terminal_state_at_seven_charged_vetoes() {
    let config = DaemonConfig::default();
    assert_eq!(
        config.pipeline.face_backoff_password_required_vetoes,
        FaceBackoffConfig::DEFAULT_PASSWORD_REQUIRED_VETOES
    );
    assert_eq!(config.pipeline.face_backoff_password_required_vetoes, 7);
    assert!(config.validate().is_ok());
}

#[test]
fn test_toml_overrides_the_threshold() {
    let config = DaemonConfig::from_toml_str(
        "[pipeline]\nuse_mock_camera = true\n\n[pipeline.face_backoff]\n\
         password_required_vetoes = 12\n",
    )
    .unwrap();
    assert_eq!(config.pipeline.face_backoff_password_required_vetoes, 12);
}

#[test]
fn test_toml_zero_threshold_is_refused_not_a_silent_off() {
    let err = DaemonConfig::from_toml_str(
        "[pipeline]\nuse_mock_camera = true\n\n[pipeline.face_backoff]\n\
         password_required_vetoes = 0\n",
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("password_required_vetoes"),
        "the error names the setting: {err}"
    );
}
