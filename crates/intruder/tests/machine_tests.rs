//! Contract of the pure intruder alarm machine (GitHub #743, architect spec
//! `AI/architect_spec_intruder_alarm.md` §1b.2, §1b.4, §1b.5; test contract §1b.11 tests 1 to
//! 11; matrix ITA5, ITA6, ITA7, ITA10, ITA12, ITA14).
//!
//! Two clocks: `now_us`/`at_us` are wall (journal) times in unix µs, `mono_ms` is the monotonic
//! clock of the Q1 expiry. Every machine here is armed at `T0` with `mono_ms = 0` unless the
//! test says otherwise.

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

use proptest::prelude::*;

use soos_intruder::{
    Action, FailureOutcome, IgnoreReason, Input, IntruderMachine, LockObservation, Phase, Step,
    StopCause, Threshold, ThresholdError, ALARM_DURATION_S, ALARM_VOLUME_PERCENT,
    DEFAULT_THRESHOLD, MAX_THRESHOLD, MIN_THRESHOLD, PARTIAL_COUNT_EXPIRY_MS,
};

/// Wall time of arming (unix µs).
const T0: u64 = 1_700_000_000_000_000;
const SEC_US: u64 = 1_000_000;
const HOUR_US: u64 = 3_600 * SEC_US;

fn threshold(n: u64) -> Threshold {
    Threshold::new(n).unwrap()
}

/// Disarmed at `T0`, then `Arm { now_us: T0, mono_ms: 0 }`.
fn armed(n: u64) -> IntruderMachine {
    let mut m = IntruderMachine::new(threshold(n), false, T0);
    let step = m.step(Input::Arm {
        now_us: T0,
        mono_ms: 0,
    });
    assert_eq!(step.action, None, "arming starts nothing");
    assert!(m.armed(), "armed after Arm");
    m
}

/// [`armed`] then `Lock { locked: true }` at `T0`.
fn armed_locked(n: u64) -> IntruderMachine {
    let mut m = armed(n);
    let step = m.step(Input::Lock {
        locked: true,
        now_us: T0,
    });
    assert_eq!(step.action, None);
    assert_eq!(m.lock(), LockObservation::Locked);
    m
}

/// A lock-screen failure at journal time `at_us` (the wall clock equals it).
fn fail(m: &mut IntruderMachine, at_us: u64, mono_ms: u64) -> Step {
    m.step(Input::LockScreenFailure {
        at_us,
        now_us: at_us,
        mono_ms,
    })
}

fn outcome(step: &Step) -> FailureOutcome {
    step.failure
        .expect("a lock-screen failure always reports an outcome")
}

/// Fires an armed, locked machine of threshold `n` with failures one second apart from
/// `start_us`; returns the firing step.
fn fire(m: &mut IntruderMachine, n: u8, start_us: u64, mono_start: u64) -> Step {
    let mut last = Step::default();
    for i in 0..u64::from(n) {
        last = fail(m, start_us + (i + 1) * SEC_US, mono_start + i * 1_000);
    }
    assert_eq!(
        outcome(&last),
        FailureOutcome::Fired,
        "the n-th failure fires"
    );
    assert_eq!(last.action, Some(Action::StartRing));
    last
}

// ---------------------------------------------------------------------------------------
// Test 1 — constants and Threshold (ITA5)
// ---------------------------------------------------------------------------------------

/// ITA5: the constants of §1b.2.
#[test]
fn test_ita5_constants() {
    assert_eq!(
        (MIN_THRESHOLD, DEFAULT_THRESHOLD, MAX_THRESHOLD),
        (1, 3, 10)
    );
    assert_eq!(ALARM_VOLUME_PERCENT, 100);
    assert_eq!(ALARM_DURATION_S, 30);
    assert_eq!(PARTIAL_COUNT_EXPIRY_MS, 600_000);
}

/// ITA5 (test 1): 0 and 11 are refused; 1, 3 and 10 are accepted; the default is 3.
#[test]
fn test_ita5_threshold_range_and_default() {
    for bad in [0_u64, 11, 12, 255, 256, u64::MAX] {
        assert_eq!(
            Threshold::new(bad),
            Err(ThresholdError::OutOfRange),
            "{bad} is refused"
        );
    }
    for good in [1_u64, 2, 3, 9, 10] {
        assert_eq!(Threshold::new(good).unwrap().get() as u64, good);
    }
    assert_eq!(Threshold::default_threshold().get(), 3);
    assert_eq!(Threshold::default().get(), 3);
}

// ---------------------------------------------------------------------------------------
// Test 2 — fires on the threshold-th failure while locked (ITA6)
// ---------------------------------------------------------------------------------------

/// ITA6 (test 2): `Counted 1`, `Counted 2`, `Fired` + `StartRing`; the phase is `Triggered`
/// and the count is back to 0.
#[test]
fn test_ita6_fires_on_third_failure_while_locked() {
    let mut m = armed_locked(3);
    let s1 = fail(&mut m, T0 + SEC_US, 0);
    assert_eq!(outcome(&s1), FailureOutcome::Counted { count: 1 });
    assert_eq!(s1.action, None);
    assert_eq!(m.count(), 1);
    let s2 = fail(&mut m, T0 + 2 * SEC_US, 1_000);
    assert_eq!(outcome(&s2), FailureOutcome::Counted { count: 2 });
    assert_eq!(s2.action, None);
    let s3 = fail(&mut m, T0 + 3 * SEC_US, 2_000);
    assert_eq!(outcome(&s3), FailureOutcome::Fired);
    assert_eq!(s3.action, Some(Action::StartRing));
    assert_eq!(m.phase(), Phase::Triggered);
    assert_eq!(m.count(), 0, "the count resets when it fires");
}

/// ITA6 (test 2): threshold 1 fires on the first failure; threshold 10 on the tenth.
#[test]
fn test_ita6_threshold_one_and_ten() {
    let mut one = armed_locked(1);
    let s = fail(&mut one, T0 + SEC_US, 0);
    assert_eq!(outcome(&s), FailureOutcome::Fired);
    assert_eq!(s.action, Some(Action::StartRing));

    let mut ten = armed_locked(10);
    for i in 1..10_u64 {
        let s = fail(&mut ten, T0 + i * SEC_US, i);
        assert_eq!(outcome(&s), FailureOutcome::Counted { count: i as u8 });
    }
    let s = fail(&mut ten, T0 + 10 * SEC_US, 10);
    assert_eq!(outcome(&s), FailureOutcome::Fired);
}

