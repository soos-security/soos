# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `chore/release-tag-workflow`
- **Base (merge-base)**: `10e3b34`
- **Reviewed-Diff-Fingerprint**: `282ea3946db63b84f7de6cf43302042dbef96e68d31fb6070d0503298c2ab2a3`
- **Audited Files**: `.github/workflows/release.yml`, `scripts/release_verify_tag.sh`, `tests/invariants/src/release_tag_workflow_contract.rs`, `tests/invariants/src/lib.rs`, `Docs/RELEASING.md`, `Docs/CI_CD_AND_SECURITY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/299_release_tag_workflow.md`

## 1. Executive Summary

The verify script is sound for its own inputs (annotated tag, SSH signature against the signers file of the tagged commit, ancestor of main, version, dated changelog; fails closed with no signers file). The workflow has two gate-integrity defects: the build and draft jobs re-resolve the tag by name after verification (TOCTOU), and the gate script and workflow run from the unverified tagged commit. Both undermine the stated goal that an unsigned tag never yields a release draft.

## 2. Test Changes

Only additions: new `release_tag_workflow_contract.rs` module plus its `mod` line in `tests/invariants/src/lib.rs`. No assertion removed, no `#[ignore]`, `should_panic` or tolerance introduced. PASS.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tag passing without a valid signature from the committed signers file: not possible in the script (missing file, empty file, bad signature, lightweight tag, nested names all refuse). PASS.
- Branch-only signers file vouching for itself: the commit must be an ancestor of origin/main, so the file was merged. PASS. Caveat: the file is read from the tagged commit, not the main tip, so a signer removed later from main can still sign a tag on an older main commit (MINOR).
- Tag moved after verify: FINDING (M1).

### PAM Concurrency & Deadlines
Not applicable (no PAM code touched).

### Panic Safety & Fail-Closed
Script uses `set -euo pipefail`; every failed lookup routes to `refuse`. PASS. `verify-tag "$tag"` and `cat-file` use different name resolution (MINOR m1).

### Test Integrity & Anti-Weakening
Real git and ssh-keygen fixtures cover unsigned, lightweight, foreign key, unregistered, off-main, version mismatch and undated cases. PASS.

### Memory, Bounds & Secrets
No secrets. Token only in the `gh release create` step env. SHA256SUMS passed as a job output (not an artifact). PASS.

### Supply Chain & Automation
- Trigger limited to `push` tags `v*`; top-level `contents: read`; `contents: write` only in `draft`. Checkout is SHA-pinned with `persist-credentials: false`. `github.ref_name` reaches shell only through `env:`; no `${{ }}` inside `run:`. PASS.
- `git fetch ... refs/tags/${TAG}:refs/tags/${TAG}` does yield the annotated tag object (explicit refspec, `--force`, `--no-tags`); checkout of a tag ref is fine. PASS. Needs a public repo (no credentials persisted); acceptable.
- ubuntu-latest: rustup, GNU tar, zstd, sha256sum, ssh-keygen and gh are preinstalled; `rustup toolchain install --profile minimal` with no argument installs from `rust-toolchain.toml` (rustup 1.28+, which ships on the image; components clippy/rustfmt are added). `gh release create --draft --verify-tag --title --notes-file` flags are valid. PASS. Byte-identical rebuild on a second runner may fail if the vendor tarball is not reproducible across runners; that fails safe.
- Gate placement: FINDING (M1, M2).

### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `.github/workflows/release.yml:69` and `:92` (also `:117`) — `build` and `draft` check out `${{ github.ref }}`, a name resolved again at checkout time, not the commit that `verify` approved. A tag force-pushed to another commit between verify and build is built and released unverified (`--verify-tag` only checks existence). Fix: check out `${{ github.sha }}`, expose the verified commit as a verify-job output, and have build/draft fail if `git rev-parse HEAD` differs from it.
- **[MAJOR]** `.github/workflows/release.yml:44-57` — the workflow file and `scripts/release_verify_tag.sh` both come from the tagged commit, which is not yet verified when the script runs. A tag on any branch commit can carry a modified gate that prints a version, so the gate is not enforced against a pusher without the signing key. Fix: run the gate from main (`git show origin/main:scripts/release_verify_tag.sh` into the runner temp dir) and state in `Docs/RELEASING.md` section 2.5 and the ADR that the workflow file itself is still attacker-controlled on a tag push, so a tag ruleset restricting `v*` creation (and ideally a protected Environment on the `draft` job) is required for the guarantee. Add a contract test for whichever is implemented.
- **[MINOR]** `scripts/release_verify_tag.sh:204,223` — `verify-tag "$tag"` resolves a short name (tags win over branches today); use `refs/tags/${tag}` for consistency with `cat-file`.
- **[MINOR]** `scripts/release_verify_tag.sh:219` — read the signers file from the main tip when the tagged commit is an ancestor, or document that a signer revoked on main can still sign tags of older main commits.
- **[SUGGESTION]** `.github/workflows/release.yml:55` — the unauthenticated fetch assumes a public repository; note it in the docs.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
