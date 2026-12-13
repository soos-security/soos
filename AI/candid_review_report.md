# Candid Review Report

- **Date**: 2026-12-13
- **Target Branch**: `fix/lights-restore-retry-bound`
- **Base (merge-base)**: `ec461395`
- **Reviewed-Diff-Fingerprint**: `da971742f334b0e0825c5c2cd04f6c4d2460c098692c07a161ab2f23ad4b48f3`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_intruder_alarm.md`, `AI/auditor_constraints_intruder_alarm_6.md`,
  `AI/walkthroughs/419_lights_bounded_restore_retry.md`, `Docs/LIGHTS_CRATE.md`,
  `crates/lights/src/lifecycle.rs`, `crates/lights/tests/base_copy_tests.rs`,
  `crates/lights/tests/common/fake_server.rs`, `crates/lights/tests/kbd_tests.rs`,
  `crates/lights/tests/lifecycle_tests.rs`

## 1. Executive Summary

Part 6 of GitHub #743 bounds the idle replays of `soos-lights` (startup `recover_once_with`, the
5 s pending retry, `recover_base_copy`) to at most one saving restore attempt per entry and
process, through a per-process `SavingGuard` (64 ids, then fail-safe saturation), and makes the
keyboard record replay wait while an OpenRGB activation drives a laptop device (R6-2, K8). The
production change is confined to `crates/lights/src/lifecycle.rs` and matches spec Part 6
(revision `1fd12516`) and auditor constraints C1-C18. No flash-wearing loop remains on an idle
path, activations still always write, the test contract of `733af752` is untouched, and
`cargo test --locked -p soos-lights --all-features` is green in this review (every binary `ok`).
No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: `crates/lights/tests/base_copy_tests.rs`, `kbd_tests.rs`,
  `lifecycle_tests.rs`, `common/fake_server.rs`.
- Removed or changed assertions (`^-` lines with `assert`/`#[test]`): **none**. `git diff
  origin/main -- crates/lights/tests | grep '^-[^-]'` is empty: every test change is an addition.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.
- `git diff 733af752 -- crates/lights/tests` is **empty**: the developer and docs commits did not
  touch the red contract (C16).
- Additions: 13 `test_ita62_*` in `lifecycle_tests.rs` (R6-T1 to R6-T12, R6-T17), 2 in
  `base_copy_tests.rs` (R6-T15, R6-T16), 2 `test_ita63_*` in `kbd_tests.rs` (R6-T13, R6-T14), and
  the additive `close_on_controller_read` fake-server knob (default empty, changes no existing
  behaviour). Justified by spec §6.6 and §6.7 (no migration).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Saving restore that never verifies (Legion, `ignore_update_mode`): pass 1 writes the C13 pair
  and returns `SavingUnverified` via `restore_verdict` (`lifecycle.rs:561`); `feed_guard`
  (`:631`) spends the id outside the threads; later passes hit `saving && spent` at `:512-515`
  before any encode or send and return `Held`; `settle` stays silent (`:667`);
  `recover_once_with` returns `Held` (`:1623`) and `after_recovery` backs off 5 s → 300 s
  (`:1695`). PASS.
- Order inside `restore_device`: `shows_snapshot` → `Restored` runs before the hold, so a spent
  entry is resolved read-only and cleared. Stored-mode checks precede the hold (they never write).
  PASS.
- Attempt counting: `first_send_ok` is set only after the first `UPDATEMODE` send returns `Ok`
  and is never reset; a failed first send yields `Failed` (not spent). `restore_verdict(` has one
  production call site; `Restore::SavingUnverified` is constructed only in the verdict mapping
  (`:574`). The "unverified" WARN keeps its previous semantics (only after both passes with no
  I/O error). PASS (C3).
- Saving flag: device mode as read OR stored mode, via `.get(...)` (no indexing). PASS (C4).
- Activation restore: `deactivate_with` passes `&[]` (spent reads `false`), so it always writes
  and only feeds the guard; `deactivate()` uses a fresh, discarded guard. An owner-check failure
  maps to `Failed` (not an attempt). PASS (C6).
- Base copy (F1): the spent check at `:991` precedes `in_base_off_state`, so a spent entry is kept
  whatever the device shows; the early no-I/O return also consults the guard; copy replays call
  `restore_device` with `false` and spend or clear on the outcome. Shared key with the runtime
  record, runtime pass first in each tick, so the same-tick copy replay is held. PASS (C10, C11).
- Mixed record (held saving + failing non-saving): a `Failed` result → `Kept` → 5 s cadence for
  the non-saving entry, the held entry only re-read. PASS (C7).
- `RESTORE_MAX_AGE_S`: `since` preserved across `Kept`/`Held`; no new timer, thread or file. PASS.
- R6-2: `openrgb_laptop` is computed at the replay check after both branches (`:1914`), so in the
  tick an activation ends the replay runs after `active.end()`. PASS (C13).
- `pending_delays_ms` (`:1648`) drives the real `after_recovery`, not a copy of the arithmetic.
  PASS (C8).
- No production `match` on `RecoveryOutcome` outside `lifecycle.rs`; the new variant breaks no
  consumer. PASS.

### PAM Concurrency & Deadlines
Not applicable: no change under `crates/pam`, the auth path or IPC. Restore threads remain
bounded by `RESTORE_DEADLINE_MS`; the guard is never shared with the scoped threads (C5). PASS.

### Panic Safety & Fail-Closed
No `unwrap`/`expect`/`panic!`/`unreachable!`/indexing in the new code;
`spent.get(pos).copied().unwrap_or(false)` and `u64::try_from(..).unwrap_or(u64::MAX)` are total;
the back-off uses `saturating_mul` + `min`. A saturated guard fails safe for the flash (it holds
saving idle replays only; non-saving restores and activation restores are unaffected). PASS.

### Test Integrity & Anti-Weakening
Step 3 listing clean (section 2). The new tests fail against plausible wrong implementations:
without the guard R6-T1/R6-T9 count 6 writes instead of 2; without the shared memory R6-T16
counts 2 instead of 1; without F1 R6-T15 loses the copy entry; a guard that spends on any failure
fails R6-T3/R6-T4/R6-T17. Real-time tests assert upper bounds plus generous waits. Run here:
`cargo test --locked -p soos-lights --all-features` (fake loopback OpenRGB server and fake UPower
bus only; no real lights, no system bus, nothing audible), every binary `ok`. PASS.

### Memory, Bounds & Secrets
`SavingGuard` grows only below `SAVING_GUARD_MAX` (64 ids of 64 hex chars); the saturation WARN
fires only on the `false → true` transition. Logs are fixed text plus device index only (no name,
serial, colour or identity hash). Once per state: the HELD WARN is emitted once per spent attempt
(once per process for the idle replays, at most once per activation); held passes are silent.
PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
Code, comments, docs, ADR lines, matrix rows and walkthrough 419 are English; no French text
found in the touched files. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `AI/VERIFICATION_MATRIX.md:3921-3922` — ITA62 and ITA63 are still `⬜ Pending`
  although the implementation and the full contract are green. This matches the workflow order
  (Phase 6 `traceability-agent` flips rows after this review), but the repository convention for
  delivered rows is `✅ Verified` (or `🟡 Implemented` when an owner-hardware check is owed, as
  ITA57-ITA60). Phase 6 should mark ITA62 `✅ Verified` (fully automated) and ITA63 `✅ Verified`
  (or `🟡 Implemented` if a live laptop check is required), citing walkthrough 419. That edit
  changes the reviewed diff, so `scripts/candid_subagent.sh --prepare` and a new review must
  follow before the push.
- **[MINOR]** `crates/lights/src/lifecycle.rs:1025` — the `Restore::Held` arm of
  `recover_base_copy` is unreachable (the copy calls `restore_device` with `spent = false`) and is
  folded with `Failed`, so it would insert into `state.failed` if a future change made it
  reachable. Harmless today; a short comment would state the intent. No action required.
- **[SUGGESTION]** `crates/lights/src/lifecycle.rs:623` — pre-existing P-3 (auditor): a panicked
  restore thread maps to `Failed` and would not spend a saving entry. No panic path exists now;
  recorded only.

## 5. Final Verdict

**VERDICT: APPROVED**
