//! GitHub #528 (EVID-01): `soos-daemon` enforces evidence retention without waiting for a new
//! snapshot: once at startup, on a periodic timer, and after a refused evidence write.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use soos_daemon::pipeline::{enforce_evidence_retention, EVIDENCE_RETENTION_INTERVAL};
use tempfile::TempDir;

fn src(path: &str) -> String {
    std::fs::read_to_string(format!("{}/src/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn fn_body<'a>(src: &'a str, signature: &str) -> &'a str {
    let start = src.find(signature).unwrap();
    let body = &src[start..];
    &body[..body.find("\n}\n").unwrap()]
}

#[test]
fn test_evid01_enforce_evidence_retention_prunes_expired_partition() {
    let temp = TempDir::new().unwrap();
    let base = temp.path().join("evidence");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let old = soos_evidence_store::format_date_from_timestamp(now - 40 * 86_400);
    std::fs::create_dir_all(base.join(&old)).unwrap();
    let mut config =
        soos_evidence_store::EvidenceConfig::enabled_with_dir(base.clone(), temp.path().join("k"));
    config.enabled = false;
    let store = soos_evidence_store::EvidenceStore::new(
        config,
        soos_evidence_store::MasterKey::generate().unwrap(),
    );

    enforce_evidence_retention(&store);

    assert!(!base.join(&old).exists());
}

#[test]
fn test_evid01_retention_interval_is_bounded() {
    assert!(EVIDENCE_RETENTION_INTERVAL >= Duration::from_secs(60));
    assert!(EVIDENCE_RETENTION_INTERVAL <= Duration::from_secs(6 * 3600));
}

#[test]
fn test_evid01_initialize_pipeline_enforces_retention_at_startup() {
    let pipeline = src("pipeline.rs");
    let body = fn_body(&pipeline, "pub fn initialize_pipeline(");
    let call = body
        .find("enforce_evidence_retention(")
        .expect("initialize_pipeline must enforce evidence retention at startup");
    assert!(call > body.find("EvidenceStore::new(").unwrap());
}

#[test]
fn test_evid01_daemon_runs_periodic_retention() {
    let main = src("main.rs");
    assert!(
        main.contains("EVIDENCE_RETENTION_INTERVAL"),
        "main.rs must schedule a periodic evidence retention task"
    );
    assert!(main.contains("enforce_evidence_retention("));
}

#[test]
fn test_evid01_refused_write_still_rotates() {
    let dispatcher = src("dispatcher.rs");
    let body = fn_body(&dispatcher, "fn store_evidence_capture(");
    let err_branch = &body[body.find("Err(err) =>").unwrap()..];
    assert!(
        err_branch.contains("enforce_evidence_retention(")
            || err_branch.contains("rotate_retention_today("),
        "a refused evidence write must still run retention"
    );
}
