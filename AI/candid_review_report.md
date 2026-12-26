# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `chore/contribution-rules`
- **Base (merge-base)**: `58ce053b`
- **Reviewed-Diff-Fingerprint**: `82dffa30482ba2542f9968825e6476eaa2fda4f54ac339771b15365f0a7de82c`
- **Audited Files**: `.github/CODEOWNERS`, `.github/ISSUE_TEMPLATE/bug_report.yml`, `.github/ISSUE_TEMPLATE/config.yml`, `.github/ISSUE_TEMPLATE/feature_request.yml`, `.github/PULL_REQUEST_TEMPLATE.md`, `AI/walkthroughs/487_contribution_rules.md`, `CONTRIBUTING.md`, `Docs/CI_CD_AND_SECURITY.md`, `README.md`, `SECURITY.md`, `scripts/pr_checks_gate.sh`

## 1. Executive Summary

Second review. Contribution rules, GitHub metadata and a comment-only script edit. The first review (fingerprint `2ac9d294…`) requested changes: 1 major, 6 minor, 3 suggestions. Findings 1 to 9 are fixed. Finding 10 concerns `save.sh`, which this change does not touch; it is left to the owner. Three suggestions remain, none blocking.

The patch of the first review had already been overwritten, so the new patch was compared with an earlier freeze (`87a7e70a…`). That comparison covers every later change.

Not done: no cargo command was run, `soos-invariants` included. `shellcheck` was not run; `bash -n` passes on `scripts/pr_checks_gate.sh`. GitHub validates the issue forms and CODEOWNERS only once the files are pushed.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: none.
- Removed or changed assertions: none.
- New escape hatches: none.
- Inline test modules: none.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Ran the documented `git push --no-verify -u origin HEAD` in a scratch clone with a `pre-push` hook that always fails and no user git configuration: the first push and a follow-up push both succeed: PASS (finding 1 fixed).
- The maintainer steps fetch `origin/main` before `--prepare`; the first review showed that a stale one gives another fingerprint: PASS (finding 2 fixed).
- The documentation now says that the gate checks the verdict and the fingerprint, not the author, as `scripts/candid_subagent.sh` does: PASS (finding 3 fixed).
- `ci.yml` matches "The candid review": the lint job name, the skipped dependents, the red `CI Success`, and `Clippy`, tests and `Security` running without `lint`: PASS.
- The ruleset and settings statements match the API values read during the first review; `PROTECT_MAIN` was read again and is unchanged: PASS.
- The walkthrough's description of #999 matches the pull request and its closing comment: PASS (finding 7 fixed); see suggestion 2.

### PAM Concurrency & Deadlines

- No file of `crates/pam` changes: PASS.

### Panic Safety & Fail-Closed

- No production code changes: PASS.

### Test Integrity & Anti-Weakening

- The invariants that read `scripts/pr_checks_gate.sh` select the `readonly ADVISORY_CHECKS=(` line, which is unchanged: PASS (by reading, not by running them).

### Memory, Bounds & Secrets

- `scripts/secret_scan.sh --staged` passes. The documented `--unpushed HEAD` scan is the one the hook runs, and `&&` stops the push on a finding: PASS.

### Supply Chain & Automation

- `scripts/pr_checks_gate.sh`: only header comment lines change: PASS.
- CODEOWNERS changes only in its comments since the first freeze, where every pattern matched tracked files and the three owners had write access. The list is now described as a selection: PASS (finding 4 fixed).
- `config.yml` parses, and its text no longer contradicts `SECURITY.md`, which now names the form to use: PASS (finding 5 fixed).
- No gate is weakened: the review stays required, and the maintainer is told to read the diff before approving the CI run or checking it out: PASS.

### English-Only Policy

- Layer 1 (`scripts/candid_review.sh`) passes: PASS.

## 4. Detailed Findings & Action Items

1. **[SUGGESTION]** `SECURITY.md:13` — the bug form also makes the reporter tick "This report describes no vulnerability". Say that the box may be ticked in this case, since the issue holds no detail.
2. **[SUGGESTION]** `AI/walkthroughs/487_contribution_rules.md`, "Why" — the closing comment gives first that #922 replaces the code changed by #999. The walkthrough omits this reason.
3. **[SUGGESTION]** `save.sh` (not in this diff, carried over) — it opens pull requests with its own body, so the maintainers' pull requests skip the new template and its AI disclosure.

## 5. Final Verdict

**VERDICT: APPROVED**
