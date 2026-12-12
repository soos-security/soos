# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/proximity-phone-gate`
- **Base (merge-base)**: `c78499f3`
- **Reviewed-Diff-Fingerprint**: `1816261f1b435fa18b22629fb8ba18f3a0ab7ecf66c2cae2a23031b221551398`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_proximity_gate.md`, `AI/walkthroughs/405_proximity_gate_and_walk_away_lock.md`, `Docs/DAEMON.md`, `Docs/PROXIMITY_CRATE.md`, `crates/admin-cli/src/{args,main,proximity}.rs`, `crates/admin-cli/tests/proximity_status_tests.rs`, `crates/daemon/src/{config,dispatcher,main}.rs`, `crates/daemon/src/presence/{logind,worker}.rs`, `crates/daemon/src/proximity/{gate,locker,mod,monitor,runner,status_file}.rs`, `crates/daemon/tests/it/{main,proximity_gate_tests}.rs`, `crates/presence-core/src/skip_reason.rs`, `crates/proximity/src/{gate,lib,status,walk_away}.rs`, `crates/proximity/tests/it/{gate_tests,main,status_tests,walk_away_tests}.rs`, `tests/invariants/src/{daemon_docs_contract,lib,presence_unlock_contract,proximity_adapter_contract}.rs`

## 1. Executive Summary

This is the second review of the branch. The first review (fingerprint `f45df6cf…`, APPROVED,
with two MINOR findings and three suggestions) was dropped by the rebase onto `bf440886`.

**What the rebase changed.** `git range-diff` shows the four original commits are identical
(`=`). The `crates/` and `tests/` content of those commits is byte-identical to the content
reviewed before. The only upstream commit added is #810, which touches remote push and none of
the reviewed files. The earlier analysis of those four commits therefore still holds (summarized
in section 3).

**What was reviewed in depth this time:**
- `884f5df0`: gate freshness, runner supervisor, and the failure threshold.
- `a36572d2`: the dedicated `ZbusLogind::lock_session`.
- `b42fbdbf`: documentation.

**Result.** Both MINOR findings and suggestion 3 are correctly fixed, and every fix fails closed.
No CRITICAL, MAJOR or MINOR finding remains. Suggestions 4 and 5 were left open, which is fine
for suggestions, and one new suggestion is listed in section 4.

**Tests run through the build lock (all green):**
- `soos-daemon` `--test it`, filtered on `proximity`: 41 tests.
- `soos-daemon` `--test it`, filtered on `presence`: 233 tests.
- `soos-daemon` `--lib`, filtered on `proximity`: 2 tests.
- `soos-invariants`, filtered on `pxy`: 14 tests.
- `soos-invariants`, filtered on `pau`: 19 tests.
- `soos-proximity`, all tests: 48 tests.

Re-bound after a further rebase onto `c78499f3` (#813, which touches only `crates/inference-ort` and its docs). `git range-diff` shows all seven branch commits identical (`=`), so the reviewed code diff is unchanged and the verdict stands.

## 2. Test Changes

**Mechanical listing over the whole patch:**
- No `#[ignore]`, `cfg(any())`, `should_panic` or tolerance escape hatch.
- No inline `mod tests` change.

**Contracts changed by the fix commits (old → new), each checked:**
1. `test_pxy26_hanging_adapter_is_broken_and_bounded`.
   - Before: the ignore notice came after 1 poll.
   - Now: it comes after `UNAVAILABLE_AFTER_FAILURES` (3) polls.
   - Polls 1 and 2 now assert "no notice" and `Refuse(Uncertain)`, and every step is still bounded (`< DEADLINE * 10`, outer timeout of 5 s).
   - Required by the MINOR 2 fix, and stronger than before: it adds the fail-closed check during the threshold window.
2. `test_pxy26_status_file_written_and_removed`.
   - Only the setup changes: 3 failing polls instead of 1.
   - The asserted values (`adapter=off`, `state=uncertain`) are unchanged.
   - Justified.
3. PXY31 (`proximity_adapter_contract.rs`).
   - `locker.rs` must call `.lock_session(` and must not contain the `"LockSession"` literal.
   - `logind.rs` must declare `pub async fn lock_session(&self, id: &SessionId)` and must not contain `manager_session_call`.
   - The "no unlock in locker" check is kept.
   - Stronger than before.
4. PAU (`presence_unlock_contract.rs`).
   - The single allowed `"LockSession"` literal moves from `proximity/locker.rs` to `presence/logind.rs`.
   - The exact-equality count of 1 is unchanged, and the other forbidden literals and the single `"UnlockSession"` site are unchanged.
   - Required by suggestion 3, and minimal.

**New tests:**
- Transient errors (`Timeout`, `Call`, `PoweredOff`, `AdapterMissing`) refuse and never ignore, and a success resets the count.
- A dead runner (panic or return) closes the gate.
- A stale reading refuses.

**Changes from the first review, re-confirmed:**
- PXY21 is widened to the six wiring files and is case-insensitive. The decision points may use only the gate handle.
- `daemon_docs_contract` goes from 13 to 14 entries, which is additive.

No assertion was removed without a stronger replacement.

