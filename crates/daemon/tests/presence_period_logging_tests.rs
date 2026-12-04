//! Log contract of the per-lock-period summary (GitHub #515 / DPRS-01, owner ruling of
//! 2026-12-03): counts only, one summary at the cap, no per-veto info line.
//!
//! Kept in its own test binary: the log subscriber is thread-local, so these tests run on a
//! `current_thread` runtime and must not share a process with tests that exercise the same
//! `tracing` callsites without a subscriber.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

mod common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use common::{
    build_worker, capture_logs, fast_presence_config, locked_session, PipelineOptions,
    ScriptedAccountGuard, MS_NS,
};
use soos_daemon::backoff_store::FaceBackoffStore;
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::period::PRESENCE_MAX_SPOOF_VETOES_PER_LOCK;
use soos_inference_ort::{AttackType, PadResult};
use soos_policy::FaceBackoffConfig;

const UID: u32 = 1000;

fn advance(offset: &AtomicU64, ms: u64) {
    offset.fetch_add(ms * MS_NS, Ordering::SeqCst);
}

#[tokio::test]
async fn test_worker_summary_carries_counts_and_no_biometric_value() {
    test_clock!(OFFSET, clock);
    let mut fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.parts
        .pad
        .set_result(PadResult::spoof(0.99, AttackType::ScreenReplay));
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    fx.worker = fx
        .worker
        .with_face_backoff_store(Arc::new(FaceBackoffStore::new_in_memory(
            FaceBackoffConfig {
                free_vetoes: u32::MAX,
                ..FaceBackoffConfig::default()
            },
        )));
    let (logs, _guard) = capture_logs();
    let _ = fx.worker.tick().await;
    for _ in 0..PRESENCE_MAX_SPOOF_VETOES_PER_LOCK {
        advance(&OFFSET, 1000);
        let _ = fx.worker.tick().await;
    }
    let contents = logs.contents();
    let summaries: Vec<&str> = contents
        .lines()
        .filter(|line| line.contains("Presence lock period summary"))
        .collect();
    assert_eq!(summaries.len(), 1, "one summary at the cap: {contents}");
    let line = summaries[0];
    assert!(
        line.contains(" WARN "),
        "a veto summary is a warning: {line}"
    );
    assert!(line.contains("spoof_vetoes=5"), "{line}");
    assert!(line.contains("no_matches=0"), "{line}");
    assert!(line.contains("capped=true"), "{line}");
    for forbidden in ["score=", "embedding=", "template=", "frame=", "alice"] {
        assert!(!line.contains(forbidden), "no `{forbidden}` in {line}");
    }
    // No per-veto info line (the one existing per-period warn stays).
    let veto_warns = contents
        .lines()
        .filter(|line| line.contains("vetoed by presentation attack detection"))
        .count();
    assert_eq!(
        veto_warns, 1,
        "the per-period warn is unchanged: {contents}"
    );
}
