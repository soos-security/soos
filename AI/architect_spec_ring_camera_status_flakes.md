# Architect Spec: Ring Supervisor and Mock Camera Status Flakes

Branch `fix/ring-camera-status-flakes`, walkthrough 397, matrix section `ring-camera-status-flakes`.

## 1. Ring supervisor: absolute wait bound

**Flake.** `soos-ring::supervisor_tests::test_rng_restore_on_every_end_reason` failed in CI with
`timed out waiting for: phase Idle` (`crates/ring/tests/common/mod.rs:185`, 10 s real ceiling).

**Root cause (production).** `Worker::event_loop` read `now`, computed the relative timeout
`min(deadline, next_tick) - now`, and then called `Clock::wait_signal(signal, timeout)`, which
re-anchored the timeout on the clock as read at the start of the wait. A clock move between the two
readings pushed the wake-up past the tick and the deadline by the size of the move. On the test
`ManualClock` a test thread that advances by the whole duration in that window leaves the
supervisor waiting for a virtual instant that never comes: the ring never ends, the level is never
restored. On `SystemClock` the same window delays the wake-up by the preemption time (a late
deadline, a late re-assert tick). `sleep_on_clock` (restore retries) had the same shape.

**Types.**

- `Clock::wait_signal_until(&self, signal: &Signal, until: ClockTime) -> bool` (required): `true`
  when the signal was raised, `false` once the clock reached `until`. The bound is absolute.
- `Clock::wait_signal(&self, signal, timeout)` becomes a provided method:
  `wait_signal_until(signal, now() + timeout)`. Its contract and tests are unchanged.
- `ManualClock` (feature `mock-audio`, tests only) gains two test hooks:
  `advance_at_next_wait(by)` (advances at the very start of the next wait, before the wait reads
  the clock: the deterministic form of the window) and `is_waiting()`.

**Worker.** The ringing wait uses `wait_signal_until(min(deadline, next_tick))`; the idle wait uses
`now + IDLE_WAIT`; `sleep_on_clock` waits until its absolute target.

**Invariants.** RNG-S1 (restore on every end) and RNG-S2 (the supervisor alone enforces the
duration) now hold whatever the scheduling. No new allocation, no new lock, no `unwrap`.

**Test (red first).** `test_rng_deadline_seen_when_the_clock_moves_before_the_wait`: ring 30 s,
wait until the supervisor blocks, arm `advance_at_next_wait(30 s)`, advance one re-assert interval;
the ring must end `TimedOut` and be restored. Red before the fix (10 s timeout, same message as CI).