## 3. Deep Reasoning Audit

### Logic & Architecture

**Freshness (MINOR 1 fix).**
- State, health and update time are packed into one `AtomicU64`: 8 bits for state, 8 bits for health, and 48 bits for `ms + 1`, where 0 means never updated. A reader can therefore never see a mixed pair.
- Out-of-range codes decode to `Uncertain`/`Unknown`, which refuses.
- `inputs_at` returns `Uncertain`/`Unknown` (refuse) when:
  - the runner is marked dead;
  - nothing was ever published;
  - the last reading is older than `GATE_STALE_AFTER_MS` (5 s).
- This also overrides a stale `Off`/`Broken` reading, so a frozen "ignored" state is closed too. That is stricter than the owner's "ignore" rule, but it only applies when the runner has failed.
- Race checked: `mark_runner_dead` against an `update` already in flight. A late store cannot reopen the gate, because `is_fresh_at` checks `dead` first.
- Margin checked: worst-case gap between two runner updates.
  - Lock action 3 s + next poll 3 × 500 ms ≈ 4.5 s, which is below 5 s.
  - A larger gap only causes a temporary refusal (fail closed).
- PASS.

**Supervisor.**
- `supervise_runner` owns the runner `JoinHandle`.
- If the task ends while no stop was requested (a panic or a return), it marks the gate dead, logs one error (`panicked` flag only), and writes the refusing status.
- A stall is detected only after a first fresh publication, is logged once, and the refusing status is written. Recovery is logged once and the status is rewritten.
- Shutdown:
  - `main.rs` sends stop and waits up to 500 ms for the supervisor, which returns when the runner ends.
  - On timeout it aborts both the supervisor and the runner handle.
  - The status file is then removed.
- PASS.

**Threshold (MINOR 2 fix).**
- The `failures` counter is reset by every `Ok(Some)` and every `Ok(None)` poll.
- While `failures < 3`, health reads `Unknown` (treated as working) and the machine reads `Uncertain` (`adapter_unavailable`), so the gate refuses.
- The walk-away timer needs `Working`, so it neither fires nor keeps its away clock during that window.
- `note_health` emits no notice for `Unknown`.
- Only the 3rd consecutive failure maps to `Off`/`Missing`/`Broken` through `health_of`, which is unchanged.
- PASS.

**Unchanged from the first review, re-confirmed:**
- An adapter that answers and reports `Away` or `Uncertain` refuses; absence of the phone is `Ok(None)`, never a BlueZ error.
- An invalid pairing store refuses.
- A refusal maps to `Unavailable`/`PolicyRefused` and then to `PAM_IGNORE`.
- Presence skips before the lid check, the attempt and the camera, and re-checks before `UnlockSession`.
- Configuration is strict (`deny_unknown_fields`, error names the key).

### PAM Concurrency & Deadlines

- `crates/pam` is unchanged.
- The gate check on the auth path is an atomic load plus a monotonic clock read. There is no I/O and no blocking.
- The supervisor is an independent Tokio task with a 1 s ticker.
- PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect` or indexing in the new production code (`STATES.get`/`HEALTHS.get` with refusing fallbacks; `try_from(...).unwrap_or`).
- Every new failure path (dead, stalled, never published, transient error) refuses.
- PASS.

**`lock_session` (suggestion 3 fix).**
- `ZbusLogind::lock_session(id)` hard-codes `"LockSession"`, and the generic `manager_session_call` is gone.
- Nothing in the change can reach an unlock method: `"UnlockSession"` keeps its single pinned site, and `"Unlock"`, `"UnlockSessions"` and `"LockSessions"` stay forbidden.
- The call is bounded by the logind client's call timeout and by the runner's 3 s outer timeout.
- PASS.

### Test Integrity & Anti-Weakening

See section 2. PASS.

### Memory, Bounds & Secrets

- The new logs carry only booleans and static text, with no address, RSSI value, key or session id.
- The status record is still enum-only and written through the same atomic `O_NOFOLLOW` writer.
- PASS.

### Supply Chain & Automation

No manifest, lockfile, CI or script change. N/A, PASS.

### English-Only Policy

The fix commits and docs are in English, and no non-ASCII French characters were found. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/daemon/src/proximity/runner.rs` `supervise_runner`/`publish` and `status_file.rs`
  - **Issue:** the supervisor and the runner can both call `write_status`, which uses one fixed temporary name, so in a rare overlap (the runner recovering at the moment the supervisor writes) one of the two writes fails with a warn.
  - **Impact:** this affects only the status file, never a gate decision, and the next supervisor tick rewrites the file.
  - **Suggested fix:** a per-writer temporary name, or a single writer.
- **[SUGGESTION]** Carried over, not done:
  - `soos-admin status --format json` omits the proximity gate line.
  - A failed walk-away lock is not retried for the same departure (documented in the ADR).

## 5. Final Verdict

The fixes for MINOR 1, MINOR 2 and suggestion 3 are correct and fail closed. The changed
assertions are required and are not weaker. The walk-away lock cannot unlock. No CRITICAL, MAJOR
or MINOR finding remains.

**VERDICT: APPROVED**
