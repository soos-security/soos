# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `chore/release-workflow-adr`
- **Base (merge-base)**: `1d3a293`
- **Reviewed-Diff-Fingerprint**: `21004976c9b9af6c30360c303d571fab887c8a3bf3c8130bb748009420aa2aa8`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/297_release_workflow_adr.md`, `Docs/RELEASING.md`, `tests/invariants/src/lib.rs`, `tests/invariants/src/release_workflow_contract.rs`

## 1. Executive Summary

Docs-only change plus one new invariant test (RLW1). The new ADR, the rewritten `Docs/RELEASING.md` and the matrix rows are consistent with the repository and with each other. The git and `ssh-keygen` commands were executed in a scratch repository and work as written. No production code changes; no existing test assertion was weakened. No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing)

- Test files touched: only the new `tests/invariants/src/release_workflow_contract.rs` and a `mod` line in `tests/invariants/src/lib.rs`.
- Removed or changed assertions in the patch: none. Removed lines are only the old OpenPGP owner checklist text of `Docs/RELEASING.md` and the old wording of RDR-O1..O4 matrix rows (citations updated to the new section numbers).
- The existing `release_dry_run_contract::test_rdr_s8_adr_and_docs` needles in `Docs/RELEASING.md` (`scripts/release_dry_run.sh`, `--dry-run`, `SHA256SUMS`, `Owner-only`, `OpenPGP`, `signed tag`, `GitHub Release`, `AUR`, `never`) all still hold; the test passes unchanged.
- Run: `cargo test --locked -p soos-invariants --all-features -- release_ matrix_citations walkthrough` gives 54 passed, 0 failed; `cargo fmt --all -- --check` clean.

## 3. Deep Reasoning Audit

### Logic & Architecture
- ADR "amends items (3) and (5) of 2026-10-18": confirmed, item (3) is "Publishes nothing" and item (5) is the owner-only OpenPGP/tag/release list. PASS.
- `pkgver=0.1.0` in `packaging/arch/PKGBUILD:7`, `Version: 0.1.0` in `packaging/rpm/soos.spec:2`, checked against Cargo.toml by `onboarding_packaging_contract.rs` (#210). `scripts/build_deb.sh` computes `VERSION="$(soos_pkg_version)"`, consistent with "Debian takes its version at build time". PASS.
- `.github/workflows/pr-title.yml` exists and enforces titles. Tag workflow, `release_notes.sh`, `CHANGELOG.md` and `packaging/release_signers` do not exist yet; the doc marks them "planned, PR 2/PR 3" and the matrix rows are Pending. PASS.
- Commands executed in a scratch repo: `git -c gpg.format=ssh -c user.signingkey=~/.ssh/soos_release.pub tag -s` works; `allowed_signers` line `soos-release namespaces="git,file" ssh-ed25519 AAAA...` is valid; `git verify-tag` with `gpg.ssh.allowedSignersFile` gives Good "git" signature; `ssh-keygen -Y sign -f KEY -n file SHA256SUMS` then `ssh-keygen -Y verify -f signers -I soos-release -n file -s SHA256SUMS.sig < SHA256SUMS` gives Good "file" signature. PASS.

### PAM Concurrency & Deadlines
Not touched. PASS.

### Panic Safety & Fail-Closed
Test file uses `unwrap/expect/panic` under the file-level `#![allow(...)]` with reason, same as sibling contract modules. PASS.

### Test Integrity & Anti-Weakening
No assertion removed. RLW1 is a needle-presence test (cannot fail against a wrong but well-worded doc); acceptable for a docs-only PR, the real checks are deferred to RLW2-RLW8. PASS.

### Memory, Bounds & Secrets
No secrets; the doc requires the key never enters the repository, CI secrets or agent environment. PASS.

### Supply Chain & Automation
No workflow change. The future `release.yml` will need RDR-S1/RDR-S7 (`release_dry_run_contract`) reviewed: they forbid sign/upload/release steps in the dry-run script and `ci.yml`; a separate `release.yml` is outside their scope but PR 3 must confirm. PASS.

### English-Only Policy
All text is English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `Docs/RELEASING.md:96-97` (section 2.6 step 2) — `user.signingkey=~/.ssh/soos_release.pub` is passed literally (bash does not expand `~` after `=`); it works because git expands `~/` itself (verified), but a short note or `$HOME` would be more robust.
- **[SUGGESTION]** `AI/walkthroughs/297_release_workflow_adr.md` — numbering skips 296 (latest on this base is 295); confirm 296 is reserved by another branch to avoid a later collision.
- **[SUGGESTION]** `tests/invariants/src/release_workflow_contract.rs:61` — RLW1 asserts `"### 2.2 Changelog"` only by prefix, so the "(planned, PR 2)" suffix can be dropped later without a test change; intended, no action.

## 5. Final Verdict

**VERDICT: APPROVED**