/// `new(.., armed = true, now)` is armed and watching with the floor at `now`.
#[test]
fn test_ita6_new_armed_machine() {
    let mut m = IntruderMachine::new(threshold(2), true, T0);
    assert!(m.armed());
    assert_eq!(m.phase(), Phase::Watching);
    assert_eq!(m.count(), 0);
    assert_eq!(m.lock(), LockObservation::Unknown);
    m.step(Input::Lock {
        locked: true,
        now_us: T0,
    });
    assert_eq!(
        outcome(&fail(&mut m, T0, 0)),
        FailureOutcome::Ignored(IgnoreReason::BeforeFloor),
        "at_us == floor is before the floor"
    );
    assert_eq!(
        outcome(&fail(&mut m, T0 + 1, 0)),
        FailureOutcome::Counted { count: 1 }
    );
    let disarmed = IntruderMachine::new(threshold(2), false, T0);
    assert!(!disarmed.armed());
}

/// Arming twice is idempotent: the count and the floor are kept.
#[test]
fn test_ita6_arm_is_idempotent() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 0);
    let step = m.step(Input::Arm {
        now_us: T0 + 10 * SEC_US,
        mono_ms: 5_000,
    });
    assert_eq!(step, Step::default());
    assert_eq!(m.count(), 1, "a second Arm changes nothing");
    assert_eq!(
        outcome(&fail(&mut m, T0 + 2 * SEC_US, 6_000)),
        FailureOutcome::Counted { count: 2 },
        "the floor did not move to the second Arm"
    );
}

/// A disarmed machine ignores failures as `Disarmed`.
#[test]
fn test_ita6_disarmed_ignores_failures() {
    let mut m = IntruderMachine::new(threshold(1), false, T0);
    m.step(Input::Lock {
        locked: true,
        now_us: T0,
    });
    let s = fail(&mut m, T0 + SEC_US, 0);
    assert_eq!(outcome(&s), FailureOutcome::Ignored(IgnoreReason::Disarmed));
    assert_eq!(s.action, None);
}

// ---------------------------------------------------------------------------------------
// Test 3 — unlock resets, late attempts are before the floor (ITA7)
// ---------------------------------------------------------------------------------------

/// ITA7 (test 3): an observed unlock resets the count and moves the floor; a late attempt
/// with `at_us <= floor` is `BeforeFloor`.
#[test]
fn test_ita7_unlock_resets_count_and_late_attempt_is_before_floor() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 0);
    fail(&mut m, T0 + 2 * SEC_US, 1_000);
    assert_eq!(m.count(), 2);
    let unlock_at = T0 + 10 * SEC_US;
    let s = m.step(Input::Lock {
        locked: false,
        now_us: unlock_at,
    });
    assert_eq!(s.action, None, "no ring to stop while watching");
    assert_eq!(m.count(), 0);
    assert_eq!(m.lock(), LockObservation::Unlocked);
    m.step(Input::Lock {
        locked: true,
        now_us: unlock_at + SEC_US,
    });
    for late in [T0 + 3 * SEC_US, unlock_at] {
        assert_eq!(
            outcome(&fail(&mut m, late, 2_000)),
            FailureOutcome::Ignored(IgnoreReason::BeforeFloor),
            "a line at or before the unlock is late"
        );
    }
    assert_eq!(
        outcome(&fail(&mut m, unlock_at + 1, 3_000)),
        FailureOutcome::Counted { count: 1 }
    );
}

// ---------------------------------------------------------------------------------------
// Test 4 — NotLocked and the F7 flag (ITA14)
// ---------------------------------------------------------------------------------------

/// ITA14 (test 4): lock Unknown → ignored without the flag.
#[test]
fn test_ita14_not_locked_unknown_does_not_raise_flag() {
    let mut m = armed(3);
    assert_eq!(m.lock(), LockObservation::Unknown);
    let s = fail(&mut m, T0 + SEC_US, 0);
    assert_eq!(
        outcome(&s),
        FailureOutcome::Ignored(IgnoreReason::NotLocked)
    );
    assert!(!m.lock_state_not_reported());
}

/// ITA14 (test 4): lock Unlocked → ignored and the flag rises; `Lock{true}` clears it.
#[test]
fn test_ita14_not_locked_unlocked_raises_flag_until_locked() {
    let mut m = armed(3);
    m.step(Input::Lock {
        locked: false,
        now_us: T0,
    });
    assert!(!m.lock_state_not_reported(), "no failure yet");
    let s = fail(&mut m, T0 + SEC_US, 0);
    assert_eq!(
        outcome(&s),
        FailureOutcome::Ignored(IgnoreReason::NotLocked)
    );
    assert!(m.lock_state_not_reported());
    // A failed read keeps the flag (and the Unlocked observation).
    m.step(Input::LockReadFailed);
    assert!(m.lock_state_not_reported());
    assert_eq!(m.lock(), LockObservation::Unlocked);
    m.step(Input::Lock {
        locked: true,
        now_us: T0 + 2 * SEC_US,
    });
    assert!(!m.lock_state_not_reported(), "Lock{{true}} clears the flag");
    assert_eq!(
        outcome(&fail(&mut m, T0 + 3 * SEC_US, 1_000)),
        FailureOutcome::Counted { count: 1 }
    );
}

/// ITA14 (test 4): `LockReadFailed` keeps `Locked`, so failures still count.
#[test]
fn test_ita14_lock_read_failed_keeps_locked() {
    let mut m = armed_locked(3);
    let s = m.step(Input::LockReadFailed);
    assert_eq!(s, Step::default());
    assert_eq!(m.lock(), LockObservation::Locked);
    assert_eq!(
        outcome(&fail(&mut m, T0 + SEC_US, 0)),
        FailureOutcome::Counted { count: 1 }
    );
}

// ---------------------------------------------------------------------------------------
// Test 5 — re-arm (ITA10)
// ---------------------------------------------------------------------------------------

