# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/presence-tally-visibility`
- **Base (merge-base)**: `92c34ed`
- **Reviewed-Diff-Fingerprint**: `39f63d825660b97632761633ae385b50e56ff488e7a7d49684e088dd0bce777e`
- **Audited Files**: `crates/daemon/src/presence/account.rs`, `crates/daemon/tests/presence_account_tests.rs`, `crates/daemon/tests/presence_candid_review_tests.rs`, `crates/daemon/tests/presence_followups_pam_conf_tests.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/presence_tally_visibility_contract.rs`, `Docs/DAEMON.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/306_presence_tally_visibility.md`

## 1. Executive Summary

Round 2. The round-1 finding (owner required to be root only, while `pam_faillock` fchowns the tally to the user) is fixed: `check_tally` now takes the uid and allows `[0, uid]` in a shared sticky directory; the owner is read from the opened file's metadata (fstat, no TOCTOU). The privatised-prefix refusal is checked before any filesystem access, matches whole components, and the missing default `/run/faillock` stays "no tally". No regression found. Gate: presence_* daemon tests green (62/9/11/45), clippy `-D warnings` clean, soos-invariants ptv/matrix_citations/walkthrough/adr green (53).

## 2. Test Changes (mechanical listing)

- Removed or changed assertions in the patch: none (no `-` line with assert, `#[test]`, proptest or should_panic).
- New escape hatches (`#[ignore]`, should_panic, tolerance): none.
- Three fixtures (`presence_account_tests.rs`, `presence_candid_review_tests.rs`, `presence_followups_pam_conf_tests.rs`) gain `.with_private_mount_prefixes(Vec::new())`: setup only, no assertion changed; owner-approved; needed because their tally trees live under `/tmp`.
- New tests: `test_642_tally_dir_under_a_privatised_prefix_is_undeterminable` (re-enables the real prefixes, covers all five, whole-component case), `test_642_tally_owned_by_another_uid_in_a_shared_directory_is_refused` (root-or-user accepted, other uid refused, missing tally zero records), PTV3 invariant tying the list to the unit file and asserting `main.rs` never calls the hook.

## 3. Deep Reasoning Audit

### Logic & Architecture
Tried: user-owned tally in shared dir (accepted, matches fchown); other account's pre-created tally (refused, Undeterminable, fail-closed); private dir (no owner check, unchanged); `/tmpfoo` (not matched); missing dir under private prefix (refused before lookup, intended). PASS.

### PAM Concurrency & Deadlines
Daemon-side guard only; `crates/pam` untouched. PASS.

### Panic Safety & Fail-Closed
No unwrap/expect/indexing in production; `&tally_owners[..]` is a full slice. Every new failure maps to `Undeterminable`. PASS.

### Test Integrity & Anti-Weakening
The owner test cannot create a root-owned sticky dir, so it exercises the reader; the `check_tally` wiring (uid passed, `SharedSticky` branch) is not covered end to end (see SUGGESTION). PASS.

### Memory, Bounds & Secrets
Owner check precedes lock and read; bounded read unchanged; nothing logged. PASS.

### Supply Chain & Automation
No Cargo/CI/script changes. PASS.

### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/daemon/src/presence/account.rs` (`tally_dir_state`) — the prefix match is lexical (`starts_with`), so a configured `dir` such as `/var/../tmp/x` or a path reaching a privatised mount through a symlinked parent is not caught. Low risk: `faillock.conf` is root-owned. Optionally normalise or document.
- **[SUGGESTION]** `crates/daemon/tests/presence_account_tests.rs` — no end-to-end test of the `SharedSticky` branch of `check_tally` (needs root); acceptable and documented in the test comment.

## 5. Final Verdict

**VERDICT: APPROVED**
