# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/last-unlock-method`
- **Base (merge-base)**: `90fb6320`
- **Reviewed-Diff-Fingerprint**: `62dd905b9926dc650424128f2b52079e944b41d4a1e14a1014e8ed6146fe9607`
- **Audited Files**: `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_phone_activity.md`, `AI/walkthroughs/496_last_way_of_opening.md`, `Docs/ADMISSION_CRATE.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `crates/admission/src/lib.rs`, `crates/admission/src/unlock_grants.rs`, `crates/admission/tests/unlock_grants_tests.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/src/hwkey_unlock.rs`, `crates/daemon/src/lib.rs`, `crates/daemon/src/main.rs`, `crates/daemon/src/presence/worker.rs`, `crates/daemon/src/proximity/tap_unlock.rs`, `crates/daemon/tests/it/hwkey_unlock_tests.rs`, `crates/daemon/tests/it/last_unlock_tests.rs`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/tap_unlock_notice_tests.rs`, `crates/protocol/src/lib.rs`, `crates/protocol/src/types.rs`, `crates/protocol/tests/last_unlock_tests.rs`, `crates/protocol/tests/wire_exclusivity_tests.rs`, `tests/invariants/src/phone_activity_contract.rs`

## 1. Executive Summary

Full review of step S2 at `35ddd164`, then of the corrections `f6d2884b` (two test files and one matrix row) and `fb16288b` (the same matrix row): `soos-daemon` remembers, in memory, how it last opened the session of each account, and says so to that account for 30 s. No program asks yet.

The production code is sound: no path was found by which the change alters, delays or produces a verdict, tells one account about another, or reveals lost mode or the key mode in its answer. The first pass found one MINOR gap in the tests of ACT11; it is corrected, and so is the one SUGGESTION. No finding is open.

**Merge.** `62a7ce16`, already merged into the branch, and `origin/main` (`90fb6320`) have the same tree. The merge commit changes no file against its first parent, `origin/main` is an ancestor of HEAD, and at `35ddd164` `git diff origin/main HEAD` held only the 29 files of this step (28 without this report). Nothing of main is lost.

**Method.** Reading only. Nothing was built, no test, clippy, format or `cargo deny` was run, and no defect was planted. The statements of the walkthrough about tests that failed first and about earlier reviews were not checked.

**Given by the author, not checked here.** With the time read after the call, planted in both places, both ACT11 tests fail; they pass again with the code restored. Full run on `f6d2884b`: format and clippy clean, 8,409 passed, 7 ignored, 1 failed (`test_camera_device_path_uses_stable_by_id`, GitHub #1027, which depends on the cameras of the PC). `soos-invariants` again on `fb16288b`: 1,782 passed.

## 2. Test Changes (mechanical listing)

- New: `crates/admission/tests/unlock_grants_tests.rs`, `crates/daemon/tests/it/last_unlock_tests.rs`, `crates/protocol/tests/last_unlock_tests.rs`.
- Extended: `hwkey_unlock_tests.rs` (two tests, fixture fields, the new argument of `run`), `tap_unlock_notice_tests.rs` (one test, fixture fields), `wire_exclusivity_tests.rs` (one more request kind), `phone_activity_contract.rs` (three contracts), `tests/it/main.rs` (one module).
- Removed or changed assertions: none. No `ignore`, `should_panic`, tolerance or inline test module is added.

## 3. Deep Reasoning Audit

### Logic & Architecture

- The question falls into the face check: it is routed after `verify_peer_credentials` and before `authorize_auth`, lost mode and the pipeline. PASS.
- The word: `Face` only when no key relay starts; the relay names its factor on its two `Allow` paths only; `without_key` never allows. Refusal, abort, busy relay, permit, elevation services and their aliases note nothing. PASS.
- Table: an older yes never replaces a newer one; a yes dated after the clock of the reader is kept; the age uses `checked_sub`; the seventeenth account evicts the oldest. PASS.
- Old client with the new daemon: nothing changes. New client with an old daemon: index 10 does not decode, the connection closes with a warning, as documented. An untagged frame of kind 10 cannot be read as an event (kinds 0 and 1). PASS.
- Size of the answer: 1 + 32 + 3 + 1 + 1 + 10 = 48 bytes. A verdict byte never starts the marker. A tap notice whose count equals the marker is refused by its structure. PASS.
- Documents: the ADR is one physical line; no other local or remote-tracking branch present in this clone holds a walkthrough 496, and its references are right; 19,862 lines in `crates/daemon/src` (19,730 on main, so 132 added); the figures of the other crates match. PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not touched. Before the answer of an `Allow`: one short decode and one clock read. After it: one short mutex, never held over an await. PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect`, index or unchecked arithmetic in the new production code. A failed clock or a poisoned lock notes nothing or answers "no method", and no verdict depends on it. PASS.

### Test Integrity & Anti-Weakening

- Routing, order of clock, write and note in the dispatcher, sites of writing and reading: pinned by contracts that can fail. The matrix rows name real tests. PASS.
- Time of a tap or an arrival read after `UnlockSession` instead of before: the fakes now wait 5 ms after the time of the call is stored, so the assertions in milliseconds fail on that defect. The wait is far below the 3 s limit of the tap call. PASS (finding 1, corrected).

### Memory, Bounds & Secrets

- 16 accounts, one slot each. An account reads its own slot, root any; the unauthenticated `Status` answer is unchanged; the auth-reserved connection refuses the question. PASS.
- The handler reads neither the lost-mode latch nor the key mode. What a missing method suggests about lost mode is written as a limit. The only new log line is at `debug`, without time or method; the table has no `Debug`. PASS.

### Supply Chain & Automation

- No manifest, lock file, script, unit or workflow is touched. PASS.

### English-Only Policy

- No non-English text, personal data or private link found in the added lines. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR, corrected in `f6d2884b`]** `tap_unlock_notice_tests.rs` and `last_unlock_tests.rs` (ACT11) — "a time read before the call" was compared in whole milliseconds while the fake `UnlockSession` returned within microseconds, so a time read after the call passed nearly always. Both fakes now wait 5 ms.
2. **[SUGGESTION, corrected in `fb16288b`]** `AI/VERIFICATION_MATRIX.md`, row ACT8 — the row claimed more than the test shows. It now names the answers that are tested and says that `PreviewResponse` is not.

## 5. Final Verdict

**VERDICT: APPROVED**