/// ITA10 (test 5): failures during the ring are `Busy`; after `RingEnded` a new threshold
/// fires again.
#[test]
fn test_ita10_busy_during_ring_then_rearm_after_end() {
    let mut m = armed_locked(3);
    fire(&mut m, 3, T0, 0);
    assert_eq!(
        outcome(&fail(&mut m, T0 + 4 * SEC_US, 3_000)),
        FailureOutcome::Ignored(IgnoreReason::Busy),
        "busy while triggered"
    );
    assert_eq!(m.step(Input::RingStarted), Step::default());
    assert_eq!(m.phase(), Phase::Ringing);
    let busy = fail(&mut m, T0 + 5 * SEC_US, 4_000);
    assert_eq!(outcome(&busy), FailureOutcome::Ignored(IgnoreReason::Busy));
    assert_eq!(busy.action, None);
    let end_at = T0 + 40 * SEC_US;
    assert_eq!(m.step(Input::RingEnded { now_us: end_at }).action, None);
    assert_eq!(m.phase(), Phase::Watching);
    assert_eq!(m.count(), 0);
    assert!(m.armed(), "still armed after the ring");
    assert_eq!(
        outcome(&fail(&mut m, end_at, 40_000)),
        FailureOutcome::Ignored(IgnoreReason::BeforeFloor),
        "the end moved the floor"
    );
    fire(&mut m, 3, end_at, 41_000);
}

/// ITA10 (test 5): a failed start re-arms (Watching, count 0, floor moved).
#[test]
fn test_ita10_ring_start_failed_rearms() {
    let mut m = armed_locked(2);
    fire(&mut m, 2, T0, 0);
    let failed_at = T0 + 5 * SEC_US;
    assert_eq!(
        m.step(Input::RingStartFailed { now_us: failed_at }).action,
        None
    );
    assert_eq!(m.phase(), Phase::Watching);
    assert_eq!(m.count(), 0);
    assert_eq!(
        outcome(&fail(&mut m, failed_at, 6_000)),
        FailureOutcome::Ignored(IgnoreReason::BeforeFloor)
    );
    fire(&mut m, 2, failed_at, 7_000);
}

/// `RingStarted` / `RingEnded` / `RingStartFailed` while Watching change nothing.
#[test]
fn test_ita10_ring_events_while_watching_change_nothing() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 0);
    for input in [
        Input::RingStarted,
        Input::RingEnded {
            now_us: T0 + 2 * SEC_US,
        },
        Input::RingStartFailed {
            now_us: T0 + 2 * SEC_US,
        },
    ] {
        assert_eq!(m.step(input), Step::default(), "{input:?}");
        assert_eq!(m.phase(), Phase::Watching);
        assert_eq!(m.count(), 1, "{input:?} keeps the count");
    }
}

// ---------------------------------------------------------------------------------------
// Test 6 — exact stop causes (ITA9)
// ---------------------------------------------------------------------------------------

/// ITA9 (test 6): disarm, unlock, kill switch and session gone each stop a triggered or
/// ringing alarm with the exact cause, and return to Watching.
#[test]
fn test_ita9_stop_causes_are_exact() {
    let cases: [(Input, StopCause); 4] = [
        (Input::Disarm, StopCause::Disarmed),
        (
            Input::Lock {
                locked: false,
                now_us: T0 + 20 * SEC_US,
            },
            StopCause::Unlocked,
        ),
        (
            Input::KillSwitch {
                engaged: true,
                now_us: T0 + 20 * SEC_US,
            },
            StopCause::KillSwitch,
        ),
        (
            Input::SessionGone {
                now_us: T0 + 20 * SEC_US,
            },
            StopCause::SessionGone,
        ),
    ];
    for ringing in [false, true] {
        for (input, cause) in cases {
            let mut m = armed_locked(3);
            fire(&mut m, 3, T0, 0);
            if ringing {
                m.step(Input::RingStarted);
            }
            let s = m.step(input);
            assert_eq!(
                s.action,
                Some(Action::StopRing(cause)),
                "{input:?} (ringing: {ringing})"
            );
            assert_eq!(m.phase(), Phase::Watching, "{input:?}");
            assert_eq!(m.count(), 0);
        }
    }
}

/// ITA9: the side effects of each stop: disarm disarms; session gone forgets the lock.
#[test]
fn test_ita9_stop_side_effects() {
    let mut m = armed_locked(3);
    fire(&mut m, 3, T0, 0);
    m.step(Input::Disarm);
    assert!(!m.armed());

    let mut m = armed_locked(3);
    fire(&mut m, 3, T0, 0);
    m.step(Input::SessionGone {
        now_us: T0 + 20 * SEC_US,
    });
    assert!(m.armed());
    assert_eq!(m.lock(), LockObservation::Unknown);

    let mut m = armed_locked(3);
    fire(&mut m, 3, T0, 0);
    m.step(Input::Lock {
        locked: false,
        now_us: T0 + 20 * SEC_US,
    });
    assert!(
        m.armed(),
        "an unlock stops the ring and keeps the alarm armed"
    );
    assert_eq!(m.lock(), LockObservation::Unlocked);
}

/// No `StopRing` while Watching: disarm, unlock, kill switch and session gone only reset.
#[test]
fn test_ita9_no_stop_while_watching() {
    for input in [
        Input::Disarm,
        Input::Lock {
            locked: false,
            now_us: T0 + SEC_US,
        },
        Input::KillSwitch {
            engaged: true,
            now_us: T0 + SEC_US,
        },
        Input::SessionGone {
            now_us: T0 + SEC_US,
        },
    ] {
        let mut m = armed_locked(3);
        fail(&mut m, T0 + SEC_US / 2, 0);
        assert_eq!(m.count(), 1);
        let s = m.step(input);
        assert_eq!(s.action, None, "{input:?}");
        assert_eq!(m.count(), 0, "{input:?} resets the count");
    }
}

// ---------------------------------------------------------------------------------------
// Test 7 — kill switch in every state (ITA12)
// ---------------------------------------------------------------------------------------

/// ITA12 (test 7): engaged while disarmed, then armed: three failures are all
/// `Ignored(KillSwitch)` and nothing starts.
#[test]
fn test_ita12_kill_switch_tracked_while_disarmed() {
    let mut m = IntruderMachine::new(threshold(3), false, T0);
    m.step(Input::KillSwitch {
        engaged: true,
        now_us: T0,
    });
    assert!(m.kill_switch(), "tracked while disarmed (F2)");
    m.step(Input::Arm {
        now_us: T0,
        mono_ms: 0,
    });
    assert!(m.armed(), "arming is allowed under the kill switch (Q7)");
    assert!(m.kill_switch(), "arming keeps the kill switch");
    m.step(Input::Lock {
        locked: true,
        now_us: T0,
    });
    for i in 1..=3_u64 {
        let s = fail(&mut m, T0 + i * SEC_US, i);
        assert_eq!(
            outcome(&s),
            FailureOutcome::Ignored(IgnoreReason::KillSwitch)
        );
        assert_eq!(s.action, None);
    }
    assert_eq!(m.count(), 0);
}

