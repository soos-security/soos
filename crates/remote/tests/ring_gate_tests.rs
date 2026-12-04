//! Cooldown and hourly cap of the find-my-PC ring (GitHub #678, spec
//! `AI/architect_spec_remote_ring.md` section 7, matrix RNG8, invariant RNG-S10). Pure: the gate
//! takes explicit times, nothing here waits; the 3,600 s window is synthetic arithmetic.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::time::Duration;

use tokio::time::Instant;

use soos_remote::ring::{GateRefusal, RingGate};
use soos_remote::{
    MAX_RINGS_PER_HOUR, RING_COOLDOWN_MS, RING_HOURLY_WINDOW_S, RING_RESTORE_DEADLINE_MS,
    RING_SESSION_CHECK_MS,
};

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn test_rng_remote_constants() {
    assert_eq!(RING_COOLDOWN_MS, 10_000);
    assert_eq!(MAX_RINGS_PER_HOUR, 12);
    assert_eq!(RING_HOURLY_WINDOW_S, 3_600);
    assert_eq!(RING_SESSION_CHECK_MS, 1_000);
    assert_eq!(RING_RESTORE_DEADLINE_MS, 4_000);
    assert_eq!(
        soos_remote::ring::RingSettings::default().watch_interval,
        ms(RING_SESSION_CHECK_MS)
    );
}

#[tokio::test(start_paused = true)]
async fn test_rng_gate_cooldown_is_anchored_on_the_end() {
    let gate = RingGate::new();
    let now = Instant::now();
    assert_eq!(gate.check(now, None), Ok(()), "no end recorded yet");
    assert_eq!(
        gate.check(now, Some(Duration::ZERO)),
        Err(GateRefusal::Cooldown { retry_after_s: 10 })
    );
    assert_eq!(
        gate.check(now, Some(ms(RING_COOLDOWN_MS - 1))),
        Err(GateRefusal::Cooldown { retry_after_s: 1 }),
        "the remaining time is rounded up"
    );
    assert_eq!(
        gate.check(now, Some(secs(3))),
        Err(GateRefusal::Cooldown { retry_after_s: 7 })
    );
    assert_eq!(
        gate.check(now, Some(ms(RING_COOLDOWN_MS))),
        Ok(()),
        "exactly the cooldown is allowed"
    );
    assert_eq!(gate.check(now, Some(secs(3_600))), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn test_rng_gate_hourly_cap_13th_start_is_refused() {
    let gate = RingGate::new();
    let t0 = Instant::now();
    for i in 0..MAX_RINGS_PER_HOUR as u64 {
        let at = t0 + secs(i * 15);
        assert_eq!(gate.check(at, None), Ok(()), "start {i}");
        gate.record_start(at);
    }
    let after = t0 + secs(MAX_RINGS_PER_HOUR as u64 * 15);
    assert_eq!(gate.check(after, None), Err(GateRefusal::HourlyCap));
    assert_eq!(
        gate.check(t0 + secs(3_599), None),
        Err(GateRefusal::HourlyCap),
        "still inside the window of the first start"
    );
    // The first start leaves the sliding window: one slot is free again, not all of them.
    assert_eq!(gate.check(t0 + secs(3_601), None), Ok(()));
    gate.record_start(t0 + secs(3_601));
    assert_eq!(
        gate.check(t0 + secs(3_602), None),
        Err(GateRefusal::HourlyCap),
        "the second start (t0 + 15 s) still counts"
    );
    assert_eq!(gate.check(t0 + secs(3_616), None), Ok(()));
    // Long after everything: empty again.
    assert_eq!(gate.check(t0 + secs(100_000), None), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn test_rng_gate_refusals_burn_no_budget() {
    let gate = RingGate::new();
    let t0 = Instant::now();
    for i in 0..50 {
        assert!(
            gate.check(t0, Some(secs(1))).is_err(),
            "cooldown refusal {i}"
        );
    }
    for i in 0..(MAX_RINGS_PER_HOUR as u64 - 1) {
        gate.record_start(t0 + secs(i));
    }
    for _ in 0..50 {
        assert_eq!(
            gate.check(t0 + secs(100), None),
            Ok(()),
            "check alone never records"
        );
    }
    gate.record_start(t0 + secs(100));
    assert_eq!(
        gate.check(t0 + secs(101), None),
        Err(GateRefusal::HourlyCap),
        "exactly 12 were recorded"
    );
}

#[tokio::test(start_paused = true)]
async fn test_rng_gate_history_is_bounded() {
    // Recording far more than the cap inside the window never grows the history past it: after
    // the first start expires exactly one slot frees up.
    let gate = RingGate::new();
    let t0 = Instant::now();
    for i in 0..200_u64 {
        gate.record_start(t0 + ms(i));
    }
    assert_eq!(gate.check(t0 + secs(1), None), Err(GateRefusal::HourlyCap));
    assert_eq!(
        gate.check(t0 + secs(3_601), None),
        Ok(()),
        "the window slid past every start"
    );
}
