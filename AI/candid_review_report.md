# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `feat/intruder-vignette` (GitHub #743 part 2, PR #750; re-review after the merge of `origin/main` in `45b863fe`)
- **Base (merge-base)**: `6fd174da`
- **Reviewed-Diff-Fingerprint**: `5ae5f8a3a7fc5d4aee65e2ae15dace88915a0400ab71d376e0b4e4f05a240b86`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_intruder_alarm.md`, `AI/auditor_constraints_intruder_alarm_2.md`,
  `AI/walkthroughs/320_intruder_alarm_vignette.md`, `Docs/INTRUDER_CRATE.md`,
  `Docs/LOCKSCREEN_WIDGET.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/intruder/src/alarm_signal.rs`, `crates/intruder/src/lib.rs`,
  `crates/intruder/src/state_file.rs`, `crates/intruder/tests/alarm_signal_tests.rs`,
  `crates/remote/src/audit.rs`, `crates/remote/src/intruder.rs`, `crates/remote/src/main.rs`,
  `crates/remote/src/server.rs`, `crates/remote/tests/common/intruder.rs`,
  `crates/remote/tests/intruder_light_tests.rs`,
  `tests/invariants/src/intruder_alarm_contract.rs`
  (`AI/plan_evaluator_report.md` is excluded from the fingerprint by the script.)

## 1. Executive Summary

Re-review of the full PR content against the new `main` after the merge commit `45b863fe`. The
merge does not change the PR's production code: since the PR's previous base (`42cb8d8a`),
`main` only touched `crates/remote/src/config.rs`, `crates/remote/tests/config_tests.rs` and
`crates/remote/tests/setup_render_tests.rs` in the crates this PR changes, none of which
intersect the intruder engine, the light, or the `server.rs` / `main.rs` wiring. The two
conflicted documents were resolved without loss or duplication: `AI/DECISIONS.md` has the same
209 ADR entries as `origin/main` plus one indented PR 2 amendment under the existing ADR
"Intruder Alarm: Local Lock-Screen Trigger … `soos-intruder` Crate"; `AI/VERIFICATION_MATRIX.md`
gains exactly the five rows ITA26–ITA30 (3971 → 3976 lines) right after ITA25, with no
duplicated row ID in the file and no conflict marker anywhere in `AI/` or `Docs/`.
Walkthrough 320 is unique (main's walkthroughs continue at 321 and later). No CRITICAL or MAJOR
finding.

## 2. Test Changes

Mechanical listing on `target/candid_diff.patch`:
- Test files touched: `crates/intruder/tests/alarm_signal_tests.rs` (new),
  `crates/remote/tests/intruder_light_tests.rs` (new), `crates/remote/tests/common/intruder.rs`
  (rig extended with the light hook), `tests/invariants/src/intruder_alarm_contract.rs` (new
  `test_ia2_*` contracts).
- Removed or changed assertions (`^-` with `assert`/`#[test]`/…): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none in code; the only
  hit is prose in the architect spec (the 1-or-2-clears tolerance of test 8(h), narrowed to
  exactly 2 by auditor constraint C9).
- Inline test modules: new `#[cfg(test)] mod tests` in `crates/intruder/src/state_file.rs`
  (fsync counter, ITA27) and `mod light_tests` in `crates/remote/src/intruder.rs` (closed flag
  and final-clear race, ITA27).
- `common/intruder.rs`: the only removed line is the atomics import, widened with `AtomicU64`;
  no helper behaviour was weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: a late `sync_light` after the server exit re-showing the vignette. `sync_light` reads
  `closed` and computes `desired` under the `light_shown` mutex, and `clear_light_final` sets
  `closed` under the same mutex: no show after the final clear (unit race test with a barrier,
  200 rounds). PASS.
- Tried: an engine abort or `engine_failed` leaving the file in `ringing`. `close_light()` runs
  on both terminal engine paths, and `serve` calls `clear_light_final()` unconditionally after
  `finish_ring`. PASS.
- Tried: a find-my ring showing the vignette. `desired` needs `Phase::Ringing` and
  `RingOwner::Intruder`. PASS.
- Tried: a forged `until` far in the future. `is_live` caps the window at `started + 35 000` ms.
  PASS.
- Interaction with `main`: `ring_runtime_dir(uid)` (owner and 0700 validation shared with the
  ring), `ServerState::file_owner_uid` and `IntruderWiring` are unchanged on `main`; the new
  `light` field is set in the only `IntruderWiring` construction in `serve` and in the unit
  test rig. PASS.
- `write_state` refactor into `write_atomic_owned`: same directory check, same
  `O_EXCL|O_NOFOLLOW` 0600 temp file, same uid and mode re-check, fsync of file and directory
  kept for `Synced` (pinned by the ITA27 fsync counter). PASS.

### PAM Concurrency & Deadlines
Not touched (no change under `crates/pam`). PASS.

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing in production hunks; poisoned mutexes are recovered with
  `PoisonError::into_inner`; a serialization failure maps to `StateFileError::Io`.
- A light failure never changes the alarm (ITA28). The vignette is display-only; no path
  reaches an unlock or `PAM_SUCCESS`. PASS.

### Test Integrity & Anti-Weakening
No assertion removed or changed. The new tests fail against plausible wrong implementations
(a missing cap, a missing final clear, an fsynced signal, a show after close). PASS.

### Memory, Bounds & Secrets
- Parse bounded to 256 bytes with `deny_unknown_fields`; the written document is under 128
  bytes.
- The new audit line `intruder alarm light failed` carries no path, errno, time or account and
  is rate-gated. The signal file holds only a version, a flag and two wall-clock times. PASS.

### Supply Chain & Automation
No `Cargo.toml`, `Cargo.lock`, `deny.toml`, workflow or script change. PASS.

### English-Only Policy
All code, comments and documents in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/intruder.rs:409` (called from `:473` and `sync_light`) —
  `FileLight` performs a synchronous file write from async context (the constructor, the engine
  tick and the phone routes). Bounded (runtime tmpfs, no fsync, auditor constraint C11), so
  acceptable; the PR 3 RGB adapter must not reuse this pattern for a slow device.
- **[SUGGESTION]** `crates/remote/tests/intruder_light_tests.rs` — adds one more integration
  test binary to `soos-remote` while GitHub #671 plans to consolidate them into `tests/it`;
  fold it in with that split.
- **[SUGGESTION]** `AI/plan_evaluator_report.md` — the PR replaces `main`'s per-PR plan
  evaluator report with its own; expected for this per-PR report, noted only so nobody reads it
  as lost content.

## 5. Final Verdict

**VERDICT: APPROVED**
