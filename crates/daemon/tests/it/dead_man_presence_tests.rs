//! Presence clauses of the opt-in dead-man rule of lost mode (security review 2026-11-10,
//! PPHY-02 / GitHub #570, batch 9 / GitHub #486; matrix DMR16–DMR17): an expired rule stops
//! presence at the tick's kill-switch check and arms the latch, and a presence unlock restarts
//! the countdown.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use crate::common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use common::{
    build_worker, fast_presence_config, locked_session, sid, PipelineOptions, ScriptedAccountGuard,
    MS_NS,
};
use soos_daemon::dead_man::{BootClock, DeadManRule};
use soos_daemon::lost_mode::LostMode;
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::worker::{PresenceTick, ScanOutcome, SkipReason};

const UID: u32 = 1000;
const HOUR_NS: u64 = 3_600_000_000_000;

fn settable_clock(now: &Arc<AtomicU64>) -> BootClock {
    let now = Arc::clone(now);
    Arc::new(move || Ok(now.load(Ordering::SeqCst)))
}

/// DMR16: an expired rule skips the tick as a kill switch (no camera, no unlock) and arms the
/// lost-mode latch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dmr16_expired_dead_man_stops_presence_and_arms_lost_mode() {
    test_clock!(OFFSET, clock);
    let mut fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    let runtime = tempfile::tempdir().unwrap();
    let latch = LostMode::new(runtime.path().to_path_buf());
    let now = Arc::new(AtomicU64::new(HOUR_NS));
    let dead_man = Arc::new(DeadManRule::open_with_clock(
        latch.clone(),
        Duration::from_secs(3600),
        settable_clock(&now),
    ));
    fx.worker = fx.worker.with_dead_man_rule(dead_man);
    now.store(2 * HOUR_NS + 1, Ordering::SeqCst);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::KillSwitch)
    );
    assert!(latch.is_engaged());
    assert_eq!(fx.logind.unlock_calls(), 0);
    assert_eq!(fx.parts.camera.wakes(), 0);
}

/// DMR17: a presence unlock inside the window restarts the countdown.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_dmr17_presence_unlock_restarts_the_dead_man_countdown() {
    test_clock!(OFFSET, clock);
    let mut fx = build_worker(
        PipelineOptions::new(clock),
        fast_presence_config(),
        ScriptedAccountGuard::always(AccountState::Usable),
    )
    .await;
    fx.logind
        .set_sessions(vec![locked_session("2", UID, "alice")]);
    let runtime = tempfile::tempdir().unwrap();
    let latch = LostMode::new(runtime.path().to_path_buf());
    let now = Arc::new(AtomicU64::new(HOUR_NS));
    let dead_man = Arc::new(DeadManRule::open_with_clock(
        latch.clone(),
        Duration::from_secs(3600),
        settable_clock(&now),
    ));
    fx.worker = fx.worker.with_dead_man_rule(Arc::clone(&dead_man));
    now.store(HOUR_NS + HOUR_NS / 2, Ordering::SeqCst);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Skipped(SkipReason::InGrace)
    );
    OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
    assert_eq!(
        fx.worker.tick().await,
        PresenceTick::Scanned(ScanOutcome::Unlocked {
            session: sid("2"),
            uid: UID,
        })
    );
    assert_eq!(dead_man.last_success_ns(), HOUR_NS + HOUR_NS / 2);
    assert!(!latch.is_engaged());
}
