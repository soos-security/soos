# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/ring-camera-status-flakes`
- **Base (merge-base)**: `f8dc22fd` (rebased onto #804, intruder 2b)
- **Reviewed-Diff-Fingerprint**: `7bf7c61f6db54c7bd9fc369e5dc1e900ed9fedaec5c436261d66031a4ceae055`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_ring_camera_status_flakes.md`, `AI/walkthroughs/398_ring_camera_status_flakes.md`, `Docs/CAMERA_V4L_CRATE.md`, `Docs/RING_CRATE.md`, `crates/camera-v4l/src/mock.rs`, `crates/camera-v4l/tests/camera_status_tests.rs`, `crates/ring/src/supervisor.rs`, `crates/ring/tests/supervisor_tests.rs`

## 1. Executive Summary

This is the third review of the branch. The previous review approved the branch at fingerprint
`a028ba08…` on merge-base `d6e197e2`, after the fixup that answered the first review's findings.
Since then:

- The branch was rebased onto `f8dc22fd` (#804, intruder 2b), which also used walkthrough 397.
- The commit `672c568b` renumbers this branch's walkthrough to 398.

This review checks the rebase and the renumbering. The substance of the change is unchanged:

- `soos-ring`: every supervisor wait is bounded by an absolute `ClockTime`
  (`Clock::wait_signal_until`), which closes a lost wake-up that could delay the deadline and the
  restore.
- `soos-camera-v4l` mock: `push_frame` ends the warm-up, and one `transition` lock serializes
  every readiness decision of the capture thread with the test hooks.

## 2. Test Changes

Mechanical listing over `target/candid_diff.patch`:

- Test files touched: `crates/camera-v4l/tests/camera_status_tests.rs`, `crates/ring/tests/supervisor_tests.rs`.
- Removed or changed assertions: **none**.
- New escape hatches: **none**.
- Inline `mod tests` changes: **none**.
- Additions only: `test_mock_pushed_frame_readiness_survives_the_capture_warmup` (RCSF3) and
  `test_rng_deadline_seen_when_the_clock_moves_before_the_wait` (RCSF1). The two previously flaky
  tests are unchanged. Compared with the previous review, the only test change is the comment
  reference to walkthrough 398.

## 3. Deep Reasoning Audit

### Rebase and renumbering

- **Equivalence**: the added and removed lines of the branch diff over `crates/`, `Docs/`, the
  spec and the walkthrough, with merge-base `f8dc22fd`, are identical to the previously approved
  diff (merge-base `d6e197e2`, HEAD `937d5f66`) once `397` is replaced by `398`. The same holds
  for the lines this branch adds to `AI/DECISIONS.md` and `AI/VERIFICATION_MATRIX.md`. No code
  changed in the rebase. PASS.
- **No stale flake reference**: no "walkthrough 397" referring to the flakes remains. The 398
  references are in:
  - the ADR "Ring Supervisor Waits on an Absolute Clock Bound";
  - the matrix section `ring-camera-status-flakes`;
  - the spec and the walkthrough file `AI/walkthroughs/398_ring_camera_status_flakes.md`;
  - `Docs/RING_CRATE.md` and `Docs/CAMERA_V4L_CRATE.md`;
  - the comments in `mock.rs`, `supervisor.rs` and both test files.

  PASS.
- **Intruder references intact**: the remaining 397 references belong to #804:
  - the intruder Part 2b amendment at `AI/DECISIONS.md:211`;
  - matrix rows ITA31 and ITA33;
  - the file `AI/walkthroughs/397_intruder_flash_until_disarm.md`.

  This branch's diff contains no `397` in `AI/DECISIONS.md` or `AI/VERIFICATION_MATRIX.md`, and
  it does not touch `crates/intruder` or `crates/remote`. PASS.
- **Walkthrough numbering**: `397_intruder_flash_until_disarm.md` and
  `398_ring_camera_status_flakes.md` are distinct, sequential files. PASS.

### Logic & Architecture

- The code is unchanged from the previous review:
  - an absolute bound on the ringing wait, the idle wait and `sleep_on_clock`;
  - an `until` already in the past returns `false` at once, and the loop then ends or ticks, so
    there is no busy loop;
  - the idle bound uses saturating addition;
  - an early wake-up never counts as a timeout;
  - every end reason still goes through `end()`, which restores the sinks.

  PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is untouched. N/A, PASS.

### Panic Safety & Fail-Closed

- New locks recover a poisoned lock with `PoisonError::into_inner`. No `unwrap`, `expect` or
  indexing was added in production code. PASS.

### Concurrency (mock camera locking)

- Unchanged from the previous review:
  - wherever both are held, `transition` is taken before `active_error` or `last_activity`;
  - `notify_activity` releases `last_activity` before it takes `transition`;
  - no sleep and no frame generation happens under `transition`.

  PASS.

### Test Integrity & Anti-Weakening

- The new tests are unchanged and discriminating. The ring test catches a relative-wait
  regression, and the camera test catches the warm-up withdrawal. I did not build in this round,
  on the coordinator's instruction. The coordinator runs the tests; the previous round ran both
  crates green on identical code. PASS.

### Memory, Bounds & Secrets

- No new allocation, no logging, no secrets. PASS.

### Test-only hooks

- `ManualClock` and its hooks are behind `mock-audio`, which is enabled from dev-dependencies
  only. PASS.

### Supply Chain & Automation

- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. N/A.

### English-Only Policy

- All additions, including the renumbering commit, are in English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/camera-v4l/src/mock.rs` (`set_starved`): this one is carried over from
  the previous review. `set_starved(true)` still runs without the `transition` lock. A publish
  that the capture thread decided just before the flag was set can make the mock ready again for at
  most one frame interval, until the next iteration withdraws it. This affects the test double
  only, and no current test hits it.

## 5. Final Verdict

No CRITICAL, MAJOR or MINOR finding. The rebase is faithful, and the renumbering is complete
without touching #804's references.

**VERDICT: APPROVED**
