# Walkthrough 406 — Deterministic clock for the eye-state timeline mock

- **Date**: 2026-12-12
- **Issue**: flaky `test_dbi18_timeline_mock` after PR #808 (GitHub #680) — **Branch**:
  `fix/eye-state-timeline-flake`
- **Spec**: `AI/architect_spec_eye_state_timeline_clock.md`
- **Matrix criteria**: DBI18 (updated, with a note)
- **Number**: 401 to 405 were taken by parallel branches, so this walkthrough is 406.

## 1. Context

`test_dbi18_timeline_mock` failed on the macOS CI runner with "restart starts the timeline again".
The test drove a `(150 ms OPEN, 150 ms CLOSED, 1 ms OPEN)` timeline with real `thread::sleep` and
expected CLOSED after a 200 ms sleep, which only holds while the elapsed time stays inside the
150..300 ms window. On a slow or overcommitted runner the sleep overshoots by more than 100 ms and the
mock answers OPEN. The cause is the mock reading `Instant::now()` directly: the test could not control
time. Widening the sleeps would only move the threshold.

## 2. Change

- `MockEyeStateEstimator` (`crates/inference-ort/src/mock.rs`) gets a private time source,
  `TimelineClock::Wall` (the existing behaviour) or `TimelineClock::Manual`. The timeline origin is the
  clock reading of the first call after construction or `restart`, on either clock, so the semantics
  are unchanged.
- New: `new_manual_timeline(phases)` (the same timeline on a manual clock starting at zero) and
  `advance(Duration)` (saturating; no effect on a wall-clock or constant mock). `new_timeline`,
  `new_constant`, `restart`, `set_fail_next` and `calls` are unchanged.
- No production path builds the mock; no `unwrap`, `expect` or unchecked arithmetic was added.

## 3. Test contract

`test_dbi18_timeline_mock` keeps every assertion and message; only its time source changed:

| Old | New |
|---|---|
| `MockEyeStateEstimator::new_timeline(vec![(150, OPEN), (150, CLOSED), (1, OPEN)])` | `MockEyeStateEstimator::new_manual_timeline(vec![(150, OPEN), (150, CLOSED), (1, OPEN)])` |
| `std::thread::sleep(Duration::from_millis(200));` (twice) | `mock.advance(Duration::from_millis(200));` |
| `std::thread::sleep(Duration::from_millis(150));` | `mock.advance(Duration::from_millis(150));` |
| `std::thread::sleep(Duration::from_millis(50));` | `mock.advance(Duration::from_millis(50));` |

The doc comments of the test and of the file gained one sentence about the clock. Two tests were
added: `test_dbi18_manual_timeline_starts_at_the_first_call` (time advanced before the first call does
not count; the 150 ms boundary is exact) and `test_dbi18_wall_timeline_follows_wall_time` (the default
timeline still follows wall time, checked with a lower bound only, and `advance` never moves it).

## 4. Other users of the timeline

`crates/daemon/tests/it/presence_intent_tests.rs` builds `double_blink()` and `single_blink()` with
`new_timeline`. They stay on the wall clock on purpose: the daemon intent burst reads the mock inside
its inference job and judges the gesture on the camera capture timestamps (`CLOCK_MONOTONIC` of the
mock camera), and no test code runs between burst frames to advance a manual clock. Their margins are
wide: each phase lasts 200 ms against a 10 ms frame poll, and the 400 ms onset gap sits inside the
accepted 150..600 ms; the negative tests pass on any timing failure. The remaining sensitivity of the
positive DBI20 test is the production rule `MAX_FRAME_GAP_MS` (100 ms) of `soos-intent`, which a
test must not relax. No other crate uses the mock.

## 5. Verification

- `cargo test -p soos-inference-ort --all-features` and the daemon `presence_intent` tests, through
  the shared build lock.
- `test_dbi18_timeline_mock` and the two new tests, 20 runs each in a loop.
- `cargo clippy --all-targets --all-features -- -D warnings` on the touched crates, `cargo fmt`, and
  `soos-invariants`.
