//! GitHub #499 (BSTO-01): presence auto-unlock never scans a session whose owner is not the
//! account the template was enrolled for (UID reused by another account).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common;

use std::sync::atomic::{AtomicU64, Ordering};

use common::{
    build_worker, fast_presence_config, locked_session, sid, PipelineOptions, ScriptedAccountGuard,
    MS_NS,
};
use soos_biometric_store::BiometricTemplate;
use soos_daemon::pipeline::EMBEDDING_MODEL_ID;
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome, SkipReason};

const UID: u32 = 1000;

fn advance(offset: &AtomicU64, ms: u64) {
    offset.fetch_add(ms * MS_NS, Ordering::SeqCst);
}

/// Replaces the enrolled template of `UID` with the same (matching) embedding recorded for
/// `account`, then ticks past the lock grace.
async fn tick_with_account(
    account: &str,
    clock: fn() -> Result<u64, soos_daemon::DaemonError>,
    offset: &AtomicU64,
) -> (PresenceTick, common::WorkerFixture<ScriptedAccountGuard>) {
    let mut fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    let bound = BiometricTemplate::new(
        UID,
        EMBEDDING_MODEL_ID.into(),
        "2.0.0".into(),
        1,
        zeroize::Zeroizing::new(fx.parts.frame_embedding.clone()),
    )
    .unwrap()
    .with_account(account)
    .unwrap();
    fx.parts.store.enroll(&bound).unwrap();

    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    advance(offset, 1000);
    let tick = fx.worker.tick().await;
    (tick, fx)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_bsto01_presence_skips_a_template_of_another_account() {
    test_clock!(OFFSET, clock);
    let (tick, fx) = tick_with_account("mallory", clock, &OFFSET).await;
    assert!(
        tick == PresenceTick::Skipped(SkipReason::AccountRefused)
            || tick == PresenceTick::Skipped(SkipReason::NoCandidate),
        "got {tick:?}"
    );
    assert_eq!(fx.logind.unlock_calls(), 0, "no unlock call");
    assert_eq!(fx.parts.camera.wakes(), 0, "the camera is never woken");
    assert_eq!(fx.parts.inferences(), 0, "no inference");
    assert_eq!(fx.parts.tracked_uids(), 0, "no attempt recorded");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_bsto01_presence_unlocks_with_a_template_of_the_session_owner() {
    test_clock!(OFFSET, clock);
    let (tick, fx) = tick_with_account("alice", clock, &OFFSET).await;
    assert_eq!(
        tick,
        PresenceTick::Scanned(ScanOutcome::Unlocked {
            session: sid("2"),
            uid: UID,
        })
    );
    assert_eq!(fx.logind.unlock_calls(), 1);
}
