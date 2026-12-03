# Candid Review Report

- **Date**: 2026-12-04
- **Target Branch**: `fix/push-carry-flush`
- **Base (merge-base)**: `e81ad54`
- **Reviewed-Diff-Fingerprint**: `ca860a0496f84d7a5bb25571697f9492824f7feb13ab4ab08c8087f3e1989fdc`
- **Audited Files**: `crates/remote/src/push.rs`, `crates/remote/src/lib.rs`, `crates/remote/tests/push_server_tests.rs`, `Docs/REMOTE_COMPANION.md`, `AI/walkthroughs/288_push_carry_flush.md`

Static review only.

## 1. Executive Summary

After the rebase onto `origin/main` (which merged #610 and #697), `git diff origin/main...HEAD` contains only the GitHub #603 carry-flush change: `push.rs` (+40/-2: import, `carry_flush_ms` field, `send_carry`, `next_wake` entry, dispatcher arming and flush branch), the `PUSH_CARRY_FLUSH_MS` constant in `lib.rs`, one appended test in `push_server_tests.rs`, one docs line and walkthrough 288. Nothing from main is reverted (the only removed lines are the two edited import/doc lines of this change) and `websession.rs` / `server.rs` are untouched. The dispatcher cannot spin: the flush clears its timer before sending and the loop head re-arms it (now + 15 min) only while a carry exists; the flush runs after the scheduler `take_due` branch so a due summary merges the carry first. Retry-pending endpoints are skipped and keep their carry. No `unwrap`/`expect` in production, English only, no existing test modified, longest idle after a possible carry in existing tests is 600 s (< 900 s). No CRITICAL or MAJOR issue.

## 2. Findings

1. **MINOR (RESOLVED)** - Flushes bypass the scheduler budget like retries; the doc comment and walkthrough now state that explicitly.
2. **MINOR** - `carry_flush_ms` is armed only when `None`, so a carry re-folded after a fresh failure keeps the old deadline and may be re-flushed sooner than 15 min later. Bounded, harmless.
3. **MINOR (RESOLVED)** - The flush now runs after `take_due`, so a due summary takes the carry instead of two back-to-back pushes.
4. **MINOR** - `record_failure` runs on each failed flush; the audit line fires only on the `delivery_failing` transition, so no audit noise every 15 min. Acceptable.
5. **SUGGESTION** - A permanently Rejected/Refused endpoint is re-sent every 15 min (4/h) until a new summary or unsubscribe; consider dropping the carry on `Rejected`.
6. **SUGGESTION** - The new test does not cover skip-when-retry-pending or a failed flush re-arming 15 min later.

**VERDICT: APPROVED**
