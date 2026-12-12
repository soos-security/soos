# Architect Spec — Deterministic Clock for the Eye-State Timeline Mock

Branch `fix/eye-state-timeline-flake`, walkthrough 406, matrix DBI18 (note). Follow-up of PR #808
(GitHub #680, spec `AI/architect_spec_presence_double_blink.md`).

## 1. Problem

`test_dbi18_timeline_mock` (`crates/inference-ort/tests/eye_state_tests.rs`) drives
`MockEyeStateEstimator::new_timeline(vec![(150, OPEN), (150, CLOSED), (1, OPEN)])` with real
`thread::sleep`. Its two CLOSED checks hold only while the elapsed wall time stays inside the
150..300 ms window; a slow or overcommitted runner (the macOS CI runner) overshoots a 200 ms sleep
and reads OPEN ("restart starts the timeline again"). The mock reads `Instant::now()` directly, so
the test cannot control time.

## 2. Types (`crates/inference-ort/src/mock.rs`)

The timeline gets a private time source:

```rust
enum TimelineClock {
    /// Monotonic wall time since construction (the existing behaviour, the default).
    Wall(Instant),
    /// Virtual time moved only by `advance` (tests that check phase boundaries).
    Manual(Mutex<Duration>),
}
```

`MockEyeStateEstimator` keeps `started: Mutex<Option<Duration>>`, the clock reading of the first call
after construction or `restart`; the elapsed time is `now - started`, so both clocks keep the same
semantics (phases are measured from the first call, the last phase holds, `restart` starts the
timeline again at the next call).

Public API, additive only:

- `new_constant`, `new_timeline`, `restart`, `set_fail_next`, `calls`: unchanged signatures and
  behaviour (`new_timeline` stays on the wall clock).
- `new_manual_timeline(phases: Vec<(u64, EyeOpenness)>) -> Self`: the same timeline on a manual
  clock that starts at zero.
- `advance(&self, by: Duration)`: moves a manual clock forward (saturating); no effect on a
  wall-clock or constant mock.

## 3. Users

- `crates/inference-ort/tests/eye_state_tests.rs::test_dbi18_timeline_mock`: the only test that
  checks a phase *boundary* from test code. It moves to `new_manual_timeline` and `advance`, with
  the same durations and the same assertions.
- `crates/daemon/tests/it/presence_intent_tests.rs` (`double_blink`, `single_blink`): the mock is
  read inside the daemon's intent burst, which judges the gesture on the camera capture timestamps
  (`CLOCK_MONOTONIC` of the mock camera). No test code runs between burst frames, so nothing could
  advance a manual clock, and the gesture must be timed on the same clock as the frames. These
  stay on the wall clock. Their margins: each phase lasts 200 ms against a 10 ms poll, and the
  400 ms onset gap sits inside the accepted 150..600 ms; the negative tests pass on any timing
  failure. The remaining timing sensitivity of the positive DBI20 test is the production rule
  `MAX_FRAME_GAP_MS` (100 ms) of `soos-intent`, which a test must not relax.

## 4. Invariants and audit points

- No production code changes: the mock is test support compiled into the crate, no daemon path
  constructs it.
- No `unwrap`/`expect`; a poisoned lock yields `InferenceError::EyeStateFailed` as today, `advance`
  ignores a poisoned lock (like `restart`). All arithmetic saturates.
- Test contract: every assertion of `test_dbi18_timeline_mock` and its message stay; only the time
  source changes (`new_timeline` → `new_manual_timeline`, `thread::sleep(d)` → `mock.advance(d)`).
  Two additive tests cover the new seam: the manual clock starts at the first call (an `advance`
  before it does not count), and the wall clock still follows wall time (a lower-bound-only check
  that cannot flake).
