# Walkthrough 321 — A suspend during a face consensus never ends in Allow

- **Date**: 2026-12-10
- **Issue**: GitHub #532 (review finding G203-01, tracking #477; no backlog id) — **Branch**: `fix/consensus-suspend-gap`
- **Matrix criteria**: CSG1–CSG8
- **ADR**: 2026-12-10 "A Face Consensus Interrupted by a System Suspend Never Returns `Allow`"

## 1. Context

`run_face_consensus` (shared by PAM `Auth` and presence auto-unlock) bounds its run with `RequestDeadline`, whose
clocks (`CLOCK_MONOTONIC` and `Instant`) stop while the system is suspended. A run frozen after two passing
captures therefore kept its budget after resume. The inference in flight at freeze time finished after thaw on a
pre-suspend image of the owner, `aggregator.decision()` returned `Allow`, and nothing read a clock in between. A
stale driver buffer published after thaw with a fresh stamp was a second path. The presence boot-clock check only
covered the gap between `Allow` and the unlock call.

## 2. Change

- `crates/daemon/src/pipeline.rs`: `current_boot_nanos()` reads `CLOCK_BOOTTIME`.
- `crates/daemon/src/consensus.rs`:
  - `MAX_SUSPEND_GAP_NS` (50 ms) and the pure rule `suspend_gap_exceeded`. Only a boot clock that ran ahead of
    the monotonic clock is a suspend. A boot clock that went backwards fails closed.
  - `ConsensusContext::boot_clock`. A private `SuspendGuard` reads both clocks when the run starts. It checks
    them at the top of every iteration and right after every inference returns, before the capture is recorded,
    so before any `Allow`. A gap stops the run as `Pending`. `decided` also turns an `Allow` of a suspended run
    into `Pending` as a backstop. A clock read failure aborts the run (`Unavailable` / `InternalError`).
- `crates/daemon/src/dispatcher.rs`: `boot_clock_fn` field (default `current_boot_nanos`), test hook
  `with_boot_clock_fn`, passed to the `Auth` consensus.
- `crates/daemon/src/presence/worker.rs`: the worker passes its existing `boot_clock_fn` to the consensus.
- Docs: `Docs/DAEMON.md` §6.2, `AI/ARCHITECTURE.md` (request state matrix notes), ADR, matrix.
- Deferred (separate camera hardening, overlaps CAMV-02): the V4L2 driver timestamp in `BufferMeta`, and
  reopening the stream after a suspend gap in `crates/camera-v4l`.

## 3. Tests

`crates/daemon/tests/consensus_suspend_gap_tests.rs` (new, 12 tests). A suspend is simulated by advancing an
injected boot clock (real `CLOCK_BOOTTIME` plus an offset) from the extractor hook, which runs during an
inference, while the monotonic clock is left alone. The tests cover the gap rule and its boundaries, a suspend
during the final and the second inference (both priorities), a steady boot clock, a boot clock failure, PAM
`Auth` through the dispatcher, and a presence scan (`NoMatch`, no unlock call). With the rule forced to `false`, 5
of them fail: the rule boundaries, the second and final inference cases, the dispatcher suspend case and the
presence case.

The three test files that build a `ConsensusContext` directly (`presence_consensus_tests.rs`,
`presence_wake_settle_consensus_tests.rs`, `consensus_face_too_close_tests.rs`) gained the new field
(`boot_clock: current_boot_nanos`). This is a setup-only change and no assertion changed.

## 4. Verification

- `cargo nextest run -p soos-daemon --all-features`: 1002 passed, 2 skipped.
- Full gate: `cargo fmt --all -- --check` and `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  clean. `cargo test --locked --workspace --all-targets --all-features`: 5560 passed, 0 failed, 6 ignored. Two earlier
  runs on a heavily loaded host each stopped on a timing test outside this change
  (`soos-ring` `test_rng_restore_on_every_end_reason`, and `denial_timing_oracle_tests`); both pass when run
  alone and in the final full run. `cargo deny --locked check`: advisories, bans, licenses and sources ok.

## 5. Candid Review Follow-up

The candid review (MINOR) noted that `SuspendGuard::suspended` read the monotonic clock before the boot clock,
like `start`: a worker thread preempted for more than 50 ms between the two reads of a check would see a fake
suspend and fail a legitimate face login closed. `suspended` now reads `CLOCK_BOOTTIME` first, then
`CLOCK_MONOTONIC`; `start` keeps monotonic first. Any delay between two reads now counts as monotonic time and
shrinks the measured gap. This opens no bypass: a suspend that lands between the two reads of a check happened
after the last recorded capture, like a suspend right after the check. New contract CSG8
(`test_csg_preemption_between_clock_reads_is_not_a_suspend`): a one-shot 55 ms preemption injected right before
the first boot clock read that follows a monotonic read; with the previous order the run ends `Pending`, now it
allows for both callers. The second review finding (`pipeline::current_boot_nanos` duplicating the private
`presence::worker::boot_nanos`) is left to the presence owners, outside this branch.
