//! Contractual tests for the per-lock-period cap and summary of the non-unlocking presence
//! scans (security review 2026-11-10, GitHub #515 / DPRS-01, owner ruling of 2026-12-03).
//!
//! The ruling takes the review's "better, lower-risk fix", both parts:
//! 1. stop presence for the rest of the lock period after N `SpoofVetoed` (password required),
//!    which also bounds the PAD trial count;
//! 2. a rate-limited per-period summary with the counts of `SpoofVetoed` and `NoMatch`: no
//!    embedding, no frame, no per-veto log line, no sealed evidence.
//!
//! Caveat `G202-01`: only `SpoofVetoed` counts toward the cap, never a `NoMatch`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite uses direct assertions"
)]

use crate::common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use common::{
    build_worker, fast_presence_config, locked_session, sid, Enrollment, PipelineOptions,
    ScriptedAccountGuard, MS_NS,
};
use soos_daemon::backoff_store::FaceBackoffStore;
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::period::{
    Outcome, PeriodLedger, PRESENCE_MAX_SPOOF_VETOES_PER_LOCK, PRESENCE_SUMMARY_INTERVAL_MS,
};
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome, SkipReason};
use soos_inference_ort::{AttackType, PadResult};
use soos_policy::FaceBackoffConfig;

const UID: u32 = 1000;
const SEC_NS: u64 = 1_000_000_000;

fn advance(offset: &AtomicU64, ms: u64) {
    offset.fetch_add(ms * MS_NS, Ordering::SeqCst);
}

// ---------------------------------------------------------------------------------------
// Pure ledger
// ---------------------------------------------------------------------------------------

#[test]
fn test_default_cap_and_interval_constants() {
    assert_eq!(PRESENCE_MAX_SPOOF_VETOES_PER_LOCK, 5);
    assert_eq!(PRESENCE_SUMMARY_INTERVAL_MS, 300_000);
}

#[test]
fn test_cap_is_reached_by_spoof_vetoes_only() {
    let mut ledger = PeriodLedger::new(3, 1000 * SEC_NS);
    let id = sid("2");
    for i in 0..100 {
        ledger.record(&id, 1, UID, Outcome::NoMatch, i);
    }
    assert!(
        !ledger.is_capped(&id, 1),
        "a hundred non-matches never cap (caveat G202-01)"
    );
    ledger.record(&id, 1, UID, Outcome::SpoofVetoed, 200);
    ledger.record(&id, 1, UID, Outcome::SpoofVetoed, 201);
    assert!(!ledger.is_capped(&id, 1));
    ledger.record(&id, 1, UID, Outcome::SpoofVetoed, 202);
    assert!(ledger.is_capped(&id, 1));
}

#[test]
fn test_cap_is_per_lock_period() {
    let mut ledger = PeriodLedger::new(1, 1000 * SEC_NS);
    let id = sid("2");
    ledger.record(&id, 1, UID, Outcome::SpoofVetoed, 0);
    assert!(ledger.is_capped(&id, 1));
    assert!(!ledger.is_capped(&id, 2), "a new lock epoch starts clean");
    assert!(
        !ledger.is_capped(&sid("3"), 1),
        "another session starts clean"
    );
}

#[test]
fn test_reaching_the_cap_always_reports_a_summary_with_the_counts() {
    let mut ledger = PeriodLedger::new(2, 1000 * SEC_NS);
    let id = sid("2");
    assert_eq!(ledger.record(&id, 1, UID, Outcome::NoMatch, 0), None);
    assert_eq!(ledger.record(&id, 1, UID, Outcome::SpoofVetoed, 1), None);
    let summary = ledger
        .record(&id, 1, UID, Outcome::SpoofVetoed, 2)
        .expect("the cap reports at once");
    assert_eq!(summary.uid, UID);
    assert_eq!(summary.spoof_vetoes, 2);
    assert_eq!(summary.no_matches, 1);
    assert!(summary.capped);
    assert!(!summary.ended);
}

#[test]
fn test_summaries_are_rate_limited_and_only_when_counts_changed() {
    let interval = 100 * SEC_NS;
    let mut ledger = PeriodLedger::new(1000, interval);
    let id = sid("2");
    // The first counted scan starts the clock and reports nothing.
    assert_eq!(ledger.record(&id, 1, UID, Outcome::NoMatch, 0), None);
    // Inside the interval: nothing, however many scans.
    for i in 1..50 {
        assert_eq!(
            ledger.record(&id, 1, UID, Outcome::NoMatch, i * SEC_NS),
            None
        );
    }
    // Past the interval: exactly one summary with the running counts.
    let summary = ledger
        .record(&id, 1, UID, Outcome::SpoofVetoed, interval)
        .expect("a summary is due");
    assert_eq!(summary.no_matches, 50);
    assert_eq!(summary.spoof_vetoes, 1);
    // And rate limited again right after.
    assert_eq!(
        ledger.record(&id, 1, UID, Outcome::NoMatch, interval + SEC_NS),
        None
    );
}

