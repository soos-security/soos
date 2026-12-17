# Candid Review Report

- **Date**: 2026-12-17
- **Target Branch**: `fix/lights-panicked-saving-restore`
- **Base (merge-base)**: `c5b4550d`
- **Reviewed-Diff-Fingerprint**: `5372bc797f605e18a15c24b9760ba8ad88702c424761276cb06fbfb4ba53248f`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/429_lights_panicked_saving_restore.md`, `Docs/LIGHTS_CRATE.md`, `crates/lights/src/lifecycle.rs`, `crates/lights/tests/lifecycle_tests.rs`

## 1. Executive Summary

GitHub #836 (auditor finding P-3 of Part 6): a restore thread that panicked was joined as
`Restore::Failed`, so a saving entry was never spent and the 5 s idle retry could write the
device flash again. The diff splits `restore_all` into a thin production wrapper and
`run_restores` (thread spawn, join and panic classification, with the per-device restore as a
closure), adds the pure `panicked_verdict`, the `entry_saves` helper, a per-thread
`saving_seen: AtomicBool` that `restore_device` sets before any write, and a doc-hidden test seam
`restore_pass_for_test`. A panicked saving entry now yields `SavingUnverified` (fixed WARN, then
`feed_guard` spends it outside the threads); any other panicked entry stays `Failed`. Five new
`test_ita62b_*` tests; no existing test touched. No CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing from the frozen patch:
- Test files touched: `crates/lights/tests/lifecycle_tests.rs` only, appended hunk (`@@ -1543,3 +1543,138 @@`), 135 added lines, 0 removed.
- Removed or changed assertions / `#[test]`: none (the patch has 11 removed lines, all in `crates/lights/src/lifecycle.rs`).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.

No existing test changed (acceptance line 3 holds). The new tests are additive.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Index alignment: `run_restores` uses `pos` for `items`, `seen`, `hints`, `spent` and `all`. All
  three callers build `items` one per record device in order (`recover_once_with` loops
  `0..record.devices.len()`; `deactivate_with` uses the activation items as before; the seam maps
  `all`). The old code already relied on `all.get(pos)` in `restore_device`. PASS.
- `saving` definition: `restore_device` computes `current mode auto-saves || stored mode
  auto-saves`; the join-side classification is `saving_seen || entry_saves(stored mode)`. The flag
  is stored right after the same expression, before `saving && spent` and before the first
  `encode_update_mode`/`send`, so a panic after any write is always classified saving. A
  stored-non-saving entry whose panic happens before the device read wrote nothing, so `Failed`
  (retry) is correct. PASS.
- Spawn failure stays `Failed` (nothing ran). PASS.
- `recover_once_with` overrides `Vanished` after `run_restores`; `feed_guard` runs after the
  override, as before. PASS (see MINOR 1 for the log ordering).
- Activations: `deactivate_with` still passes `spent = &[]`, so the activation's own restore
  always writes; a panic there now spends the id, which only makes the later idle replays
  read-only, consistent with acceptance line 1. `RESTORE_MAX_AGE_S` untouched. PASS.
- `recover_base_copy` calls `restore_device` on the service thread with a local flag; a panic
  there unwinds to `run`'s `catch_unwind`, which ends the process with exit 1, so there is no
  same-process retry. Behaviour unchanged. PASS.
- Guard update stays outside the threads (Part 6 constraint 5): `feed_guard` is called by the
  callers after the join. No double WARN: `SavingGuard::spend` logs only `memory full`. PASS.

### PAM Concurrency & Deadlines
Not applicable (no change in `crates/pam`). The restore threads keep the same deadline-clipped
I/O; `run_restores` adds no blocking call. The seam computes its own `RESTORE_DEADLINE_MS`
deadline. PASS.

### Panic Safety & Fail-Closed
- No new `unwrap`/`expect`/`panic!`/indexing in production: `get(pos)`, `copied().flatten()`,
  `is_some_and`. The `panic!` calls are inside test closures only. PASS.
- `match panicked_verdict(saving)` maps `Restored` to `Failed` (unreachable arm, fail-safe). PASS.
- Fail direction: the unknown (panic) maps to the conservative "spent, read-only" side for a
  saving entry, never to `Restored` or a record deletion. PASS.

### Test Integrity & Anti-Weakening
- `test_ita62b_panicked_saving_restore_is_spent_and_never_rewritten` would fail against the old
  `unwrap_or(Restore::Failed)` (guard not spent, second pass writes). It also checks zero
  `UPDATEMODE`/`UPDATELEDS`, the record kept and privacy of the log.
- `test_ita62b_panic_after_the_device_read_as_saving_is_spent` uses a non-saving stored mode
  (G502), so it fails against an implementation that ignores `saving_seen`.
- `test_ita62b_panicked_non_saving_restore_keeps_retrying` fails against an implementation that
  spends every panic.
- The seam runs the production `run_restores` and `feed_guard`; it does not reimplement them, so
  the tests exercise the real join path. PASS.

### Memory, Bounds & Secrets
One `AtomicBool` and one `Option<u32>` per record entry (bounded by the record, itself bounded
at 2 MiB / `MAX_CONTROLLERS`). The panic payload is dropped, never logged. WARN text is the
existing fixed constant plus a device index. No file I/O change. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
Code, comments, docs, matrix row and walkthrough are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/lights/src/lifecycle.rs:705-714` — the panicked-saving WARN `light saving
  restore not repeated` is emitted inside `run_restores`, before `recover_once_with` overrides a
  no-hint entry to `Vanished` (`lifecycle.rs` ~1755). For a vanished saving entry whose thread
  panicked, the log says "not repeated" although the entry ends `Vanished` and is not spent.
  Unreachable today (no panic path) and harmless (log only); optional: skip the WARN when the
  hint is `None`, or log it where the final result is known.
- **[SUGGESTION]** `crates/lights/src/lifecycle.rs:726-761` — `restore_pass_for_test` and
  `panicked_verdict` are `pub #[doc(hidden)]` items compiled into the production library rather
  than behind a test feature. This follows the existing precedent (`pending_delays_ms`) and the
  seam is never called by the service, so it adds no panic path; noted for API hygiene only.
- **[SUGGESTION]** `crates/lights/tests/lifecycle_tests.rs:1551` — a `use` declaration placed
  mid-file after the earlier tests; compiles fine, could be merged into the top import block.

## 5. Final Verdict

**VERDICT: APPROVED**
