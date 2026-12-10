# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/presence-tally-visibility`
- **Base (merge-base)**: `82d6b73`
- **Reviewed-Diff-Fingerprint**: `7c82069029e66cdbf4297e345df683dfd6e5877f5b8d75183fd5fd1782ff3fba`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/306_presence_tally_visibility.md, Docs/DAEMON.md, crates/daemon/src/presence/account.rs, crates/daemon/tests/presence_account_tests.rs, crates/daemon/tests/presence_candid_review_tests.rs, crates/daemon/tests/presence_followups_pam_conf_tests.rs, tests/invariants/src/lib.rs, tests/invariants/src/presence_tally_visibility_contract.rs

## 1. Executive Summary
GitHub #642: the presence faillock guard now refuses (Undeterminable) a tally `dir` under a path the daemon unit privatises, and in a root-owned sticky shared directory requires the tally file to belong to root or the user. The merge of origin/main only appends this branch's lines (no `-` lines in DECISIONS, VERIFICATION_MATRIX or invariants lib.rs). No CRITICAL or MAJOR finding. Gate: the four daemon presence test binaries (62+9+11+45 tests) pass, clippy `-D warnings` on lib/bins is clean, soos-invariants filter (ptv, daemon_unsafe, matrix_citations, walkthrough, adr) passes 58 tests.

## 2. Test Changes
Touched: presence_account_tests.rs, presence_candid_review_tests.rs, presence_followups_pam_conf_tests.rs, tests/invariants/src/lib.rs, presence_tally_visibility_contract.rs.
- Removed or changed assertion lines (`^-` grep): none. Escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- The three fixtures gain only `.with_private_mount_prefixes(Vec::new())` (setup only, owner-approved, needed because temp trees live under /tmp); the import list in presence_account_tests.rs only gains names. No assertion changed.
- New tests: `test_642_*` (two) and PTV3 contract. They fail against a plausible wrong implementation (no prefix check, no owner check, substring prefix match, missing prefix in the const).

## 3. Deep Reasoning Audit
### Logic & Architecture
Tried: `/tmpfoo` vs `/tmp` (Path::starts_with is component-wise, PASS); missing default `/run/faillock` (not privatised, still Absent, PASS); sticky dir with another uid's tally (refused via fstat on the opened fd after O_NOFOLLOW, no TOCTOU, PASS); uid threaded from `check` to `check_tally` (PASS). Owner is checked before the flock/read. PASS.
### PAM Concurrency & Deadlines
No change in `crates/pam`. PASS.
### Panic Safety & Fail-Closed
No unwrap/expect/indexing in production (`&tally_owners[..]` is a full-range slice). Every new refusal path yields Undeterminable/None, never usable. PASS.
### Test Integrity & Anti-Weakening
See section 2. The owner-rule test cannot create a root-owned sticky dir, so it tests the reader directly; the `own_uid != 0` branch is skipped under root, acceptable. PASS.
### Memory, Bounds & Secrets
No new allocation, no logging. PASS.
### Supply Chain & Automation
No Cargo, CI or scripts change. PASS.
### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `crates/daemon/src/presence/account.rs` `tally_dir_state` — the prefix match is lexical: a root-controlled `faillock.conf` `dir` such as `/var/run/user/...` (symlink alias of `/run`) or one with `..` components is not caught. Only root can write that file, so this is not an attack surface; optionally normalise or document.

## 5. Final Verdict
**VERDICT: APPROVED**