#[test]
fn test_ended_period_reports_a_final_summary_once_and_is_dropped() {
    let mut ledger = PeriodLedger::new(1000, 1000 * SEC_NS);
    let id = sid("2");
    ledger.record(&id, 1, UID, Outcome::SpoofVetoed, 0);
    ledger.record(&id, 1, UID, Outcome::NoMatch, 1);
    let ended = ledger.retain_live(|_, _| false);
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].spoof_vetoes, 1);
    assert_eq!(ended[0].no_matches, 1);
    assert!(ended[0].ended);
    assert!(ledger.is_empty(), "no unbounded growth");
    assert!(ledger.retain_live(|_, _| false).is_empty());
}

#[test]
fn test_live_periods_are_kept_and_a_reported_period_ends_silently() {
    let mut ledger = PeriodLedger::new(1, 1000 * SEC_NS);
    let id = sid("2");
    let reported = ledger.record(&id, 1, UID, Outcome::SpoofVetoed, 0);
    assert!(reported.is_some(), "the cap reported");
    assert!(ledger.retain_live(|_, _| true).is_empty());
    assert_eq!(ledger.len(), 1);
    assert!(
        ledger.retain_live(|_, _| false).is_empty(),
        "nothing new since the last summary: no duplicate line"
    );
}

// ---------------------------------------------------------------------------------------
// Worker
// ---------------------------------------------------------------------------------------

/// A store that never charges a veto, isolating the per-period cap from the persisted
/// back-off (both exist; each is tested on its own).
fn store_that_never_charges() -> Arc<FaceBackoffStore> {
    Arc::new(FaceBackoffStore::new_in_memory(FaceBackoffConfig {
        free_vetoes: u32::MAX,
        ..FaceBackoffConfig::default()
    }))
}

async fn spoofing_fixture(
    clock: fn() -> Result<u64, soos_daemon::DaemonError>,
) -> common::WorkerFixture<ScriptedAccountGuard> {
    let fx = build_worker(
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
    fx
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_worker_stops_scanning_after_the_cap_and_spends_nothing_more() {
    test_clock!(OFFSET, clock);
    let mut fx = spoofing_fixture(clock).await;
    fx.worker = fx
        .worker
        .with_face_backoff_store(store_that_never_charges());
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    for scan in 0..PRESENCE_MAX_SPOOF_VETOES_PER_LOCK {
        advance(&OFFSET, 1000);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Scanned(ScanOutcome::SpoofVetoed),
            "scan {scan} still runs"
        );
    }
    let wakes = fx.parts.camera.wakes();
    let inferences = fx.parts.inferences();
    let remaining = fx.parts.remaining_attempts(UID);
    for _ in 0..10 {
        advance(&OFFSET, 5000);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::PeriodVetoCap)
        );
    }
    assert_eq!(
        fx.parts.camera.wakes(),
        wakes,
        "no camera wake past the cap"
    );
    assert_eq!(
        fx.parts.inferences(),
        inferences,
        "no PAD trial past the cap"
    );
    assert_eq!(
        fx.parts.remaining_attempts(UID),
        remaining,
        "no rate-limit attempt past the cap"
    );
    assert_eq!(fx.logind.unlock_calls(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_worker_never_caps_on_non_matches() {
    test_clock!(OFFSET, clock);
    let mut options = PipelineOptions::new(clock);
    options.enrolled = vec![(UID, Enrollment::Similarity(0.10))];
    let mut fx = build_worker(
        options,
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    fx.worker = fx
        .worker
        .with_face_backoff_store(store_that_never_charges());
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    for _ in 0..(PRESENCE_MAX_SPOOF_VETOES_PER_LOCK * 3) {
        advance(&OFFSET, 1000);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Scanned(ScanOutcome::NoMatch),
            "an owner whose face does not match must keep being scanned"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_worker_cap_ends_with_the_lock_period() {
    test_clock!(OFFSET, clock);
    let mut fx = spoofing_fixture(clock).await;
    fx.worker = fx
        .worker
        .with_face_backoff_store(store_that_never_charges());
    let _ = fx.worker.tick().await;
    for _ in 0..PRESENCE_MAX_SPOOF_VETOES_PER_LOCK {
        advance(&OFFSET, 1000);
        let _ = fx.worker.tick().await;
    }
    advance(&OFFSET, 1000);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::PeriodVetoCap)
    );
    // The owner unlocks with the password, then locks again: a new lock period.
    fx.logind.set_sessions(vec![]);
    advance(&OFFSET, 1000);
    let _ = fx.worker.tick().await;
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    advance(&OFFSET, 1000);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace),
        "the new lock period is not capped"
    );
    advance(&OFFSET, 1000);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Scanned(ScanOutcome::SpoofVetoed)
    );
}
