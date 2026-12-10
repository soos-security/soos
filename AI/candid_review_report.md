# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `chore/release-tag-workflow`
- **Base (merge-base)**: `10e3b34f4`
- **Reviewed-Diff-Fingerprint**: `40f66874eb4280098da312fe337e7272f5164aee0446dfc3057057131d2f6087`
- **Audited Files**: .github/workflows/release.yml, scripts/release_verify_tag.sh, tests/invariants/src/release_tag_workflow_contract.rs, tests/invariants/src/lib.rs, AI/DECISIONS.md (amendment 5a), AI/VERIFICATION_MATRIX.md, AI/walkthroughs/299_release_tag_workflow.md, Docs/RELEASING.md, Docs/CI_CD_AND_SECURITY.md

## 1. Executive Summary

Round 4 review of the draft-only tag release workflow. The four round-2 points are fixed and worded honestly:
(a) docs, workflow header and ADR 5a state that the `v*` tag ruleset (with branch protection of `main`) is the control
that matters and the environment only confirms an unmodified run; (b) the checklist says to create the environment
before the first tag; (c) the gate refuses a tag object whose own `tag` header differs from the ref; (d) the draft job
re-fetches the tag and compares the tag object with the verified one right before `gh release create`. No CRITICAL or
MAJOR finding. Two MINOR documentation nits remain. The 11 `release_tag_workflow_contract` tests pass.

## 2. Test Changes

Files touched: `tests/invariants/src/lib.rs` (4 added lines, module registration) and the new
`release_tag_workflow_contract.rs`. No assertion removed or changed, no `#[ignore]`, `should_panic`, tolerance or
epsilon added. Nothing weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
Tried: tag moved after verify (verify compares tag commit with `github.sha`; build and draft check out the SHA and compare
`HEAD` with the verified commit); tag object replaced between verify and draft (draft re-fetch compares the object SHA,
empty output fails closed); signed object re-pushed under another name (header check, test renamed); signer removed on
main (signers read from the main tip); lightweight tag, off-main commit, version and undated changelog mismatches. PASS.
Residual race between the final tag check and `gh release create` is a few seconds, and the result is only a draft the
owner re-checks against a local dry run. Acceptable.

### PAM Concurrency & Deadlines
Not touched. PASS.

### Panic Safety & Fail-Closed
No signers file, empty signers file, missing outputs and unknown main ref all refuse. The `sed | head` pipeline under
`pipefail` can only fail closed. PASS.

### Test Integrity & Anti-Weakening
Tests use real throwaway ssh keys and scratch repositories; refusal paths assert the specific message. New tests cover
rename and tag-object recheck and the doc wording. PASS.

### Memory, Bounds & Secrets
No secret used; the token goes to one step; no Actions artifact; the SHA256SUMS job output is small text. PASS.

### Supply Chain & Automation
Actions pinned by SHA, top-level `contents: read`, `contents: write` on the draft job only, `persist-credentials: false`
everywhere, no `${{ }}` inside `run:` (all through `env:`), no `pull_request_target`, `v*` tag trigger only. The workflow
file itself comes from the tagged commit; this is disclosed everywhere and the ruleset is named as the control. PASS.

### English-Only Policy
Only typographic dashes in comments and headings; all text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/walkthroughs/299_release_tag_workflow.md:19-20` — section 2 still says `packaging/release_signers` is read
  "from the tagged commit"; the script and ADR 5a read it from the `main` tip. Correct the sentence.
- **[MINOR]** `AI/DECISIONS.md` (5a) — "the environment `release`. the signed tag object" has a lowercase sentence start
  after a full stop; capitalise.

## 5. Final Verdict

**VERDICT: APPROVED**
