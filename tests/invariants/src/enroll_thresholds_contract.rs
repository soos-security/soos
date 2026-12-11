//! `soos-enroll` applies the `daemon.toml` thresholds (GitHub #525, ENRL-02; owner decision of
//! 2026-12-10; ADR 2026-12-11 "CLI Enrollment and Verification Apply the Daemon Thresholds";
//! matrix ETH21-ETH23):
//!
//! - the `[pipeline.thresholds]` parser lives in `soos-policy`, parses a string and does no I/O;
//! - `soos-daemon` and `soos-enroll` both go through it (no second parser);
//! - the decision and the operator documentation are recorded.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Source without `//` comment lines and without the `#[cfg(test)]` tail.
fn production(rel: &str) -> String {
    let src = read(rel);
    let src = src.split("#[cfg(test)]").next().unwrap_or_default();
    src.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// ETH21: one pure parser in `soos-policy`.
#[test]
fn test_eth_policy_owns_the_threshold_parser() {
    let parser = production("crates/policy/src/threshold_file.rs");
    assert!(parser.contains("pub struct ThresholdConfigFile"));
    assert!(parser.contains("pub fn pipeline_thresholds_from_toml("));
    assert!(parser.contains("build_with_security_floor()"));
    for io in ["std::fs", "std::io", "std::net", "File::", "read_to_string"] {
        assert!(
            !parser.contains(io),
            "the soos-policy threshold parser does no I/O ({io})"
        );
    }
    let lib = read("crates/policy/src/lib.rs");
    assert!(lib.contains("pub mod threshold_file;"));
}

/// ETH22: the daemon and the CLI use the shared parser; the CLI never builds a default
/// pipeline configuration and never parses TOML itself.
#[test]
fn test_eth_daemon_and_cli_share_the_parser() {
    let daemon = production("crates/daemon/src/config.rs");
    assert!(daemon.contains("soos_policy::ThresholdConfigFile"));
    assert!(daemon.contains(".apply_with_security_floor("));

    let manifest = read("crates/enrollment-cli/Cargo.toml");
    assert!(
        manifest
            .lines()
            .any(|l| l.trim() == "soos-policy = { workspace = true }"),
        "soos-enrollment-cli depends on soos-policy"
    );
    let thresholds = production("crates/enrollment-cli/src/thresholds.rs");
    assert!(thresholds.contains("soos_policy::pipeline_thresholds_from_toml("));
    let service = production("crates/enrollment-cli/src/service.rs");
    assert!(
        !service.contains("VisionPipelineConfig::default()"),
        "service.rs builds every pipeline from the applied thresholds"
    );
    assert!(service.contains("enrollment_pipeline_config("));
    for rel in [
        "crates/enrollment-cli/src/thresholds.rs",
        "crates/enrollment-cli/src/service.rs",
    ] {
        let code = production(rel);
        for parser in ["toml::from_str", "toml::Value", "toml::Table"] {
            assert!(!code.contains(parser), "{rel} must not parse TOML itself");
        }
    }
}

/// ETH23: the decision and the operator documentation are recorded.
#[test]
fn test_eth_decision_and_docs_are_recorded() {
    let decisions = read("AI/DECISIONS.md");
    assert!(decisions.contains("CLI Enrollment and Verification Apply the Daemon Thresholds"));
    let daemon_doc = read("Docs/DAEMON.md");
    assert!(
        daemon_doc.contains("soos-enroll") && daemon_doc.contains("GitHub #525"),
        "Docs/DAEMON.md says soos-enroll applies [pipeline.thresholds]"
    );
    let cli_doc = read("Docs/ENROLLMENT_CLI.md");
    assert!(cli_doc.contains("[pipeline.thresholds]"));
    assert!(cli_doc.contains("Threshold source"));
    let policy_doc = read("Docs/POLICY_CRATE.md");
    assert!(policy_doc.contains("pipeline_thresholds_from_toml"));
}