/// ITA12 (test 7): the release moves the floor; the next three failures fire.
#[test]
fn test_ita12_kill_switch_release_moves_floor() {
    let mut m = armed_locked(3);
    m.step(Input::KillSwitch {
        engaged: true,
        now_us: T0 + SEC_US,
    });
    let release_at = T0 + 30 * SEC_US;
    m.step(Input::KillSwitch {
        engaged: false,
        now_us: release_at,
    });
    assert!(!m.kill_switch());
    assert_eq!(
        outcome(&fail(&mut m, release_at, 1_000)),
        FailureOutcome::Ignored(IgnoreReason::BeforeFloor),
        "a line from before the release is late"
    );
    fire(&mut m, 3, release_at, 2_000);
}

/// ITA12 (test 7): engaging resets a partial count; disarming under the kill switch works.
#[test]
fn test_ita12_kill_switch_engage_resets_and_disarm_works() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 0);
    fail(&mut m, T0 + 2 * SEC_US, 1_000);
    m.step(Input::KillSwitch {
        engaged: true,
        now_us: T0 + 3 * SEC_US,
    });
    assert_eq!(m.count(), 0, "engaging resets the count");
    let s = m.step(Input::Disarm);
    assert_eq!(s.action, None);
    assert!(!m.armed(), "disarming always works");
    assert!(m.kill_switch());
}

// ---------------------------------------------------------------------------------------
// Test 8 — the Q1 expiry on the monotonic clock (ITA7)
// ---------------------------------------------------------------------------------------

/// ITA7 (test 8): two failures; a tick at +599 999 ms keeps the count; at +600 000 it
/// expires; polling stops.
#[test]
fn test_ita7_partial_count_expires_at_exactly_600_s() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 0);
    fail(&mut m, T0 + 2 * SEC_US, 1_000);
    assert!(m.needs_lock_polling());
    let s = m.step(Input::Tick {
        mono_ms: 1_000 + 599_999,
    });
    assert!(!s.expired);
    assert_eq!(m.count(), 2);
    let s = m.step(Input::Tick {
        mono_ms: 1_000 + 600_000,
    });
    assert!(s.expired, "exactly 600 000 ms expires");
    assert_eq!(s.action, None);
    assert_eq!(m.count(), 0);
    assert!(!m.needs_lock_polling(), "polling stops after the expiry");
    // A second tick reports nothing.
    assert!(!m.step(Input::Tick { mono_ms: 2_000_000 }).expired);
}

/// ITA7 (test 8): a failure exactly 600 000 ms after the previous counted one expires the
/// old count first and counts as 1.
#[test]
fn test_ita7_failure_at_exact_expiry_counts_as_one() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 0);
    fail(&mut m, T0 + 2 * SEC_US, 1_000);
    let s = fail(&mut m, T0 + 700 * SEC_US, 601_000);
    assert!(s.expired);
    assert_eq!(outcome(&s), FailureOutcome::Counted { count: 1 });
    assert_eq!(s.action, None);
}

/// ITA7 (test 8): three failures 540 000 ms apart fire (each keeps the count alive).
#[test]
fn test_ita7_failures_nine_minutes_apart_fire() {
    let mut m = armed_locked(3);
    let mut last = Step::default();
    for i in 0..3_u64 {
        last = fail(&mut m, T0 + (i + 1) * 540 * SEC_US, i * 540_000);
        assert!(!last.expired);
    }
    assert_eq!(outcome(&last), FailureOutcome::Fired);
}

/// ITA7 (test 8): wall clock steps never expire a count: only `mono_ms` matters.
#[test]
fn test_ita7_wall_clock_steps_never_expire() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 0);
    fail(&mut m, T0 + 2 * SEC_US, 1_000);
    // Backward wall step of one hour.
    let s = m.step(Input::Lock {
        locked: true,
        now_us: T0 - HOUR_US,
    });
    assert!(!s.expired);
    assert!(!m.step(Input::Tick { mono_ms: 2_000 }).expired);
    assert_eq!(m.count(), 2);
    // Forward wall step of one hour: the third failure fires.
    let s = fail(&mut m, T0 + HOUR_US, 3_000);
    assert!(!s.expired);
    assert_eq!(outcome(&s), FailureOutcome::Fired);
}

// ---------------------------------------------------------------------------------------
// Test 9 — the wall clock rule (ITA7)
// ---------------------------------------------------------------------------------------

/// ITA7 (test 9): a backward `now_us` lowers the floor; a forward one changes nothing.
#[test]
fn test_ita7_clock_rule_backward_lowers_floor_forward_keeps_it() {
    // Without a step, a line before T0 is late.
    let mut plain = armed_locked(3);
    assert_eq!(
        outcome(&fail(&mut plain, T0 - 5 * SEC_US, 0)),
        FailureOutcome::Ignored(IgnoreReason::BeforeFloor)
    );
    // Backward: the floor follows the clock down.
    let mut back = armed_locked(3);
    back.step(Input::Lock {
        locked: true,
        now_us: T0 - 10 * SEC_US,
    });
    assert_eq!(
        outcome(&back.step(Input::LockScreenFailure {
            at_us: T0 - 5 * SEC_US,
            now_us: T0 - 4 * SEC_US,
            mono_ms: 0,
        })),
        FailureOutcome::Counted { count: 1 }
    );
    // Forward: the floor stays at T0.
    let mut fwd = armed_locked(3);
    fwd.step(Input::Lock {
        locked: true,
        now_us: T0 + 100 * SEC_US,
    });
    assert_eq!(
        outcome(&fwd.step(Input::LockScreenFailure {
            at_us: T0 + SEC_US,
            now_us: T0 + 101 * SEC_US,
            mono_ms: 0,
        })),
        FailureOutcome::Counted { count: 1 }
    );
}

// ---------------------------------------------------------------------------------------
// Test 10 — needs_lock_polling truth table (ITA7)
// ---------------------------------------------------------------------------------------

