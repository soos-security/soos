//! HWK39 (GitHub #817, review of PR #864): `[hwkey] mode = "key_only"` or `"key_and_face"`
//! requires the security key, which presence auto-unlock cannot ask for, so presence never
//! unlocks a locked session in those modes, even with the owner's face matched (mock camera);
//! `off` and `fallback` unlock as before, and the lock side (the absence lock of an unlocked
//! session) keeps working in every mode.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use crate::common;

use std::sync::atomic::Ordering;

use common::{
    build_worker, fast_presence_config, locked_session, session, sid, PipelineOptions,
    ScriptedAccountGuard, MS_NS,
};
use soos_daemon::presence::absence_lock::{AbsenceLockConfig, AbsenceLockMode};
use soos_daemon::presence::account::AccountState;
use soos_daemon::presence::worker::{AbsenceOutcome, PresenceTick, ScanOutcome, SkipReason};
use soos_hwkey::KeyMode;

const UID: u32 = 1000;

/// HWK39: with a key mode that requires the key, a matched face never unlocks: every tick is
/// skipped before the camera wake, the attempt and `UnlockSession`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_hwk39_key_modes_never_let_presence_unlock() {
    test_clock!(OFFSET, clock);
    for mode in [KeyMode::KeyOnly, KeyMode::KeyAndFace] {
        let mut fx = build_worker(
            PipelineOptions::new(clock),
            fast_presence_config(),
            ScriptedAccountGuard::always(AccountState::Usable),
        )
        .await;
        fx.logind
            .set_sessions(vec![locked_session("2", UID, "alice")]);
        fx.worker = fx
            .worker
            .with_key_mode(mode.allows_presence_unlock(), mode.as_str());
        for _ in 0..4 {
            assert_eq!(
                fx.worker.tick().await,
                PresenceTick::Skipped(SkipReason::KeyModeRequiresKey),
                "{mode:?}"
            );
            OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
        }
        assert_eq!(fx.parts.camera.wakes(), 0, "{mode:?}: no camera wake");
        assert_eq!(fx.parts.tracked_uids(), 0, "{mode:?}: no attempt");
        assert_eq!(fx.logind.unlock_calls(), 0, "{mode:?}: never UnlockSession");
    }
}

/// HWK39: `off` (the default) and `fallback` let a matched face unlock as before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_hwk39_off_and_fallback_unlock_as_before() {
    test_clock!(OFFSET, clock);
    for mode in [None, Some(KeyMode::Off), Some(KeyMode::Fallback)] {
        let mut fx = build_worker(
            PipelineOptions::new(clock),
            fast_presence_config(),
            ScriptedAccountGuard::always(AccountState::Usable),
        )
        .await;
        fx.logind
            .set_sessions(vec![locked_session("2", UID, "alice")]);
        if let Some(mode) = mode {
            fx.worker = fx
                .worker
                .with_key_mode(mode.allows_presence_unlock(), mode.as_str());
        }
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Skipped(SkipReason::InGrace),
            "{mode:?}"
        );
        OFFSET.fetch_add(1000 * MS_NS, Ordering::SeqCst);
        assert_eq!(
            fx.worker.tick().await,
            PresenceTick::Scanned(ScanOutcome::Unlocked {
                session: sid("2"),
                uid: UID,
            }),
            "{mode:?}"
        );
        assert_eq!(fx.logind.unlock_calls(), 1, "{mode:?}");
    }
}

/// HWK39: the lock side is unchanged: with a key mode and the absence lock on, the owner's
/// unlocked session is still watched.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_hwk39_key_modes_keep_the_absence_lock() {
    test_clock!(OFFSET, clock);
    let _ = &OFFSET;
    for mode in [KeyMode::KeyOnly, KeyMode::KeyAndFace] {
        let fx = build_worker(
            PipelineOptions::new(clock),
            fast_presence_config(),
            ScriptedAccountGuard::always(AccountState::Usable),
        )
        .await;
        let mut worker = fx
            .worker
            .with_absence_lock(AbsenceLockConfig {
                mode: AbsenceLockMode::On,
                delay_s: 8,
            })
            .with_key_mode(mode.allows_presence_unlock(), mode.as_str());
        fx.logind
            .set_sessions(vec![session("2", UID, "alice", false)]);
        assert_eq!(
            worker.tick().await,
            PresenceTick::Watched(AbsenceOutcome::Seen),
            "{mode:?}"
        );
        assert_eq!(fx.logind.unlock_calls(), 0);
    }
}
