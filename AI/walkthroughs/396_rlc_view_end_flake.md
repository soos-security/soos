# Walkthrough 396: Stable Write-Stall Case in the Camera View End Test

## Context

`camera_server_tests::test_rlc_view_end_conditions` (matrix row RLC14) failed once in a run of
all 708 tests of the `soos-remote` `it` binary and passed on rerun. The failure was the
`assert_ended_shown` check: the camera state was still `streaming` where `idle` was expected.

## Root Cause

The failing case was "write stall > 2 s", where the reader never reads. The test called
`wait_blocked`, which treated "no new `next_frame` call over two 200 ms real steps" as "a part
write is blocked". A 640x480 noise frame takes longer than that to encode in a debug build on a
loaded machine. The helper then returned while the encode was still running. The test advanced
the virtual clock by `RESPONSE_WRITE_TIMEOUT_MS + 100` before the write began, so the write
timeout had not fired when the test checked the state.

The production code has no race. The write timeout starts when the part write starts, and the
view ends when it fires. Auditor finding B7 (`AI/auditor_constraints_remote_live_camera.md`)
had already named this weakness. Its fix, `wait_write_blocked`, was applied to case F3 (a) but
not to the write-stall case.

Reproduction:

- `wait_blocked` with a 1 ms real window instead of 200 ms failed 10 runs out of 10, with the
  same assertion at the same line (`camera_server_tests.rs:797`, the write-stall case).
- 12 parallel copies of the test on 2 cores failed 1 run out of 36 with the same message.
- 30 isolated runs and 64 runs in 16 parallel copies did not fail.

## Change

- `crates/remote/tests/it/camera_server_tests.rs`, write-stall case:
  `wait_blocked(&h, &spy, 300, 2, 4_000)` became `wait_write_blocked(&h, &spy, 300, 2, 4_000)`.
  Each quiet step now waits a full real `ENCODE_WAIT` (1.5 s), and the bound is still 4 000 ms
  of virtual time. The case also gains the two F3 (a) preconditions. The view must still be
  `streaming`, and `spy.frames_returned() >= view.parts.len() + 2` must hold before the clock
  moves past the write timeout. The step `h.step_ms(100, RESPONSE_WRITE_TIMEOUT_MS + 100)` and
  every end assertion (`assert_ended_shown`, one `camera view ended` line) are unchanged.
- `crates/remote/tests/common/camera.rs`: removed `wait_blocked`, which had no caller left, and
  made the documentation of `wait_write_blocked` self-contained.
- `Docs/REMOTE_COMPANION.md` (section 2f): a note on how the camera suites wait for a blocked
  write.

No assertion was weakened or removed. Test code only.

## Verification

- The fixed test ran 50 times in a row through the build lock with no failure.
- The whole `it` binary ran twice: 708 passed each time.
- `cargo clippy -p soos-remote --all-targets --all-features -- -D warnings`, `cargo fmt --check`
  and `soos-invariants` are clean.
