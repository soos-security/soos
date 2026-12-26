# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `chore/maintainer-autonomy-refs`
- **Base (merge-base)**: `03e0d7c8`
- **Reviewed-Diff-Fingerprint**: `0d797e598cbbd626c3ff6208035e5af9a6da46e486eeb0fa5db9f7053d53cb00`
- **Audited Files**: `.agents/skills/dev-workflow/SKILL.md`, `.agents/skills/traceability-agent/SKILL.md`, `AGENTS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/491_maintainer_agents_and_issue_reference.md`, `Docs/DEVELOPMENT_WORKFLOW.md`, `save.sh`, `scripts/pr_loop.sh`, `scripts/sync_issue.py`, `tests/invariants/src/sync_issue_contract.rs`

## 1. Executive Summary

Second review. The change limits the autonomous merge loop to maintainers' agents and replaces an unconditional `Closes #N` in two release scripts with a reference computed by `scripts/sync_issue.py`. The first review (fingerprint `0e03de29…`) had 3 minor findings and 2 suggestions. The defects reported in findings 1 to 4 are fixed. Finding 5 was left alone on purpose, which is acceptable. No critical or major finding. One new minor finding: the text promises "any notation", and a few notations are still missed. One suggestion on the test.

Not done by the reviewer: the full `soos-invariants` suite, clippy and `cargo fmt --check` (the author reports 1744 passed and both checks clean; not verified here), `cargo deny`, and `shellcheck` (not installed). Only the `sync_issue` test filter was run: 15 passed. `save.sh` and `scripts/pr_loop.sh` were never run for real.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `tests/invariants/src/sync_issue_contract.rs`, additions only (one helper, two tests).
- Removed or changed assertions relative to the base: none.
- New escape hatches: none.
- Inline test modules: none.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Real backlog, all 55 registered branches: 52 `Closes`, 3 without a GitHub issue, 0 `Refs`. The stricter rule changes no existing result: PASS.
- One checked sub-issue plus an open `**#22.2 (PR 2)**` box, `[~]`, `*` bullet, item without a box, nested box, tab indent, CRLF line, or box under a `####` heading: all give `Refs`: PASS (first finding 1 fixed).
- Open box in a numbered list, in a block quote, with two spaces after the bullet, or an unboxed `- **#22.2 (PR 2)**`: gives `Closes`: FINDING 1.
- `AGENTS.md`, `CONTRIBUTING.md`, the pull request template, `Docs/COMMIT_CONVENTION.md`, `Docs/DEVELOPMENT_WORKFLOW.md` section 7 and the `dev-workflow` skill now agree on who may run the loop and on the keywords: PASS (first finding 3 fixed).
- The walkthrough now calls the closing keyword one of the reasons for closing #999, which matches the closing comment: PASS (first finding 4 fixed).
- First finding 5 (older text in `Docs/DEVELOPMENT_WORKFLOW.md`, phase 5 box, and `Docs/CI_CD_AND_SECURITY.md` section 3): it predates this change, and `AGENTS.md` and section 7 state the limit. Leaving it is acceptable: PASS.

### PAM Concurrency & Deadlines

- No file under `crates/` changes: PASS.

### Panic Safety & Fail-Closed

- No production Rust changes. A failed lookup gives an empty reference and a visible warning: PASS.

### Test Integrity & Anti-Weakening

- Five wrong versions of the rule (sub-issues only, boxes only, boxes plus non-empty list, `-` bullets only, blank boxes only), checked against a copy of the fixtures: each breaks an assertion: PASS.
- Removing `$ISSUE_REFERENCE` from `PR_BODY`, or adding a hard-coded `Fixes #`, breaks the script test's conditions in both scripts: PASS (first finding 2 fixed).
- Adding a hard-coded `Closed #` does not: SUGGESTION 2.

### Memory, Bounds & Secrets

- The new mode reads one local file and makes no network call. The new pattern has no nested repetition: PASS.

### Supply Chain & Automation

- `save.sh` and `scripts/pr_loop.sh` have the same blob ids as in the first review. Its fragment runs therefore still apply: with a fake `gh` under `set -euo pipefail`, `sync_issue.py` printing, printing nothing, failing or missing never stopped the script or put stray text in the body: PASS.
- `bash -n` on both scripts: PASS. No workflow, dependency or permission change: PASS.

### English-Only Policy

- All added text is English: PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `scripts/sync_issue.py:418` — the pattern `^\s*[-*+] \[(.)\]` misses open boxes in a numbered list (`1. [ ]`), in a block quote or with two spaces after the bullet, and an unboxed `- **#22.2 (PR 2)**` item is missed too. `Closes` is printed in those cases, while the docstring says "whatever its notation" and matrix row SIT6 says "in any notation". No registrable `### Issue #N` section uses these forms today, so no current branch is affected. Correction: name the supported form (a `-`, `*` or `+` list checkbox) in both texts, or widen the pattern.
2. **[SUGGESTION]** `tests/invariants/src/sync_issue_contract.rs:386` — the keyword list omits `closed`, `fixed` and `resolved`, which GitHub also treats as closing keywords. Add them.

## 5. Final Verdict

**VERDICT: APPROVED**
