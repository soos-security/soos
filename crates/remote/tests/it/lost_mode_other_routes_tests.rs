//! LMV15 (GitHub #908, owner requirement of 2026-12-23): lost mode refuses only what opens a
//! session. With lost mode armed from the phone and the daemon refusing the remote unlock, the
//! status, the lock, the alerts, the push devices, the locate options, the find-my-PC ring (start
//! and stop) and the intruder alarm (arm) answer exactly as without it; and the lock on arming
//! (the session turning locked) neither stops a ring in progress nor disarms the alarm.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use crate::common::harness;
use crate::common::intruder;
use crate::common::ring;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use harness::*;
use intruder::{start_intruder, IntruderSpec};
use ring::{assert_result, ring_default, ring_state, ring_stop, start_ring};
use soos_remote::lost_mode::{LostModeError, LostModeSink};
use soos_remote::unlock_permit::{UnlockPermit, UnlockPermitError, UnlockPermitSource};

/// The daemon side of lost mode as the companion sees it: arming succeeds.
struct ArmingSink;

impl LostModeSink for ArmingSink {
    fn arm(&self) -> Pin<Box<dyn Future<Output = Result<(), LostModeError>> + Send + '_>> {
        Box::pin(async { Ok(()) })
    }
}

/// The daemon's remote unlock permit, fixed.
struct FixedPermit(UnlockPermit);

impl UnlockPermitSource for FixedPermit {
    fn check(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<UnlockPermit, UnlockPermitError>> + Send + '_>> {
        let answer = self.0;
        Box::pin(async move { Ok(answer) })
    }
}

/// Options of a harness whose daemon is (`lost`) or is not in lost mode.
fn options(base: Options, lost: bool) -> Options {
    Options {
        lost_mode: Some(Arc::new(ArmingSink)),
        unlock_permit: Some(Arc::new(FixedPermit(if lost {
            UnlockPermit::LostMode
        } else {
            UnlockPermit::Permitted
        }))),
        ..base
    }
}

/// Arms lost mode from the phone (fresh passkey assertion of its own purpose).
async fn arm_lost_mode(h: &Harness) {
    let options = h.lost_mode_options(&Via::Tailnet).await;
    assert_eq!(options.status, 200, "lost-mode options");
    let challenge = h.challenge_of(&options);
    let body = h.valid_assertion(&h.owner.clone(), &challenge);
    let r = h.post_lost_mode(&Via::Tailnet, Some(&body)).await;
    assert_eq!(
        (r.status, r.result_or_body()),
        (202, "lost_mode_armed".to_string())
    );
}

/// (status, result) of a response, for a twin comparison.
fn outcome(r: &HttpResponse) -> (u16, String) {
    (r.status, r.result_or_body())
}

/// LMV15: status, lock, alerts, push and locate answer the same with lost mode armed.
#[tokio::test(start_paused = true)]
async fn test_lmv15_routes_other_than_unlock_ignore_lost_mode() {
    let plain = Harness::start_with(options(Options::passkeys(), false)).await;
    let lost = Harness::start_with(options(Options::passkeys(), true)).await;
    arm_lost_mode(&lost).await;
    for h in [&plain, &lost] {
        h.sign_in_tailnet().await;
    }

    let status = (
        plain.get_via(&Via::Tailnet, "/api/status").await,
        lost.get_via(&Via::Tailnet, "/api/status").await,
    );
    assert_eq!(status.0.status, 200);
    assert_eq!(status.0.status, status.1.status);
    assert_eq!(status.0.json()["locked"], status.1.json()["locked"]);

    for target in ["/api/alerts", "/api/push"] {
        assert_eq!(
            outcome(&plain.get_via(&Via::Tailnet, target).await),
            outcome(&lost.get_via(&Via::Tailnet, target).await),
            "{target}"
        );
    }
    assert_eq!(
        plain.locate_options(&Via::Tailnet).await.status,
        lost.locate_options(&Via::Tailnet).await.status,
        "locate options"
    );

    let lock = (plain.lock(&[]).await, lost.lock(&[]).await);
    assert_eq!(outcome(&lock.0), (202, "lock_requested".to_string()));
    assert_eq!(outcome(&lock.0), outcome(&lock.1));
    assert_eq!(lost.source.lock_ids().len(), 1, "the lock reached logind");

    // Only the unlock differs: the existing `403 unlock_disabled`.
    lost.source.set_locked();
    let options = lost.unlock_options(&Via::Tailnet).await;
    let challenge = lost.challenge_of(&options);
    let body = lost.valid_assertion(&lost.owner.clone(), &challenge);
    assert_eq!(
        outcome(&lost.post_unlock(&Via::Tailnet, Some(&body)).await),
        (403, "unlock_disabled".to_string())
    );
}

/// LMV15: the find-my-PC ring starts and stops with lost mode armed, and the session turning
/// locked (the lock on arming) does not stop a ring in progress.
#[tokio::test(start_paused = true)]
async fn test_lmv15_ring_works_in_lost_mode_and_survives_the_lock() {
    let rig = start_ring(options(Options::passkeys(), true)).await;
    arm_lost_mode(&rig.h).await;
    rig.h.source.set_unlocked();
    assert_result(&ring_default(&rig.h).await, 200, "ringing");
    // The daemon locks the seat sessions on arming.
    rig.h.source.set_locked();
    rig.h.advance_ms(3_000).await;
    assert_eq!(
        ring_state(&rig.h, &Via::Tailnet).await["state"],
        "ringing",
        "a lock never stops the ring"
    );
    assert_result(&ring_stop(&rig.h, &Via::Tailnet).await, 200, "stopped");
}

/// LMV15: the intruder alarm arms from the phone with lost mode armed, and the lock on arming
/// does not disarm it.
#[tokio::test(start_paused = true)]
async fn test_lmv15_intruder_alarm_arms_in_lost_mode_and_survives_the_lock() {
    let rig = start_intruder(IntruderSpec {
        armed: None,
        lost_mode: Some(Arc::new(ArmingSink)),
        unlock_permit: Some(Arc::new(FixedPermit(UnlockPermit::LostMode))),
        ..IntruderSpec::default()
    })
    .await;
    // The owner's session is open when lost mode is armed.
    rig.ready().await;
    let r = rig.arm(&Via::Tailnet).await;
    assert_eq!(outcome(&r), (200, "armed".to_string()));
    rig.ticks(3).await;
    assert_eq!(rig.status().await["armed"], true);
    arm_lost_mode(&rig.h).await;
    assert_eq!(rig.status().await["armed"], true);
    // The daemon locks the seat sessions on arming.
    rig.h.source.set_locked();
    rig.ticks(3).await;
    let s = rig.status().await;
    assert_eq!(s["armed"], true, "the lock never disarms the alarm: {s}");
}
