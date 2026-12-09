# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `chore/ci-branch-name-check`
- **Base (merge-base)**: `1d3a293`
- **Reviewed-Diff-Fingerprint**: `96200634bd233d127b1e9069ff5ec4467e2e3f763f2b30485665d51a58caba84`
- **Audited Files**: .github/workflows/pr-title.yml, AGENTS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/296_ci_branch_name_check.md, CONTRIBUTING.md, Docs/CI_CD_AND_SECURITY.md, save.sh, scripts/check_branch_name.sh, scripts/pr_loop.sh, tests/invariants/src/branch_name_contract.rs, tests/invariants/src/lib.rs

## 1. Executive Summary
Adds `scripts/check_branch_name.sh` and runs it from `save.sh`, `scripts/pr_loop.sh` and a new step of the existing
`PR Title (Conventional Commits)` job. The rule is the four allowed prefixes plus a lowercase kebab-case suffix, at most
100 characters. `main`/`master` fail, and `dependabot/` is allowed only for `dependabot[bot]` from the same repository.
No CRITICAL or MAJOR finding. The five new contract tests pass locally.

## 2. Test Changes (mechanical listing)
- Test files touched: `tests/invariants/src/branch_name_contract.rs` (new), `tests/invariants/src/lib.rs` (one `mod` line added).
- Removed or changed assertions: none (no `^-` assertion lines in the patch).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline test modules: none added.

## 3. Deep Reasoning Audit
### Logic & Architecture
Tried: newline inside the name (bash `=~` anchors the whole string, so it is rejected), 100 vs 101 characters, empty
suffix, nested `/`, uppercase, `main` from a fork, deleted fork (empty `head.repo` is treated as a fork, so no exemption),
a human using `dependabot/`, and the bot using `ci/`. PASS. The prefix list is kept equal to `sync_issue.py` by BRN4.
### PAM Concurrency & Deadlines
Not applicable: no PAM code touched. PASS.
### Panic Safety & Fail-Closed
The shell script runs under `set -euo pipefail`. Every unknown or unparsable input exits 1 or 2, never 0. The default for
`cross_repo` is false, but CI always passes it explicitly; local use has no author, so `dependabot/` fails. PASS.
### Test Integrity & Anti-Weakening
The tests exercise real script execution, and the reject cases would fail against a lenient implementation. BRN5 scans
the workflow for `${{` inside `run:` steps. PASS.
### Memory, Bounds & Secrets
The name is bounded to 100 characters and printed through `%q`. No secrets involved. PASS.
### Supply Chain & Automation
The workflow keeps its SHA-pinned checkout and `contents: read`. Head ref, author and repo go through `env:` only.
The `pull_request` trigger (not `pull_request_target`) is kept, so there is no privileged execution of fork code. The
sparse-checkout switch to non-cone mode pulls only `.githooks/` and the one script. PASS. `shellcheck` is not
installed on this host, so the clean-shellcheck claim in the walkthrough could not be re-verified.
### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items
- **[SUGGESTION]** `scripts/check_branch_name.sh:106,116` — the OK messages wrap the already-escaped `$shown` in single quotes (`'%q'`), which is cosmetic double quoting for names that need escaping. No action required.
- **[SUGGESTION]** `.github/workflows/pr-title.yml` — the check runs the script from the PR's own checkout, so a PR can alter the gate. This is the same documented limitation as the title check (`Docs/CI_CD_AND_SECURITY.md` recommends required checks and CODEOWNERS). No action required.

Verification run: `nix develop --command cargo test --locked -p soos-invariants --all-features branch_name` gives 5 passed.

## 5. Final Verdict
**VERDICT: APPROVED**
