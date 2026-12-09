# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `chore/ci-branch-name-check`
- **Base (merge-base)**: `1d3a293`
- **Reviewed-Diff-Fingerprint**: `98dc397b3a6f4bd7966b6c9c1df561beb510c8b35026ec2a3fc6158edef55fe3`
- **Audited Files**: `.github/workflows/pr-title.yml`, `AGENTS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/296_ci_branch_name_check.md`, `CONTRIBUTING.md`, `Docs/CI_CD_AND_SECURITY.md`, `save.sh`, `scripts/check_branch_name.sh`, `scripts/pr_loop.sh`, `tests/invariants/src/branch_name_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

The change adds `scripts/check_branch_name.sh` (prefix `feat/ fix/ test/ chore/` plus lowercase kebab-case suffix, 100 characters maximum, `main`/`master`/`HEAD` rejected, `dependabot/` allowed only for author `dependabot[bot]` from the same repository) and calls it from `save.sh`, `scripts/pr_loop.sh` and the existing required `PR Title` job. No production (PAM, daemon, IPC) code is touched. No test is removed or weakened. The five new invariant tests pass locally (`cargo test -p soos-invariants branch_name`: 5 passed). No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing)

- Test files touched: `tests/invariants/src/branch_name_contract.rs` (new, BRN1-BRN5) and a `mod` registration in `tests/invariants/src/lib.rs`.
- Removed or changed assertions in the patch: none.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none. The crate-level `#![allow(clippy::unwrap_used ...)]` matches the convention of the other invariant modules.
- Inline `mod tests`: none.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: newline suffix (`fix/x\nfeat/y`): bash `=~` has no REG_NEWLINE, so `$` anchors at the true end and the name is rejected (verified by hand and by BRN2). Empty suffix, `feat/-x`, uppercase, nested `/`, `main`, 101-character name, exactly 100 characters: all behave as specified. Argument parser: `--` demands exactly one remaining argument, unknown options exit 2, duplicates exit 2. PASS.
- Prefix list is pinned equal to `ALLOWED_BRANCH_PREFIXES` in `scripts/sync_issue.py:163` by BRN4. PASS.
- Local tools run the check on the current branch; `detached` is rejected. PASS.

### PAM Concurrency & Deadlines
Not applicable: no PAM or daemon code changed.

### Panic Safety & Fail-Closed
Script is `set -euo pipefail`; every unknown or malformed input falls through to `reject` (exit 1) or a usage error (exit 2). The dependabot exemption defaults to deny when the author is missing or the repository differs. PASS.

### Test Integrity & Anti-Weakening
Tests drive the real script as a subprocess and would fail against a wrong implementation (for example a prefix-only check, a missing fork test, a missing author test). BRN5 also scans the workflow for `${{` inside `run:` blocks. PASS.

### Memory, Bounds & Secrets
Branch length is bounded before use; names are printed through `printf '%q'`. No secrets involved. PASS.

### Supply Chain & Automation
`actions/checkout` stays pinned by SHA; `permissions: contents: read` unchanged; head ref, author and repository reach the shell only via `env:`; sparse checkout is limited to `.githooks/` and the one script. The job name of the required check is unchanged. PASS.

### English-Only Policy
All code, docs and walkthrough text are English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `scripts/check_branch_name.sh:112` — `$shown` already holds the `%q` form and the message wraps it in single quotes again, so a hostile name renders as `'$'fix/x\nfeat/y''`. Cosmetic only (no injection or forgery); drop the outer quotes if desired.
- **[SUGGESTION]** `save.sh:121`, `scripts/pr_loop.sh:50` — the frozen `LEGACY_BRANCHES` of `scripts/sync_issue.py:167` are not exempt from the new local check. Harmless because those branches are merged; mention it in the docs if a legacy branch is ever reopened.
- **[SUGGESTION]** `.github/workflows/pr-title.yml:9` — the workflow only triggers for PRs with base `main` (pre-existing); PRs targeting other bases are unchecked.

## 5. Final Verdict

**VERDICT: APPROVED**
