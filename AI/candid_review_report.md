# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/ci-i686-runner`
- **Base (merge-base)**: `4de9e0ec`
- **Reviewed-Diff-Fingerprint**: `3bf599cf9770b8e1a8e24e7c2f4fcba92694a850ef13dd3439ae33431488ce37`
- **Audited Files**: .github/workflows/ci.yml, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/304_ci_runner_pin.md, tests/invariants/src/ci_runner_contract.rs, tests/invariants/src/lib.rs

## 1. Executive Summary
The `clippy` job is pinned to `ubuntu-24.04` because `gcc-multilib` is unavailable on the Ubuntu 26.04 image behind `ubuntu-latest`. The change is one line plus a comment, consistent with `android.yml`. Re-review after the merge of origin/main: the matrix diff only appends the `ci-runner-pin` component; RLW1-RLW8 rows are main's, with no duplicates or stale rows. No findings above MINOR.

## 2. Test Changes (mechanical listing from step 3, with justification per change)
- Added `tests/invariants/src/ci_runner_contract.rs` (CIR1) and its `#[cfg(test)]` registration in `lib.rs`.
- No removed or changed assertions, no `#[ignore]`, `should_panic` or tolerance additions. Nothing weakened.

## 3. Deep Reasoning Audit
### Logic & Architecture
Scenario: the pinned job is the one that installs gcc-multilib (ci.yml:207) - PASS. Other jobs stay on ubuntu-latest, correct as they do not need multilib.
### PAM Concurrency & Deadlines
Not applicable (no PAM code touched). PASS.
### Panic Safety & Fail-Closed
Only test code uses expect/panic, under an explicit allow with reason. PASS.
### Test Integrity & Anti-Weakening
Scenario: reverting to `ubuntu-latest` fails the `runs-on: ubuntu-24.04` assertion; removing gcc-multilib fails the first assertion. PASS. Gate run: `cargo test -p soos-invariants -- ci_runner matrix_citations walkthrough` = 32 passed.
### Memory, Bounds & Secrets
No runtime code. PASS.
### Supply Chain & Automation
No new actions, permissions or `${{ }}` interpolation; runner label pin only. PASS.
### English-Only Policy
All text English. PASS.

## 4. Detailed Findings & Action Items
- **[MINOR]** `tests/invariants/src/ci_runner_contract.rs:35` - the job-end detection is convoluted (nested find/map); it works but a simple scan for the next two-space-indented `name:` line would be clearer. Not blocking.
- **[SUGGESTION]** `AI/walkthroughs/304_ci_runner_pin.md` - numbering jumps from 299 to 304; presumably reserved by in-flight branches. Verify no collision at merge.

## 5. Final Verdict
**VERDICT: APPROVED**