/// Test 10: `armed && !kill_switch && (count > 0 || phase != Watching)`.
#[test]
fn test_ita7_needs_lock_polling_truth_table() {
    let disarmed = IntruderMachine::new(threshold(3), false, T0);
    assert!(!disarmed.needs_lock_polling(), "disarmed");

    let mut m = armed_locked(3);
    assert!(!m.needs_lock_polling(), "armed, count 0, watching");
    fail(&mut m, T0 + SEC_US, 0);
    assert!(m.needs_lock_polling(), "count 1");

    let mut m = armed_locked(3);
    fire(&mut m, 3, T0, 0);
    assert_eq!(m.count(), 0);
    assert!(m.needs_lock_polling(), "triggered");
    m.step(Input::RingStarted);
    assert!(m.needs_lock_polling(), "ringing");
    m.step(Input::KillSwitch {
        engaged: true,
        now_us: T0 + 10 * SEC_US,
    });
    assert!(!m.needs_lock_polling(), "kill switch");

    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 0);
    m.step(Input::Disarm);
    assert!(!m.needs_lock_polling(), "disarmed after counting");
}

// ---------------------------------------------------------------------------------------
// Test 11 — properties over any input sequence
// ---------------------------------------------------------------------------------------

fn any_input() -> impl Strategy<Value = Input> {
    let now = (T0 - 20 * SEC_US)..(T0 + 200 * SEC_US);
    let mono = 0_u64..2_000_000;
    prop_oneof![
        (now.clone(), mono.clone()).prop_map(|(now_us, mono_ms)| Input::Arm { now_us, mono_ms }),
        Just(Input::Disarm),
        (any::<bool>(), now.clone()).prop_map(|(locked, now_us)| Input::Lock { locked, now_us }),
        Just(Input::LockReadFailed),
        now.clone().prop_map(|now_us| Input::SessionGone { now_us }),
        (any::<bool>(), now.clone())
            .prop_map(|(engaged, now_us)| Input::KillSwitch { engaged, now_us }),
        (now.clone(), now.clone(), mono.clone()).prop_map(|(at_us, now_us, mono_ms)| {
            Input::LockScreenFailure {
                at_us,
                now_us,
                mono_ms,
            }
        }),
        (now.clone(), now.clone(), mono.clone()).prop_map(|(at_us, now_us, mono_ms)| {
            Input::LockScreenFailure {
                at_us,
                now_us,
                mono_ms,
            }
        }),
        mono.prop_map(|mono_ms| Input::Tick { mono_ms }),
        Just(Input::RingStarted),
        now.clone()
            .prop_map(|now_us| Input::RingStartFailed { now_us }),
        now.prop_map(|now_us| Input::RingEnded { now_us }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Test 11: the invariants of §1b.11 over any input sequence.
    ///
    /// "At most one `StartRing` between two ends": a ring in flight ends through a
    /// `RingEnded`/`RingStartFailed` input or a `StopRing` action of the machine itself (an
    /// unlock, a disarm, the kill switch, a session loss), after which the machine is
    /// Watching again.
    #[test]
    fn test_ita6_machine_invariants_over_any_sequence(
        n in 1_u64..=10,
        armed_at_start in any::<bool>(),
        inputs in proptest::collection::vec(any_input(), 0..80),
    ) {
        let mut m = IntruderMachine::new(threshold(n), armed_at_start, T0);
        let mut ring_in_flight = false;
        for input in inputs {
            let was_armed = m.armed();
            let was_phase = m.phase();
            let kill_before = m.kill_switch();
            let s = m.step(input);
            match s.action {
                Some(Action::StartRing) => {
                    prop_assert!(!ring_in_flight, "two StartRing without an end: {input:?}");
                    prop_assert!(was_armed, "StartRing while disarmed");
                    ring_in_flight = true;
                }
                Some(Action::StopRing(_)) => {
                    prop_assert!(was_phase != Phase::Watching, "StopRing while Watching");
                    ring_in_flight = false;
                }
                None => {}
            }
            if matches!(input, Input::RingEnded { .. } | Input::RingStartFailed { .. })
                && was_phase != Phase::Watching
            {
                ring_in_flight = false;
            }
            if kill_before {
                if let Some(outcome) = s.failure {
                    prop_assert!(
                        !matches!(outcome, FailureOutcome::Counted { .. } | FailureOutcome::Fired),
                        "counted under the kill switch"
                    );
                }
            }
            if !was_armed {
                prop_assert_ne!(s.action, Some(Action::StartRing));
            }
            if m.phase() == Phase::Watching {
                prop_assert!(u64::from(m.count()) < n, "count {} >= threshold {n}", m.count());
            }
            prop_assert_eq!(
                s.failure.is_some(),
                matches!(input, Input::LockScreenFailure { .. }),
                "an outcome iff the input is a failure"
            );
            if !m.armed() {
                prop_assert_eq!(m.count(), 0);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// Part 2b — the flash until disarm or unlock (spec §2b.2, §2b.7 tests 1 to 5; ITA31, ITA32)
// ---------------------------------------------------------------------------------------

/// An armed, locked machine of threshold 3 that fired at `T0 + 1..3 s` (mono 0..2000).
fn fired() -> IntruderMachine {
    let mut m = armed_locked(3);
    fire(&mut m, 3, T0, 0);
    m
}

/// [`fired`], then the siren played and ended at `T0 + 40 s`.
fn flashing_after_siren() -> IntruderMachine {
    let mut m = fired();
    m.step(Input::RingStarted);
    m.step(Input::RingEnded {
        now_us: T0 + 40 * SEC_US,
    });
    assert_eq!(m.phase(), Phase::Watching, "the siren ended");
    m
}

/// ITA31 (test 1, QF1): the firing step sets `flashing`; `RingStarted`, `RingEnded` and
/// `RingStartFailed` keep it; a failure that does not fire never sets it.
#[test]
fn test_ita31_fire_sets_flashing_and_ring_events_keep_it() {
    let mut m = armed_locked(3);
    assert!(!m.flashing(), "armed, nothing fired");
    let s = fail(&mut m, T0 + SEC_US, 0);
    assert_eq!(outcome(&s), FailureOutcome::Counted { count: 1 });
    assert!(!m.flashing(), "a counted failure does not flash");
    let s = fail(&mut m, T0 + 2 * SEC_US, 1_000);
    assert_eq!(outcome(&s), FailureOutcome::Counted { count: 2 });
    assert!(!m.flashing(), "a second counted failure does not flash");
    let s = fail(&mut m, T0 + 3 * SEC_US, 2_000);
    assert_eq!(outcome(&s), FailureOutcome::Fired);
    assert!(m.flashing(), "the firing step sets flashing (QF1)");
    assert_eq!(m.phase(), Phase::Triggered);

    m.step(Input::RingStarted);
    assert_eq!(m.phase(), Phase::Ringing);
    assert!(m.flashing(), "RingStarted keeps it");
    m.step(Input::RingEnded {
        now_us: T0 + 40 * SEC_US,
    });
    assert_eq!(m.phase(), Phase::Watching);
    assert!(m.flashing(), "the flash outlives the siren");

    // A fire whose siren cannot start still flashes (QF1).
    let mut m = fired();
    m.step(Input::RingStartFailed {
        now_us: T0 + 4 * SEC_US,
    });
    assert_eq!(m.phase(), Phase::Watching);
    assert!(
        m.flashing(),
        "RingStartFailed keeps the flash set at the fire"
    );

    // Ignored failures never set it.
    let mut disarmed = IntruderMachine::new(threshold(1), false, T0);
    fail(&mut disarmed, T0 + SEC_US, 0);
    assert!(!disarmed.flashing(), "disarmed: ignored");
    let mut unlocked = armed(1);
    unlocked.step(Input::Lock {
        locked: false,
        now_us: T0,
    });
    fail(&mut unlocked, T0 + SEC_US, 0);
    assert!(!unlocked.flashing(), "not locked: ignored");
    let mut killed = armed_locked(1);
    killed.step(Input::KillSwitch {
        engaged: true,
        now_us: T0,
    });
    fail(&mut killed, T0 + SEC_US, 0);
    assert!(!killed.flashing(), "kill switch: ignored");

    // A new machine (service start) never flashes.
    assert!(!IntruderMachine::new(threshold(3), true, T0).flashing());
    assert!(!IntruderMachine::new(threshold(3), false, T0).flashing());
}

/// ITA31 (test 2): each of `Disarm`, `Lock{false}`, `SessionGone` and `KillSwitch{true}`
/// clears the flash (with or without a siren); releasing the kill switch does not restore it.
#[test]
fn test_ita31_clearing_inputs_end_the_flash() {
    let clearing = [
        ("disarm", Input::Disarm),
        (
            "unlock",
            Input::Lock {
                locked: false,
                now_us: T0 + 50 * SEC_US,
            },
        ),
        (
            "session gone",
            Input::SessionGone {
                now_us: T0 + 50 * SEC_US,
            },
        ),
        (
            "kill switch",
            Input::KillSwitch {
                engaged: true,
                now_us: T0 + 50 * SEC_US,
            },
        ),
    ];
    for (name, input) in clearing {
        // After the siren ended (Watching, flashing).
        let mut m = flashing_after_siren();
        assert!(m.flashing(), "{name}: flashing before");
        let s = m.step(input);
        assert_eq!(s.action, None, "{name}: no siren to stop");
        assert!(!m.flashing(), "{name}: clears the flash after the siren");

        // While the siren plays.
        let mut m = fired();
        m.step(Input::RingStarted);
        assert!(m.flashing(), "{name}: flashing while ringing");
        let s = m.step(input);
        assert!(
            matches!(s.action, Some(Action::StopRing(_))),
            "{name}: the siren is stopped"
        );
        assert!(!m.flashing(), "{name}: clears the flash during the siren");
    }

    let mut m = flashing_after_siren();
    m.step(Input::KillSwitch {
        engaged: true,
        now_us: T0 + 50 * SEC_US,
    });
    m.step(Input::KillSwitch {
        engaged: false,
        now_us: T0 + 60 * SEC_US,
    });
    assert!(
        !m.flashing(),
        "releasing the kill switch does not restore it"
    );
}

/// ITA31 (test 2): `Lock{true}`, `LockReadFailed`, `Tick` (including a Q1 expiry of a new
/// partial count), `Arm` and a non-firing `LockScreenFailure` keep the flash.
#[test]
fn test_ita31_other_inputs_keep_the_flash() {
    let mut m = flashing_after_siren();
    m.step(Input::Lock {
        locked: true,
        now_us: T0 + 41 * SEC_US,
    });
    assert!(m.flashing(), "Lock{{true}} keeps it");
    m.step(Input::LockReadFailed);
    assert!(m.flashing(), "LockReadFailed keeps it");
    m.step(Input::Tick { mono_ms: 50_000 });
    assert!(m.flashing(), "Tick keeps it");
    m.step(Input::Arm {
        now_us: T0 + 42 * SEC_US,
        mono_ms: 51_000,
    });
    assert!(m.flashing(), "Arm while armed keeps it");
    let s = fail(&mut m, T0 + 43 * SEC_US, 52_000);
    assert_eq!(outcome(&s), FailureOutcome::Counted { count: 1 });
    assert!(m.flashing(), "a counted failure keeps it");
    let s = m.step(Input::Tick {
        mono_ms: 52_000 + PARTIAL_COUNT_EXPIRY_MS,
    });
    assert!(s.expired, "the partial count expired (Q1)");
    assert_eq!(m.count(), 0);
    assert!(m.flashing(), "a Q1 expiry never resets the flash");
    // Ring events while Watching change nothing.
    m.step(Input::RingStarted);
    m.step(Input::RingEnded {
        now_us: T0 + 700 * SEC_US,
    });
    m.step(Input::RingStartFailed {
        now_us: T0 + 700 * SEC_US,
    });
    assert!(m.flashing(), "stray ring events keep it");
}

/// ITA32 (test 3): re-arm while flashing: after `RingEnded`, `threshold` failures fire again
/// (`StartRing`); the flash stays on through the second siren and its end.
#[test]
fn test_ita32_rearm_while_flashing_fires_again_and_keeps_the_flash() {
    let mut m = flashing_after_siren();
    let mut last = Step::default();
    for i in 1..=3_u64 {
        last = fail(&mut m, T0 + (40 + i) * SEC_US, 50_000 + i * 1_000);
        assert!(
            m.flashing(),
            "flashing between the two alarms (failure {i})"
        );
    }
    assert_eq!(outcome(&last), FailureOutcome::Fired);
    assert_eq!(last.action, Some(Action::StartRing));
    assert!(m.flashing(), "the second fire keeps it");
    m.step(Input::RingStarted);
    assert_eq!(m.phase(), Phase::Ringing);
    assert!(m.flashing(), "the second siren keeps it");
    m.step(Input::RingEnded {
        now_us: T0 + 100 * SEC_US,
    });
    assert!(m.flashing(), "the end of the second siren keeps it");
}

/// ITA32 (test 4): `needs_lock_polling` is true while flashing with count 0 in `Watching`
/// (so an unlock can be observed), false once disarmed, false under the kill switch.
#[test]
fn test_ita32_needs_lock_polling_while_flashing() {
    let m = flashing_after_siren();
    assert_eq!((m.phase(), m.count()), (Phase::Watching, 0));
    assert!(m.needs_lock_polling(), "flashing, count 0, Watching");

    let mut m = flashing_after_siren();
    m.step(Input::Disarm);
    assert!(!m.needs_lock_polling(), "disarmed");

    let mut m = flashing_after_siren();
    m.step(Input::KillSwitch {
        engaged: true,
        now_us: T0 + 50 * SEC_US,
    });
    assert!(!m.needs_lock_polling(), "kill switch");

    let mut m = fired();
    m.step(Input::RingStartFailed {
        now_us: T0 + 4 * SEC_US,
    });
    assert!(
        m.needs_lock_polling(),
        "flashing without a siren still polls the lock"
    );
}

/// Whether `input` is one of the four clearing inputs of §2b.2.
fn clears_flash(input: Input) -> bool {
    matches!(
        input,
        Input::Disarm
            | Input::Lock { locked: false, .. }
            | Input::SessionGone { .. }
            | Input::KillSwitch { engaged: true, .. }
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// ITA31 (test 5): over any input sequence, `flashing` implies `armed && !kill_switch`;
    /// it becomes true only on a step that gives `Fired`; it becomes false only on one of the
    /// four clearing inputs. Sequences start from a firing prefix, so the flash is exercised.
    #[test]
    fn test_ita31_flashing_properties_over_any_sequence(
        n in 1_u64..=10,
        prefix_fires in any::<bool>(),
        inputs in proptest::collection::vec(any_input(), 0..80),
    ) {
        let mut m = armed_locked(n);
        if prefix_fires {
            fire(&mut m, n as u8, T0, 0);
            prop_assert!(m.flashing(), "the firing prefix flashes");
        }
        for input in inputs {
            let before = m.flashing();
            let s = m.step(input);
            let after = m.flashing();
            if after {
                prop_assert!(m.armed() && !m.kill_switch(), "flashing while disarmed or killed");
            }
            if !before && after {
                prop_assert_eq!(s.failure, Some(FailureOutcome::Fired), "set without a fire: {:?}", input);
            }
            if before && !after {
                prop_assert!(clears_flash(input), "cleared by {:?}", input);
            }
            if s.failure == Some(FailureOutcome::Fired) {
                prop_assert!(after, "a fire always flashes");
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// GitHub #839 — the phone-set threshold (architect spec
// `AI/architect_spec_intruder_threshold_phone.md` §3.3, D-4; test contract §10 tests 15 to
// 22; matrix ITA66)
// ---------------------------------------------------------------------------------------

/// ITA66 (test 15): the getter reports the threshold in use; `set_threshold` returns whether
/// the value changed.
#[test]
fn test_ita66_threshold_getter_and_set_reports_change() {
    for n in [1_u64, 5, 10] {
        assert_eq!(
            IntruderMachine::new(threshold(n), false, T0).threshold(),
            threshold(n)
        );
    }
    let mut m = armed_locked(5);
    assert_eq!(m.threshold(), threshold(5));
    assert!(!m.set_threshold(threshold(5)), "same value: no change");
    assert_eq!(m.threshold(), threshold(5));
    assert!(m.set_threshold(threshold(7)), "a new value is a change");
    assert_eq!(m.threshold(), threshold(7));
    assert!(!m.set_threshold(threshold(7)));
    assert!(m.set_threshold(threshold(1)));
    assert_eq!(m.threshold(), threshold(1));
}

/// ITA66 (test 16, D-4): threshold 5 with 4 counted, set to 3 → count 2 and nothing happens;
/// the next failure fires.
#[test]
fn test_ita66_lowered_threshold_already_reached_fires_at_next_failure() {
    let mut m = armed_locked(5);
    for i in 1..=4_u64 {
        let s = fail(&mut m, T0 + i * SEC_US, i * 1_000);
        assert_eq!(outcome(&s), FailureOutcome::Counted { count: i as u8 });
    }
    assert!(m.set_threshold(threshold(3)));
    assert_eq!(m.count(), 2, "count = threshold - 1");
    assert_eq!(m.phase(), Phase::Watching, "the change itself never fires");
    assert!(!m.flashing(), "the change itself never flashes");
    let s = fail(&mut m, T0 + 5 * SEC_US, 5_000);
    assert_eq!(outcome(&s), FailureOutcome::Fired);
    assert_eq!(s.action, Some(Action::StartRing));
    assert_eq!(m.phase(), Phase::Triggered);
}

/// ITA66 (test 17, D-4): threshold 3 with 2 counted, raised to 5 → the count stays 2;
/// failures 3 and 4 are counted, the 5th fires.
#[test]
fn test_ita66_raised_threshold_keeps_count() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 1_000);
    fail(&mut m, T0 + 2 * SEC_US, 2_000);
    assert!(m.set_threshold(threshold(5)));
    assert_eq!(m.count(), 2, "a raised threshold keeps the count");
    let s3 = fail(&mut m, T0 + 3 * SEC_US, 3_000);
    assert_eq!(outcome(&s3), FailureOutcome::Counted { count: 3 });
    assert_eq!(s3.action, None);
    let s4 = fail(&mut m, T0 + 4 * SEC_US, 4_000);
    assert_eq!(outcome(&s4), FailureOutcome::Counted { count: 4 });
    assert_eq!(s4.action, None);
    let s5 = fail(&mut m, T0 + 5 * SEC_US, 5_000);
    assert_eq!(outcome(&s5), FailureOutcome::Fired);
    assert_eq!(s5.action, Some(Action::StartRing));
}

/// ITA66 (test 18, D-4): count 2, set to 1 → count 0; the next failure fires.
#[test]
fn test_ita66_threshold_one_with_count_fires_next() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 1_000);
    fail(&mut m, T0 + 2 * SEC_US, 2_000);
    assert!(m.set_threshold(threshold(1)));
    assert_eq!(m.count(), 0);
    assert_eq!(m.phase(), Phase::Watching);
    let s = fail(&mut m, T0 + 3 * SEC_US, 3_000);
    assert_eq!(outcome(&s), FailureOutcome::Fired);
    assert_eq!(s.action, Some(Action::StartRing));
}

/// ITA66 (test 19, D-4): while Triggered and Ringing a change keeps the phase and the flash
/// and starts or stops nothing; after `RingEnded` the new threshold applies.
#[test]
fn test_ita66_set_threshold_while_ringing_changes_no_ring() {
    let mut m = armed_locked(3);
    fire(&mut m, 3, T0, 0);
    assert_eq!(m.phase(), Phase::Triggered);
    assert!(m.set_threshold(threshold(5)));
    assert_eq!(
        m.phase(),
        Phase::Triggered,
        "the ring in flight is untouched"
    );
    assert!(m.flashing());
    assert_eq!(m.step(Input::RingStarted), Step::default());
    assert_eq!(m.phase(), Phase::Ringing);
    assert!(m.set_threshold(threshold(2)));
    assert_eq!(m.phase(), Phase::Ringing, "still ringing");
    assert!(m.flashing());
    assert!(m.armed());
    let busy = fail(&mut m, T0 + 10 * SEC_US, 10_000);
    assert_eq!(outcome(&busy), FailureOutcome::Ignored(IgnoreReason::Busy));
    let end_at = T0 + 40 * SEC_US;
    assert_eq!(m.step(Input::RingEnded { now_us: end_at }).action, None);
    assert_eq!(m.phase(), Phase::Watching);
    assert_eq!(m.count(), 0);
    let s1 = fail(&mut m, end_at + SEC_US, 41_000);
    assert_eq!(outcome(&s1), FailureOutcome::Counted { count: 1 });
    let s2 = fail(&mut m, end_at + 2 * SEC_US, 42_000);
    assert_eq!(outcome(&s2), FailureOutcome::Fired, "the new threshold 2");
    assert_eq!(s2.action, Some(Action::StartRing));
}

/// ITA66 (test 20): a change while disarmed survives the arm: threshold 3 set to 6 while
/// disarmed, then armed: five failures are counted, the sixth fires.
#[test]
fn test_ita66_set_threshold_while_disarmed_survives_arm() {
    let mut m = IntruderMachine::new(threshold(3), false, T0);
    assert!(m.set_threshold(threshold(6)));
    assert!(!m.armed(), "a change never arms");
    assert_eq!(
        m.step(Input::Arm {
            now_us: T0,
            mono_ms: 0
        })
        .action,
        None
    );
    m.step(Input::Lock {
        locked: true,
        now_us: T0,
    });
    assert_eq!(m.threshold(), threshold(6));
    for i in 1..=5_u64 {
        let s = fail(&mut m, T0 + i * SEC_US, i * 1_000);
        assert_eq!(outcome(&s), FailureOutcome::Counted { count: i as u8 });
    }
    let s = fail(&mut m, T0 + 6 * SEC_US, 6_000);
    assert_eq!(outcome(&s), FailureOutcome::Fired);
}

/// ITA66 (test 21, D-4): the change keeps the Q1 expiry clock: one failure at mono 0, a higher
/// threshold 9 minutes later, a tick 1 minute after that expires the count.
#[test]
fn test_ita66_set_threshold_keeps_expiry_clock() {
    let mut m = armed_locked(3);
    fail(&mut m, T0 + SEC_US, 0);
    assert_eq!(m.count(), 1);
    assert!(!m.step(Input::Tick { mono_ms: 540_000 }).expired);
    assert!(m.set_threshold(threshold(5)));
    assert_eq!(m.count(), 1);
    let s = m.step(Input::Tick {
        mono_ms: PARTIAL_COUNT_EXPIRY_MS,
    });
    assert!(s.expired, "the clock was not reset by the change");
    assert_eq!(m.count(), 0);
    assert_eq!(m.threshold(), threshold(5));
}

/// One operation of the threshold proptest: an input, or a threshold change.
#[derive(Debug, Clone, Copy)]
enum Op {
    Step(Input),
    Set(u64),
}

fn any_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => any_input().prop_map(Op::Step),
        1 => (1_u64..=10).prop_map(Op::Set),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// ITA66 (test 22): over any interleaving of inputs and `set_threshold`, the count stays
    /// below the threshold in use while Watching; a change never moves the phase, `armed`,
    /// `flashing`, the lock observation or the kill switch, never raises the count, and the
    /// getter always reports the last value set.
    #[test]
    fn test_ita66_count_below_threshold_proptest(
        n in 1_u64..=10,
        armed_at_start in any::<bool>(),
        ops in proptest::collection::vec(any_op(), 0..80),
    ) {
        let mut m = IntruderMachine::new(threshold(n), armed_at_start, T0);
        let mut current = n;
        for op in ops {
            match op {
                Op::Step(input) => {
                    m.step(input);
                }
                Op::Set(t) => {
                    let (phase, armed, flashing, lock, kill, count) = (
                        m.phase(),
                        m.armed(),
                        m.flashing(),
                        m.lock(),
                        m.kill_switch(),
                        m.count(),
                    );
                    let changed = m.set_threshold(threshold(t));
                    prop_assert_eq!(changed, t != current, "set {} after {}", t, current);
                    current = t;
                    prop_assert_eq!(m.phase(), phase);
                    prop_assert_eq!(m.armed(), armed);
                    prop_assert_eq!(m.flashing(), flashing);
                    prop_assert_eq!(m.lock(), lock);
                    prop_assert_eq!(m.kill_switch(), kill);
                    prop_assert!(m.count() <= count, "a change never raises the count");
                    if phase == Phase::Watching && u64::from(count) < t {
                        prop_assert_eq!(m.count(), count, "a count below the new value is kept");
                    }
                }
            }
            prop_assert_eq!(u64::from(m.threshold().get()), current);
            if m.phase() == Phase::Watching {
                prop_assert!(
                    u64::from(m.count()) < current,
                    "count {} >= threshold {current}",
                    m.count()
                );
            }
        }
    }
}
