//! GitHub #522 (DRUN-04) and #523 (DRUN-05): `daemon.toml` guard rails.
//!
//! - An unknown key or table (a misspelt opt-out such as `[presence] enable = false`) is
//!   reported as a warning naming the key path, never its value; the file still loads.
//! - A rate limit far above the default rate, or a `max_tracked_uids` small enough for LRU
//!   eviction to reset an active target, is reported as a warning.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_daemon::config::{
    DaemonConfig, MAX_RATE_LIMIT_ATTEMPTS_PER_MINUTE, MIN_RATE_LIMIT_TRACKED_UIDS,
};

fn warnings(toml: &str) -> Vec<String> {
    DaemonConfig::from_toml_str(toml).unwrap().warnings
}

fn has(warnings: &[String], needle: &str) -> bool {
    warnings.iter().any(|w| w.contains(needle))
}

#[test]
fn test_drun04_misspelt_presence_key_is_reported() {
    let w = warnings("[presence]\nenable = false\n");
    assert!(has(&w, "presence.enable"), "{w:?}");
    assert!(
        !w.iter().any(|x| x.contains("false")),
        "the value must never be echoed"
    );
}

#[test]
fn test_drun04_unknown_tables_are_reported() {
    let w = warnings("[pressence]\nenabled = false\n[Presence]\nenabled = false\n");
    assert!(has(&w, "pressence"), "{w:?}");
    assert!(has(&w, "Presence"), "{w:?}");
}

#[test]
fn test_drun04_nested_unknown_keys_are_reported() {
    let w = warnings(
        "[pipeline.evidence]\nenable = true\n[pipeline.thresholds]\nmatch = 0.9\n[pipeline]\nmodel_dir = \"/x\"\n",
    );
    assert!(has(&w, "pipeline.evidence.enable"), "{w:?}");
    assert!(has(&w, "pipeline.thresholds.match"), "{w:?}");
    assert!(has(&w, "pipeline.model_dir"), "{w:?}");
}

#[test]
fn test_drun04_known_keys_raise_no_unknown_key_warning() {
    let toml = r#"
log_level = "info"
[socket]
enforce_root_owner = true
[dispatcher]
enforce_active_session = true
[pipeline]
warmup_frames = 3
inference_intra_threads = 1
[pipeline.evidence]
enabled = false
retention_days = 7
[pipeline.thresholds]
match_threshold = 0.6
[pipeline.rate_limit]
max_attempts = 40
window_duration_secs = 60
max_tracked_uids = 1024
[pipeline.face_backoff]
free_vetoes = 3
[preview]
enabled = false
[peer_limits]
max_connections_per_uid = 4
[presence]
enabled = false
[auth]
elevation = "allow"
"#;
    let w = warnings(toml);
    assert!(!has(&w, "not recognized"), "{w:?}");
}

#[test]
fn test_drun04_setup_fixture_has_no_unknown_keys() {
    let fixture = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/setup/daemon.toml"
    ))
    .unwrap();
    assert!(!has(&warnings(&fixture), "not recognized"));
}

#[test]
fn test_drun05_excessive_rate_limit_is_reported() {
    let w =
        warnings("[pipeline.rate_limit]\nmax_attempts = 4294967295\nwindow_duration_secs = 1\n");
    assert!(has(&w, "[pipeline.rate_limit] max_attempts"), "{w:?}");
    // Exactly at the ceiling: no warning.
    let at = format!(
        "[pipeline.rate_limit]\nmax_attempts = {MAX_RATE_LIMIT_ATTEMPTS_PER_MINUTE}\nwindow_duration_secs = 60\n"
    );
    assert!(!has(&warnings(&at), "[pipeline.rate_limit] max_attempts"));
}

#[test]
fn test_drun05_small_tracked_uids_is_reported() {
    let w = warnings("[pipeline.rate_limit]\nmax_tracked_uids = 1\n");
    assert!(has(&w, "[pipeline.rate_limit] max_tracked_uids"), "{w:?}");
    let ok = format!("[pipeline.rate_limit]\nmax_tracked_uids = {MIN_RATE_LIMIT_TRACKED_UIDS}\n");
    assert!(!has(&warnings(&ok), "max_tracked_uids"));
}

#[test]
fn test_drun05_defaults_raise_no_rate_limit_warning() {
    let w = warnings("");
    assert!(!has(&w, "[pipeline.rate_limit]"), "{w:?}");
}
