# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/last-unlock-method`
- **Base (merge-base)**: `b9847b5e`
- **Reviewed-Diff-Fingerprint**: `00dd80dce17f89c42253e57bac96766b9d2da72b47e8c1d9599cbf720d4e9e75`
- **Audited Files**: `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_phone_activity.md`, `AI/walkthroughs/492_last_way_of_opening.md`, `Docs/ADMISSION_CRATE.md`, `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md`, `crates/admission/src/lib.rs`, `crates/admission/src/unlock_grants.rs`, `crates/admission/tests/unlock_grants_tests.rs`, `crates/daemon/src/dispatcher.rs`, `crates/daemon/src/hwkey_unlock.rs`, `crates/daemon/src/lib.rs`, `crates/daemon/src/main.rs`, `crates/daemon/src/presence/worker.rs`, `crates/daemon/src/proximity/tap_unlock.rs`, `crates/daemon/tests/it/hwkey_unlock_tests.rs`, `crates/daemon/tests/it/last_unlock_tests.rs`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/tap_unlock_notice_tests.rs`, `crates/protocol/src/lib.rs`, `crates/protocol/src/types.rs`, `crates/protocol/tests/last_unlock_tests.rs`, `crates/protocol/tests/wire_exclusivity_tests.rs`, `tests/invariants/src/phone_activity_contract.rs`
- **Not audited again (step S1, reviewed before)**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/walkthroughs/489_activity_history_crate.md`, `Cargo.lock`, `Cargo.toml`, `Docs/ACTIVITY_CRATE.md`, `Docs/README.md`, `crates/activity/Cargo.toml`, `crates/activity/src/lib.rs`, `crates/activity/tests/history_tests.rs`, `scripts/candid_review.sh`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

**Scope.** The diff against `origin/main` holds two steps. This report reviews step S2 only: `feat/activity-history..feat/last-unlock-method`, read at `6dbfede8`. Step S1, the crate `soos-activity`, was **not** reviewed again: it has its own approved report on `feat/activity-history`, bound to fingerprint `b7f0ed58…` since the merge of main. Where S2 edits a file of S1, only the edit of S2 was reviewed.

**Merge of main.** After that review, main (`b9847b5e`, setup only) was merged into both branches (`1ab8b604`, `09997d11`). Only the merges were checked then: every added and removed line of the reviewed diff (fingerprint `9fbbacbb…`) is the same, and no line of main is lost. The one conflict outside this report was the order of two entries in `AI/DECISIONS.md`; both are kept whole.

S2 lets `soos-daemon` say how it last opened the session of an account: one method and one time per account, in memory, never served after 30 s. No program asks yet.

The second review followed a first one, which approved the change with five MINOR findings and five NIT. All ten were handled; one part of one NIT was left out on purpose (section 4). Each correction was read against the code and is right, and none adds a new problem. No CRITICAL, MAJOR or MINOR finding remains.

Both reviews were made by **reading only**: nothing was compiled or run. Results given by the author, not checked here:

- Full workspace gate, **before** the corrections: format and clippy clean, 8,361 tests passed, 4 failed. Three (`vpad01`, `dbi20`, battery live update) pass 3 times of 3 alone; `test_camera_device_path_uses_stable_by_id` depends on the cameras of that PC.
- **After** the corrections: `soos-admission`, `soos-protocol` and `soos-daemon` 1,375 passed, `soos-invariants` 1,747 passed, clippy clean on these four. The full workspace gate was not run again.

## 2. Test Changes (mechanical listing)

- New test files: `crates/admission/tests/unlock_grants_tests.rs`, `crates/daemon/tests/it/last_unlock_tests.rs`, `crates/protocol/tests/last_unlock_tests.rs`.
- Extended: `hwkey_unlock_tests.rs` (two tests, two fixture fields, the new argument of `run`), `tap_unlock_notice_tests.rs` (one test, three fixture fields), `wire_exclusivity_tests.rs` (one more request kind), `phone_activity_contract.rs` (three contracts), `tests/it/main.rs` (one module).
- No assertion that existed before the branch is removed or changed. No `ignore`, `should_panic` or tolerance is added, and no inline test module.
- Between the two reviews, assertions of the new tests were only added: a yes dated after the clock of the reader is kept, an older yes never replaces a newer one, `KeyAndFace` and `Fallback` in ACT10, a logind timeout for the arrival in ACT11, and a notice whose count is the marker, a status and a lock state with the face bit in ACT8.

## 3. Deep Reasoning Audit

### Logic & Architecture

- First finding M1: `view` now returns nothing for a yes dated after the time of the reader and keeps the slot; only a slot that is too old is erased. PASS.
- First finding M2: `record` returns early when the slot of the account is newer. An equal time still replaces it. The boot clock never goes back while the daemon runs, so the rule cannot block a slot. PASS.
- The word is the factor that decided: `Face` only when no key relay ran, otherwise what the relay named, on `Allow` only. Refused, aborted and busy relays, permits, gates, previews, events and elevation services note nothing. PASS.
- The time is read before the act on every path, on the boot clock, and noted after it. PASS.
- Access: after the `SO_PEERCRED` rule of `Auth` (own account, root any), under the shared lock-screen quota, before the session policy and the face check; refused on the auth-reserved connection. PASS.
- Wire: kind 10 is appended and the version stays 1. The answer has at most 48 bytes and its own marker. A tap notice whose count equals the marker is refused by its structure, now tested. PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not touched. Before the answer the daemon adds one short decode and one clock read; after it, one short mutex that is never held over an await. PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect`, index or unchecked arithmetic in the new production code. A failed clock or a poisoned lock notes nothing and changes no verdict. No new path answers `Allow`. PASS.

### Test Integrity & Anti-Weakening

- The author planted 18 defects before the corrections: 17 caught, one without effect. That explanation was checked in the code: `run` sets the factor on both of its `Allow` paths, so the initial value of `opened_by` is only a second protection. PASS.
- The statements of the walkthrough about which tests failed first were not checked.

### Memory, Bounds & Secrets

- 16 accounts, one slot each. No `Debug`, log, file or clock in the table. The only new log line is at `debug` and holds no time and no method. PASS.
- The answer depends on the quota, the clock and the slot only. What a missing method suggests about lost mode is written as a limit. PASS.

### Supply Chain & Automation

- No new dependency in S2; no script, unit or workflow is touched by it. PASS.

### English-Only Policy

- No non-English text, personal data or private link found in S2. PASS.

## 4. Detailed Findings & Action Items

1. **[SUGGESTION]** The matrix row ACT8 says "no answer is accepted as another kind", and `PreviewResponse` is not in the test. Leaving it out is acceptable: the daemon never sends it for this request. The row could say "no answer that this request can get".
2. **[SUGGESTION]** The full workspace gate was reported only for the state before the corrections and before the merge of main. The CI of the pull request must be green before the merge, and the pull request should name the four local failures.

## 5. Final Verdict

**VERDICT: APPROVED**
