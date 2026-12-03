# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/evidence-retention`
- **Base (merge-base)**: `7ec7725`
- **Reviewed-Diff-Fingerprint**: `cb588c2da0ffd601c9f2febd54d09ff09e45cf78d02ff59708529b31fd35ee80`
- **Audited Files**: `crates/daemon/src/dispatcher.rs`, `crates/daemon/src/main.rs`, `crates/daemon/src/pipeline.rs`, `crates/daemon/tests/evidence_retention_tests.rs`, `crates/evidence-store/src/lib.rs`, `crates/evidence-store/src/store.rs`, `crates/evidence-store/tests/retention_enforcement_tests.rs`, `AI/walkthroughs/279_evidence_retention_enforcement.md`, `Docs/DAEMON.md`, `Docs/EVIDENCE_STORE_CRATE.md`

Static review only (no build or test execution).

## 1. Executive Summary

The change adds `rotate_retention_today`, a startup pass, an hourly blocking-pool task and a retention call on the refused-write path, and prunes partitions dated more than one day in the future. The date arithmetic is correct, there are no panic paths, no blocking work on Tokio workers (both callers of `store_evidence_capture` run inside `spawn_blocking`), and no lock is held across the retention calls. Only new test files were added; no existing test was modified; added content is English and ASCII. No CRITICAL or MAJOR issue found.

## 2. Findings

1. **MINOR** `crates/evidence-store/src/store.rs` (rotate_retention, `from_future`): a backward clock step (NTP correction, manual fix) of more than one day deletes legitimately captured evidence dated ahead. This is the intended trade-off of #528 but is irreversible; consider documenting it explicitly (the doc comment only mentions "stepped forward").
2. **MINOR** `crates/daemon/src/main.rs:~159-173`: the periodic task is detached and not tracked by the shutdown drain used for `evidence_writes`; at shutdown a pass may be cut mid-`remove_dir_all`. Harmless (idempotent, resumes next pass) but inconsistent with the #310 drain approach. The `JoinError` from `spawn_blocking` is silently ignored (`let _`), so a panic in a pass is not logged.
3. **SUGGESTION** `crates/daemon/tests/evidence_retention_tests.rs`: three of the five tests are source-text greps (`fn_body` on `"\n}\n"`, `contains(...)`), which are brittle to refactors and do not prove runtime behavior (task actually scheduled, refused write rotating). Acceptable as invariants, but a behavioral test of the refused-write path would be stronger.
4. **SUGGESTION** `crates/evidence-store/src/store.rs` (`rotate_retention_today`): the success path still calls `rotate_retention(&snap_res.date)` while `FUTURE_PARTITION_TOLERANCE_DAYS` pruning is based on the snapshot's own date; consistent because both use the same wall clock, no action required.

Verified with no finding: date math (`age_days > retention_days`, future delta `> 1`, `saturating_sub`, i64 conversions) has no off-by-one; no `unwrap`/`expect` in production code; the `flock` is taken only inside `rotate_retention` and the `daily_counts` mutex is taken after the `flock` work without nesting inside the store's own locks (the dispatcher call happens after `store_frame_snapshot_with_headroom` returned); logs carry only counts and error text, no paths of frames, embeddings or credentials.

**VERDICT: APPROVED**
