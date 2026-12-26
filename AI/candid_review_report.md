# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/activity-history`
- **Base (merge-base)**: `b9847b5e`
- **Reviewed-Diff-Fingerprint**: `b7f0ed5864d9fca16fc815c792eccf89dfbcb0fd911b66734c355dfe1f0ed3c3`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_phone_activity.md`, `AI/walkthroughs/489_activity_history_crate.md`, `Cargo.lock`, `Cargo.toml`, `Docs/ACTIVITY_CRATE.md`, `Docs/README.md`, `crates/activity/Cargo.toml`, `crates/activity/src/lib.rs`, `crates/activity/tests/history_tests.rs`, `scripts/candid_review.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/phone_activity_contract.rs`

## 1. Executive Summary

Only the merge of main (`b9847b5e`, merge commit `1ab8b604`) was checked this time: every added and removed line of the branch is the same as in the approved diff (fingerprint `89865d7a…`), and no line of main is lost; the text below is the review made before that merge.

Third review of the branch. The first asked for changes: a PC locked and asleep all night could be shown as open all night. The second approved the correction (a sleep with the PC open before and after it starts a new watch) and left findings about documents. The last commit answers them and touches three documents only: no code or test changed since the second review.

The new wording was compared with the code, the spec, the ADR, the crate page, the matrix and the walkthrough. They agree. No CRITICAL, MAJOR or MINOR finding remains; one reminder for the pull request is left.

What was run, during the second review and on a copy of `crates/activity` outside the worktree: the eight crate tests, a model test and 34 deliberate defects. The source and test files of that copy are still byte for byte those of the branch, so nothing was run again. The two repository contracts, the workspace gate, clippy, `cargo deny` and Layer 1 were **not** run in any of these reviews; the contracts were read only.

## 2. Test Changes (mechanical listing)

- Test files in the patch: `crates/activity/tests/history_tests.rs` (new), `tests/invariants/src/phone_activity_contract.rs` (new), `tests/invariants/src/lib.rs` (one list entry and one module added).
- Against `origin/main`, no assertion is removed or changed. No `ignore`, `should_panic` or tolerance is added, and no inline test module.
- Between the first two commits of this branch, the assertions "open before and after a sleep is one period" were replaced, because that rule was the defect. The retention test now sleeps while locked and still checks both sides of 24 h.
- Removed lines of the patch: two sentences and the `BUSINESS_CRATES` line of `scripts/candid_review.sh`, each replaced by the same text with the new crate.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Model test: an independent model of the rules, with the new sleep rule, on 20,000 random sequences of readings, sleeps, breaks, two sessions, own yeses, answers and questions. Events, dates, methods, "watching since", one question per unlock and one unlock per yes all agreed. PASS.
- Sleep rule: open to open starts a new watch; the three other pairs keep it; a clock difference of exactly 1 s is not a sleep. A yes or a question from before the sleep is forgotten with the watch. PASS.
- Locked before and after a sleep, with an unlock and a new lock between: still not seen, and written as a limit. PASS.
- Reading right after waking: now in the design summary, in 6.2 and in ACT15, with the two kinds of PC that still lose their history at a sleep. PASS.
- Yes from before a sleep: the same limit of 10 s in 3.2 and 3.3 of the spec, as in the code. PASS.
- More than 32 openings: matches the 64 events of the code. The text of the page has its place and condition in 2.3, and ACT21 covers it. PASS.
- `EventView` in the spec has the same derives as the code. PASS.

### PAM Concurrency & Deadlines

- `crates/pam` and the daemon are not touched, and nothing depends on the new crate. PASS.

### Panic Safety & Fail-Closed

- No index, `unwrap` or `expect` in `src/lib.rs`; times are added and subtracted with saturation. Nothing consumes the crate, so no verdict can depend on it. PASS.

### Test Integrity & Anti-Weakening

- 34 deliberate defects: 32 caught. The two that survived change no result (the age filter of the own yes; an own yes kept over a reset, unless the boot clock goes back). The five gaps of the first review and six defects of the sleep rule are caught. PASS.
- The statement of the walkthrough that the sleep test was written first and failed was not checked. With the rule removed, the tests do fail.

### Memory, Bounds & Secrets

- 64 events and one session id. `History`, `View`, `EventView`, `Event` and `Watch` have no `Debug`, and ACT17 names all five. No personal data or private link in the patch. PASS.

### Supply Chain & Automation

- No new external dependency. `scripts/candid_review.sh` only gains the crate in its list, so its unsafe check covers it. PASS.

### English-Only Policy

- No non-English text found. PASS.

## 4. Detailed Findings & Action Items

1. **[SUGGESTION]** The build timings that `AGENTS.md` asks for a new crate are not in the patch; they must be in the pull request.

## 5. Final Verdict

**VERDICT: APPROVED**
