# Walkthrough 398: Ring Supervisor and Mock Camera Status Flakes

## 1. Ring Supervisor: Lost Wake-Up Before a Wait

### Context

`soos-ring::supervisor_tests::test_rng_restore_on_every_end_reason` failed in CI (nextest) with
`timed out waiting for: phase Idle` at `crates/ring/tests/common/mod.rs:185` (`Rig::wait_idle`,
2 ms polls, 10 s real ceiling). The test normally takes milliseconds, so the ring had really
missed its end.

### Root Cause

The bug was in the production supervisor (`crates/ring/src/supervisor.rs`). `Worker::event_loop`
read the clock, computed `min(deadline, next_tick) - now`, and passed that relative timeout to
`Clock::wait_signal`. The wait then read the clock again and waited `timeout` from that second
reading. When the clock moved between the two readings, the wake-up moved past the re-assert tick
and the deadline by the same amount.

In the test, the `TimedOut` case advances the `ManualClock` by the whole duration right after the
start returns, and the `PlaybackFailed` case advances one interval after the last kill without
waiting. If that advance lands in the window, the supervisor waits for a virtual instant that no
one will ever reach: no `TimedOut`, no playback restart, no restore, and the test hits its 10 s
ceiling. On the production `SystemClock` the same window only makes the deadline and the tick late
by the preemption time, but the guarantee "the supervisor alone ends the ring on time" should not
depend on scheduling. `sleep_on_clock` (restore retries) had the same shape.

Reproduction:

- A 3 ms sleep at the start of `ManualClock::wait_signal` (local probe, not committed) made the test
  fail every time, with the 10 s timeout at `common/mod.rs:185`.
- The new regression test (below) failed before the fix with exactly the CI message,
  `timed out waiting for: phase Idle`, after 10 s.
- 200 runs 8-way parallel on 2 cores and 400 runs 16-way parallel on 1 core, both next to busy
  loops, did not fail: the window is a few instructions wide.

### Change

- `Clock::wait_signal_until(signal, until: ClockTime)` is the new required method; the bound is
  absolute. `wait_signal(signal, timeout)` is now a provided method on top of it, with the same
  contract.
- `Worker::event_loop` waits until `min(deadline, next_tick)` when ringing and until
  `now + IDLE_WAIT` when idle; `sleep_on_clock` waits until its target. A clock move can only
  shorten a wait.
- `ManualClock` (feature `mock-audio`) gains `advance_at_next_wait(by)` and `is_waiting()`, so a
  test can put a clock move exactly in that window.
- New test `test_rng_deadline_seen_when_the_clock_moves_before_the_wait` (matrix RCSF1).
- `Docs/RING_CRATE.md` section 3, ADR 2026-12-12 "Ring Supervisor Waits on an Absolute Clock
  Bound", spec `AI/architect_spec_ring_camera_status_flakes.md`.

No existing test or assertion changed.

### Verification

- `test_rng_restore_on_every_end_reason`: 60 sequential runs through the build lock, then 400 runs
  16-way parallel pinned to 2 cores next to 4 busy loops: no failure.
- The regression test: 60 sequential runs and 200 stressed runs, no failure.
- The whole `supervisor_tests` binary: 40 runs 8-way parallel on 2 cores next to 2 busy loops, no
  failure. All `soos-ring` test binaries, `clippy -D warnings` and `soos-invariants` are green.

## 2. Mock Camera: Pushed-Frame Readiness Withdrawn by the Warm-Up

### Context

`soos-camera-v4l::camera_status_tests::test_mock_camera_status_reports_injected_error_and_recovery`
failed once on a `main` CI run (48976435213) at `camera_status_tests.rs:189:5` with
`left: Starting, right: Ready`. The whole binary finished in 0.03 s, so the 2 s wait loop had not
timed out: it had seen `Ready` and exited, and the assertion right after it read `Starting`.

### Root Cause

`MockCameraManager::push_frame` (`crates/camera-v4l/src/mock.rs`) set the ready flag but did not
end the warm-up. The test builds a default mock (20 warm-up frames at 30 fps), injects an error,
clears it and pushes a frame while the capture thread is still warming up. On its next tick, the
thread stored `ready = false` and stayed not ready until the warm-up ended, about 0.7 s later.
The status therefore went `Ready` (push) → `Starting` (next tick) → `Ready` (end of warm-up). The
wait loop and the assertion each call `status()`, and a tick landing between the two calls made the
assertion fail. The error back-off branch had a narrower window of the same kind: it read the
injected error and withdrew readiness in two separate steps.

Reproduction: 400 runs of the original test, 16-way parallel on 2 cores next to busy loops, did not
fail (the window is the few microseconds between two `status()` calls). The new regression test
holds the status for 300 ms after a push and failed 50 runs out of 50 before the fix.

### Change

- `push_frame` ends a warm-up in progress, as the wake frame of `notify_activity` already did.
- A transition lock serializes the capture thread's readiness withdrawals (error back-off, warm-up
  tick) with `set_error`, `push_frame` and the wake frame. Sleeps stay outside the lock;
  `notify_activity` releases its activity guard before it takes the lock, so the lock order is the
  same everywhere.
- New test `test_mock_pushed_frame_readiness_survives_the_capture_warmup` (matrix RCSF3).
- `Docs/CAMERA_V4L_CRATE.md` (camera status section) and spec section 2.

No existing test or assertion changed.

### Verification

- The original test: 60 sequential runs through the build lock, then 400 runs 16-way parallel on
  2 cores next to 4 busy loops: no failure. The regression test: 60 sequential and 200 stressed
  runs, no failure.
- The whole `camera_status_tests` binary: 40 runs 8-way parallel on 2 cores next to 2 busy loops,
  no failure. All `soos-camera-v4l` test binaries, `clippy -D warnings`, `soos-invariants` and the
  `push_frame` consumer `soos-daemon` `presence_absence_arm_tests` are green.
