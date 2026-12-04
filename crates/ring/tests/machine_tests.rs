//! State machine transitions through the supervisor (spec section 5, matrix RNG3, invariant
//! RNG-S4): a failed restore is never overwritten by a new ring.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::time::Duration;

use common::{original, req, rig, Rig, INTERNAL_NAME};
use soos_ring::mock::{Call, Op};
use soos_ring::{
    AudioError, EndReason, Level, RingControl, RingError, RingPhase, RESTORE_ATTEMPTS,
};

fn force_count(rig: &Rig) -> usize {
    rig.calls()
        .iter()
        .filter(|c| matches!(c, Call::ForceLevel(..)))
        .count()
}

#[test]
fn test_rng_restore_pending_blocks_start_and_keeps_original() {
    let rig = rig();
    rig.start_ok(100, 120);
    // The server refuses every write at the end of the ring.
    rig.handle.fail_always(Op::Restore, AudioError::Exit(1));
    rig.sup.stop(EndReason::Stopped);
    rig.settle();
    assert_eq!(
        rig.level(INTERNAL_NAME).0,
        Level::Uniform { milli: 1000 },
        "still loud: the restore failed"
    );
    assert!(
        rig.restore.path().exists(),
        "the record is kept after a failed restore"
    );
    assert!(rig.sup.since_last_end().is_some());

    // T1b: the retry fails again, the start is refused and nothing is forced.
    let forces = force_count(&rig);
    assert_eq!(rig.sup.start(req(100, 30)), Err(RingError::RestorePending));
    assert_eq!(
        force_count(&rig),
        forces,
        "no mutation while a restore is pending"
    );
    assert!(rig.restore.path().exists());

    // The server recovers: the next start restores the ORIGINAL first, then rings.
    rig.handle.clear_failure(Op::Restore);
    rig.start_ok(100, 30);
    rig.sup.stop(EndReason::Stopped);
    rig.settle();
    assert_eq!(
        rig.level(INTERNAL_NAME),
        original(),
        "the loud state was never remembered as 'previous'"
    );
    assert!(!rig.restore.path().exists());
}

#[test]
fn test_rng_restore_retries_before_giving_up() {
    let rig = rig();
    rig.start_ok(100, 120);
    for _ in 0..(RESTORE_ATTEMPTS - 1) {
        rig.handle.fail_next(Op::Restore, AudioError::Timeout);
    }
    rig.sup.stop(EndReason::Stopped);
    rig.settle();
    assert_eq!(
        rig.level(INTERNAL_NAME),
        original(),
        "the last attempt succeeds"
    );
    assert!(!rig.restore.path().exists());
    let restores = rig
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::Restore { .. }))
        .count();
    assert_eq!(restores, RESTORE_ATTEMPTS as usize);
    assert!(rig.sup.start(req(100, 30)).is_ok(), "no pending state left");
}

#[test]
fn test_rng_stop_while_idle_makes_no_sink_call() {
    let rig = rig();
    rig.sup.stop(EndReason::Stopped);
    rig.sup.stop(EndReason::Shutdown);
    rig.clock.advance(Duration::from_secs(60));
    assert_eq!(rig.sup.phase(), RingPhase::Idle);
    assert_eq!(rig.sup.since_last_end(), None);
    assert!(rig.calls().is_empty());
}

#[test]
fn test_rng_first_end_reason_wins_while_ringing() {
    let rig = rig();
    rig.start_ok(100, 120);
    rig.sup.stop(EndReason::Unlocked);
    rig.sup.stop(EndReason::KillSwitch);
    rig.wait_idle();
    let phases = rig.phases.0.lock().unwrap().clone();
    assert!(
        phases.contains(&RingPhase::Stopping(EndReason::Unlocked)),
        "{phases:?}"
    );
    assert!(
        !phases.contains(&RingPhase::Stopping(EndReason::KillSwitch)),
        "later reasons are ignored: {phases:?}"
    );
}

#[test]
fn test_rng_ring_error_messages_are_fixed_text_without_paths() {
    let table = [
        (RingError::AlreadyRinging, "a ring is already running"),
        (RingError::Busy, "the ring subsystem is busy"),
        (RingError::NoAudioTool, "no usable audio tool"),
        (RingError::NoDefaultSink, "no default output"),
        (RingError::AudioUnavailable, "audio server unavailable"),
        (
            RingError::RestorePending,
            "previous volume not restored yet",
        ),
        (RingError::SupervisorGone, "ring supervisor stopped"),
        (
            RingError::StartFailed,
            "start failed after the volume changed",
        ),
        (RingError::Aborted, "start aborted by a stop"),
    ];
    for (err, text) in table {
        assert_eq!(err.to_string(), text);
        assert!(!text.contains('/'));
    }
}
