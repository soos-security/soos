# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/rlc-view-end-flake`
- **Base (merge-base)**: `31883fb1` (rebased onto #800; the reviewed patch is byte-identical to the pre-rebase review at `e660b7a5`, and #800 touches no `crates/remote`, `Docs/REMOTE_COMPANION.md` or walkthrough 396 file)
- **Reviewed-Diff-Fingerprint**: `901168a717ea681c8d763f0f522f7f8bbd01b09163a334a92c48d172ce8caa73`
- **Audited Files**: `AI/walkthroughs/396_rlc_view_end_flake.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/remote/tests/common/camera.rs`, `crates/remote/tests/it/camera_server_tests.rs`

## 1. Executive Summary

Test-only fix for the flaky write-stall case of
`camera_server_tests::test_rlc_view_end_conditions`. The case now waits for a blocked part write
with the existing `wait_write_blocked` helper (each quiet step lasts a full real `ENCODE_WAIT`,
1.5 s) instead of `wait_blocked` (two 200 ms real quiet steps), and checks two preconditions
before the virtual clock moves past the write timeout. The now unused `wait_blocked` helper is
removed. No production file is touched. No assertion is weakened; the case gains two
assertions. No findings that block the merge.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `crates/remote/tests/common/camera.rs`,
  `crates/remote/tests/it/camera_server_tests.rs`.
- Removed check (line 120 of the patch): `assert!(elapsed < max_ms, "the view loop never
  blocked")`, inside the deleted `wait_blocked` helper. Justified: the helper is deleted because
  it has no caller left (`grep -rn "wait_blocked\b" crates tests` finds only
  `wait_write_blocked`), and the replacement `wait_write_blocked` carries the same bound,
  `assert!(elapsed < max_ms, "the part write never blocked")`, called with the same
  `max_ms = 4_000`.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline test modules changed: none.
- Added checks in the write-stall case: state is `streaming` before the stall bound, and
  `spy.frames_returned() >= view.parts.len() + 2`. Both strengthen the case.
- Unchanged: `h.step_ms(100, RESPONSE_WRITE_TIMEOUT_MS + 100)`, `assert_ended_shown(&h, &spy)`
  (final `idle` state), `check_ended_line(&capture, &mut ended, 1)`.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Timing bound. `RESPONSE_WRITE_TIMEOUT_MS = 2000` (`crates/companion-http/src/lib.rs:30`).
  `wait_write_blocked(300, 2, ...)` returns after at most two quiet steps once the write has
  begun, so at most about 600 ms of virtual time runs on the write timer during the wait: the
  `streaming` precondition cannot be broken by the wait itself (600 < 2000). After the wait the
  test advances `RESPONSE_WRITE_TIMEOUT_MS + 100`, which alone exceeds the timeout once the write
  has begun. PASS.
- Scenario: the encode is still running when the helper would return. Each quiet step now
  requires no new `next_frame` call over a full real 1.5 s, the same guard that already
  stabilised F3 (a) (auditor B7). The walkthrough's 1 ms reproduction confirms the root cause
  sits in the real-time window. PASS.
- Precondition `frames_returned >= parts + 2`: the reader never reads after `shown_view`, so
  `view.parts` is fixed; the check is identical to F3 (a) and holds whenever a write is blocked
  with one frame buffered. If it fails, the old test would also have been unable to reach a
  write stall, so it adds no new false failure. PASS.
- `view` (previously `_view`) is still bound until the end of the block, so the client socket
  stays open and the case is not turned into a client-close case. PASS.

### PAM Concurrency & Deadlines

Not affected: no file under `crates/pam`. PASS.

### Panic Safety & Fail-Closed

No production code changed (all paths under `AI/`, `Docs/` and `crates/remote/tests/`). PASS.

### Test Integrity & Anti-Weakening

- The end condition, the final idle state and the ended log line check are unchanged.
- The wait keeps a hard bound: `wait_write_blocked` panics after 4 000 ms of virtual time
  (at most about 14 steps of 1.5 s real time); if the view never ends, `assert_ended_shown`
  fails. PASS.
- Ran the test 3 times through the build lock: 3 passed (6.6 s to 8.8 s each).

### Memory, Bounds & Secrets

No new allocation, logging or secret handling. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. PASS.

### English-Only Policy

All added text is English; the patch has no non-ASCII character. Walkthrough number 396 is
unique. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/remote/tests/it/camera_server_tests.rs:804` — the
  `frames_returned >= parts + 2` precondition does not by itself prove a blocked write (a buffered
  frame plus an encode in progress would also satisfy it); it is the same check as F3 (a) and the
  real guard is the 1.5 s quiet window. No change required.

## 5. Final Verdict

**VERDICT: APPROVED**
