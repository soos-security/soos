# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `chore/release-tag-workflow`
- **Base (merge-base)**: `10e3b34`
- **Reviewed-Diff-Fingerprint**: `d3b1b3b21955f38552c1d6d6101dba35d6185a3315e5477046699d083f849c09`
- **Audited Files**: .github/workflows/release.yml, scripts/release_verify_tag.sh, tests/invariants/src/release_tag_workflow_contract.rs, tests/invariants/src/lib.rs, AI/DECISIONS.md (amendment 5a), AI/VERIFICATION_MATRIX.md, AI/walkthroughs/299_release_tag_workflow.md, Docs/RELEASING.md, Docs/CI_CD_AND_SECURITY.md

## 1. Executive Summary

Round 2. The four round-1 findings are really fixed: build and draft check out `github.sha` and refuse any HEAD other than the verified commit; the gate script and the signers list come from `main`; `verify-tag` uses `refs/tags/<tag>`; the tag must still point at the triggering commit. The workflow is injection-safe, least-privilege and should run on ubuntu-latest. One MAJOR remains: the documentation and the workflow header overstate what the `release` environment protects, because the workflow file is read from the tagged commit and so the environment can be removed by whoever pushes the tag. The 9 `release_tag` invariants pass.

## 2. Test Changes (mechanical listing)

- Test files touched: `tests/invariants/src/release_tag_workflow_contract.rs` (new), `tests/invariants/src/lib.rs` (+4, module registration).
- Removed or changed assertions: none (all new). New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Matrix rows RLW5-RLW8 moved from Pending to Verified with test names; RLW8 stays owner-only. Justified.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tag moved after the push: `verify` compares the fetched tag commit to `github.sha` (release.yml:69-73) and outputs the commit; build/draft check out `github.sha` and compare HEAD to the output (:86-98, :120-132). PASS (round-1 items 1, 2 fixed).
- Gate from an attacker-modified commit: `verify` checks out `main` (:56), the script and the signers file come from `main` (script :98). PASS for the script. The workflow file itself is not covered, see F1.
- `git verify-tag refs/tags/<tag>` (script :102-103): resolves a full ref. PASS (item 3). Revocation applies: tested by `test_rlw6_signers_are_read_from_the_main_tip...`.
- Off-main commit, lightweight tag, unsigned, foreign key, missing signers (fail closed), version mismatch, Unreleased changelog, malformed names (`v0.1.0;id`): all have tests that would fail against a lax script. PASS.
- Notes `awk` extraction is exercised on a sample by the test. PASS.

### PAM Concurrency & Deadlines
Not applicable (no PAM code touched).

### Panic Safety & Fail-Closed
- Script: `set -euo pipefail`; every `git show`/`rev-parse` failure refuses; stdout carries only the version on success. A refusal never prints a version. PASS.
- Empty `VERIFIED_COMMIT` fails closed (:95, :129). PASS.

### Test Integrity & Anti-Weakening
Only additions. Tests build scratch repositories with a throwaway key under `target/`, no network. PASS.

### Memory, Bounds & Secrets
No secrets used (`secrets.` forbidden by test). SHA256SUMS passed as a base64 job output (small). Checkouts use `persist-credentials: false`. `GH_TOKEN` appears once, in the one step that needs it. PASS.

### Supply Chain & Automation
- Trigger: `push` on `v*` tags only; no pull_request, workflow_dispatch or schedule. Fork PRs cannot trigger it. PASS.
- `permissions: contents: read` top level; `contents: write` only on `draft`. Actions pinned by SHA (same SHA as ci.yml). PASS.
- Injection: `github.ref_name`, `github.sha` and job outputs reach the shell only through `env:`; no `${{ }}` in any `run:` (also enforced by a test). Ref names cannot contain spaces, `*`, `~`, and the script applies a strict regex. PASS.
- `environment: release` semantics: see F1 and F2.
- ubuntu-latest: git with SSH signature support (>= 2.34), ssh-keygen, rustup (>= 1.28, same `rustup toolchain install --profile minimal` line as ci.yml), zstd, gh all present. The public-repository anonymous fetch is documented. PASS.

### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `Docs/RELEASING.md:159-162`, `.github/workflows/release.yml:19-22`, `AI/DECISIONS.md` (5a), `AI/walkthroughs/299_release_tag_workflow.md:42-44` — the residual risk is stated, but the mitigation is overstated. The text says the tag ruleset plus a required reviewer on the environment mean "no draft is created without the owner's approval of that run". GitHub reads the workflow file from the tagged commit, so anyone who can push a `v*` tag can push a workflow that drops `environment: release` (or the whole `verify` job) from the `draft` job; the reviewer never sees it. The environment is therefore not a control against the attacker the paragraph is about; the tag ruleset is the only real control (plus branch protection on `main`, since a malicious workflow needs a commit). Correct the three texts: say the ruleset is the control and the environment only guards against an unmodified workflow run by mistake (an owner tag push by accident or a compromised tag-capable token that cannot also edit workflows). Do not claim the approval holds against a modified workflow.
- **[MINOR]** `Docs/RELEASING.md:192`, `.github/workflows/release.yml:116` — an `environment:` name that does not exist is created automatically by GitHub with no reviewer, so until the owner configures it the job runs unapproved without any error. Say so in section 3, tell the owner to create the environment before the first tag, restrict its deployment branches and tags to `v*`, and note that "prevent self-review" must stay off for a single-owner repository or the approval cannot be given.
- **[MINOR]** `scripts/release_verify_tag.sh:82-106` — the signed tag object's own `tag <name>` header is not compared with the ref name. A legitimately signed tag object for another version could be re-pushed under a new name; the version-from-commit check (step 6) limits the impact to the same commit, but add `git cat-file tag` header equality for defense in depth.
- **[MINOR]** `.github/workflows/release.yml:148-161` — between `verify` and `draft` the tag object (not the commit) could be replaced; `--verify-tag` only checks existence. Same residual as the ruleset; mention it in the limit paragraph or re-run the tag check in `draft`.
- **[SUGGESTION]** `.github/workflows/release.yml:56,68` — the script comes from the `main` checkout at job start while `origin/main` is refetched later; harmless, but fetching first then checking out the fetched commit would make both the same revision.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
