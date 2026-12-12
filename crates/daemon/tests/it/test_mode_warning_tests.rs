//! GitHub #540 (G303-01): a daemon configured with the simulated camera says so with a
//! startup warning, and one with the local-session policy disabled (only accepted together
//! with it) reports it as a configuration warning (startup and `--check-config`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_daemon::config::DaemonConfig;

fn warnings(toml: &str) -> Vec<String> {
    DaemonConfig::from_toml_str(toml).unwrap().warnings
}

#[test]
fn test_g30301_mock_camera_is_reported_at_startup() {
    let src =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/pipeline.rs")).unwrap();
    assert!(
        src.contains("tracing::warn!(\n            \"[pipeline] use_mock_camera = true"),
        "the mock camera must be announced with a startup warning"
    );
}

#[test]
fn test_g30301_disabled_session_policy_is_reported() {
    let w = warnings(
        "[pipeline]\nuse_mock_camera = true\n[dispatcher]\nenforce_active_session = false\n",
    );
    assert!(
        w.iter()
            .any(|x| x.contains("[dispatcher] enforce_active_session = false")),
        "{w:?}"
    );
}

#[test]
fn test_g30301_production_defaults_raise_no_test_mode_warning() {
    let w = warnings("");
    assert!(!w
        .iter()
        .any(|x| x.contains("use_mock_camera") || x.contains("enforce_active_session")));
}
