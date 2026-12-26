# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/activity-history`
- **Base (merge-base)**: `92bb60ef`
- **Reviewed-Diff-Fingerprint**: `7b42ad44e189851ec6d3867f6d5969710e58b682a0ca3bd4e35d06de45c6a011`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_phone_activity.md`, `AI/walkthroughs/489_activity_history_crate.md`, `Cargo.lock`, `Cargo.toml`, `Docs/ACTIVITY_CRATE.md`, `Docs/README.md`, `crates/activity/Cargo.toml`, `crates/activity/src/lib.rs`, `crates/activity/tests/history_tests.rs`, `scripts/candid_review.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/phone_activity_contract.rs`

## 1. Executive Summary

Fresh review of the whole branch after the merge of main (`92bb60ef`, merge commit `f94d35fe`), then of the correction `45a37362`. The merge is clean: nothing is lost from either side. The crate does what its rules say in every sequence traced by hand.

The review of `f94d35fe` asked for changes for one MINOR finding: the documents said that three missed readings do not empty the history, but three misses already last 20 s, the whole limit, before any delay. The correction keeps the limit of 20 s and promises no number of misses. It changes two documents and two test comments; no code and no assertion changed. Every remaining place that speaks of missed readings was read, and all agree with the code. No CRITICAL, MAJOR or MINOR finding remains.

**Not run**: no cargo command (build, tests, clippy, `cargo deny`), no Layer 1 script, no mutation or model test. The code, tests and contracts were read only. Run: `git` comparisons, `scripts/candid_subagent.sh --prepare`, `scripts/check_branch_name.sh` and `scripts/sync_issue.py --check` (both pass).

## 2. Test Changes (mechanical listing)

- Test files in the patch: `crates/activity/tests/history_tests.rs` (new), `tests/invariants/src/phone_activity_contract.rs` (new), `tests/invariants/src/lib.rs` (one list entry and one module added).
- No assertion is removed or changed against `origin/main`. No `ignore`, `should_panic`, tolerance or inline test module is added.
- Removed lines of the patch: two sentences and the `BUSINESS_CRATES` line, each replaced by the same text with the new crate.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Merge: for each of the 18 files, the added and removed lines against main are the same before and after the merge, and the set of files is the same. Both new components are in the matrix (one-shape logo, history of locks), and the decision register has the lines of main plus one. PASS.
- Against the new main: walkthrough number 489 is used once; 47 business crates match the list in the code; `REMOTE_SOOS_DEPS` (15), the family list (11) and the daemon line count (19,730) are still what the spec states. PASS.
- Traced: yes at the exact limits of its window, own yes before and after the reading, reuse on the next unlock, lock after a joined unlock (dates stay in order), removal by age and by number, sleep in the four pairs of states, session change, clocks going back. PASS.
- Missed readings with real timing: the first wording was wrong; the matrix (ACT3), the spec (3.3, ACT3, ACT5, section 14) and the test comments now give the limit in time only, as the code does. PASS.

### PAM Concurrency & Deadlines

- `crates/pam` and the daemon are not touched; nothing depends on the new crate. PASS.

### Panic Safety & Fail-Closed

- No index, `unwrap` or `expect` in `src/lib.rs`; every time subtraction saturates. No verdict can depend on the crate. PASS.

### Test Integrity & Anti-Weakening

- The tests pin each limit on both sides. The 20 s limit is tested at the limit and 1 ms after it. The two contracts would fail on a new dependency, a `Debug` or another consumer. The correction changes two comments of the tests and no assertion. PASS.

### Memory, Bounds & Secrets

- 64 events, one window, one own yes and one session id, which the caller must bound. No `Debug` on the history, its view or its events. No personal data, home path or private link in the patch. PASS.

### Supply Chain & Automation

- No new external dependency; `Cargo.lock` gains only the entry of the crate. `scripts/candid_review.sh` only gains the crate in its list. PASS.

### English-Only Policy

- No non-English text found. PASS.

## 4. Detailed Findings & Action Items

- Corrected in `45a37362`: **[MINOR]** "three missed readings do not empty the history" was not true in use (ACT3, spec 3.3 and section 9, a test comment).
- The two suggestions of the review of `f94d35fe` are answered in the pull request: `Refs #921` is written by hand, and the section "Build cost" says what was measured and what was not.

1. **[SUGGESTION]** Pull request text — its check results date from before this merge of main. Replace them with those of the full test run on the final commit.

## 5. Final Verdict

**VERDICT: APPROVED**
