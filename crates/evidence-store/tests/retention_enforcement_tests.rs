//! GitHub #528 (EVID-01): evidence retention is enforced without a new snapshot.
//!
//! - `EvidenceStore::rotate_retention_today` prunes against the current wall-clock date, so the
//!   daemon can run retention at startup and on a timer, independently of any write.
//! - A partition dated more than `FUTURE_PARTITION_TOLERANCE_DAYS` after the current date
//!   (written while the clock was stepped forward) is pruned instead of being kept until the
//!   wall clock passes that date plus the retention period.
//! - Retention runs even when evidence capture is disabled: frames written while it was
//!   enabled still expire.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions"
)]

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use soos_evidence_store::{
    format_date_from_timestamp, EvidenceConfig, EvidenceStore, MasterKey,
    FUTURE_PARTITION_TOLERANCE_DAYS,
};
use tempfile::TempDir;

fn date_offset_days(offset: i64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .cast_signed();
    format_date_from_timestamp((now + offset * 86_400).cast_unsigned())
}

fn store_with(base: &std::path::Path, key: &std::path::Path, enabled: bool) -> EvidenceStore {
    let mut config = EvidenceConfig::enabled_with_dir(base.to_path_buf(), key.to_path_buf());
    config.enabled = enabled;
    config.retention_days = 7;
    EvidenceStore::new(config, MasterKey::generate().unwrap())
}

#[test]
fn test_evid01_rotate_retention_today_prunes_expired_partitions() {
    let temp = TempDir::new().unwrap();
    let base = temp.path().join("evidence");
    let old = date_offset_days(-30);
    let today = date_offset_days(0);
    fs::create_dir_all(base.join(&old)).unwrap();
    fs::create_dir_all(base.join(&today)).unwrap();

    let store = store_with(&base, &temp.path().join("ev.key"), true);
    let report = store.rotate_retention_today().unwrap();

    assert_eq!(report.pruned_dates, vec![old.clone()]);
    assert!(!base.join(&old).exists());
    assert!(base.join(&today).exists());
}

#[test]
fn test_evid01_retention_runs_when_capture_is_disabled() {
    let temp = TempDir::new().unwrap();
    let base = temp.path().join("evidence");
    let old = date_offset_days(-9);
    fs::create_dir_all(base.join(&old)).unwrap();

    let store = store_with(&base, &temp.path().join("ev.key"), false);
    let report = store.rotate_retention_today().unwrap();

    assert_eq!(report.directories_pruned, 1);
    assert!(!base.join(&old).exists());
}

#[test]
fn test_evid01_future_partition_beyond_tolerance_is_pruned() {
    let temp = TempDir::new().unwrap();
    let base = temp.path().join("evidence");
    // Current date 2026-09-14, tolerance in days after it.
    let within = "2026-09-15";
    let beyond = "2026-10-20";
    fs::create_dir_all(base.join(within)).unwrap();
    fs::create_dir_all(base.join(beyond)).unwrap();
    const { assert!(FUTURE_PARTITION_TOLERANCE_DAYS >= 1) };

    let store = store_with(&base, &temp.path().join("ev.key"), true);
    let report = store.rotate_retention("2026-09-14").unwrap();

    assert_eq!(report.pruned_dates, vec![beyond.to_string()]);
    assert!(base.join(within).exists());
    assert!(!base.join(beyond).exists());
}
