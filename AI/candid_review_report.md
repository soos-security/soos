# Candid Review Report

- **Date**: 2026-12-20
- **Target Branch**: `dependabot/github_actions/taiki-e/install-action-2.91.1`
- **Base (merge-base)**: `3b6351e8`
- **Reviewed-Diff-Fingerprint**: `e79379168d97ab39e2252c8d5a0058ec15db7d2cb587d87c315d58eeb26991c6`
- **Audited Files**: `.github/workflows/ci.yml`

## 1. Executive Summary

Dependabot bump (PR #889) of the SHA-pinned `taiki-e/install-action` from v2.90.12
(`43dc658ea8a4fa76c68a84c0acd17c34169b6e2a`) to v2.91.1
(`062d82859d20a0f57c83c675991076a8024f2d02`) on its two uses in `.github/workflows/ci.yml`
(cargo-nextest install in `test`, line 321; cargo-deny install in `security`, line 365). Only the
`uses:` lines change. Tool versions (`cargo-nextest@0.9.151`, `cargo-deny@0.20.2`) and
`fallback: none` are unchanged. No finding.

## 2. Test Changes

Mechanical listing of `target/candid_diff.patch`: no test, fixture or inline test module touched;
no removed assertion; no new `#[ignore]`, `should_panic`, tolerance or epsilon. Nothing to justify.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Both uses carry the same line `uses: taiki-e/install-action@062d8285...2d02 # v2.91.1`: full
  40-char lowercase hex SHA, exact `vX.Y.Z` comment, nothing trailing. This satisfies
  `tests/invariants/src/action_pin.rs` (one identical full-SHA pin per action across
  `.github/workflows/`); `grep` finds no other workflow use and no stale v2.90.12 pin in workflows.
- CIW4 (`ci_wall_time_contract.rs`) reads the pin through `action_pin("taiki-e/install-action")`,
  so it follows the bump; step order, counts and `fallback: none` on both steps are unchanged.
- Remaining mentions of `43dc658` / v2.90.12 are historical text (spec, walkthroughs 388/460) and
  are not asserted by any contract. PASS.

### PAM Concurrency & Deadlines
No Rust or PAM code touched. N/A, PASS.

### Panic Safety & Fail-Closed
No production code touched. `fallback: none` kept, so a version missing from the action manifest
still fails the step instead of falling back to cargo-binstall. PASS.

### Test Integrity & Anti-Weakening
No test changed; the tool versions under test are unchanged, so the nextest selection and
cargo-deny policy are identical. PASS.

### Memory, Bounds & Secrets
No secret, token or `${{ github.event.* }}` interpolation added; no `with:` input changed. PASS.

### Supply Chain & Automation
- Tag-to-SHA: `gh api repos/taiki-e/install-action/git/ref/tags/v2.91.1` returns object type
  `commit`, SHA `062d82859d20a0f57c83c675991076a8024f2d02`, matching the pin.
- Age: release published 2026-12-12T15:16:24Z (commit 2026-12-12T15:13:49Z), 8 days before review,
  past the 7-day Dependabot cooldown.
- Upstream delta v2.90.12...v2.91.1: 90 commits ahead, 0 behind (linear). `main.sh` changes only
  add a Windows 7z fallback for zip extraction (not reached on `ubuntu-latest`); the rest is
  manifest refreshes and upstream CI.
- Manifest hashes unchanged between the two pins: `cargo-deny` 0.20.2 x86_64_linux_musl
  `9f12ed4c...8d5f`, `cargo-nextest` 0.9.151 x86_64_linux_gnu `1d4ce302...7df4`. The installed
  binaries are therefore byte-identical and still checksum-verified.
- Least privilege: workflow `permissions:` untouched (`contents: read`); `persist-credentials:
  false` on the cargo-deny job checkout unchanged. PASS.

### English-Only Policy
Diff contains only a SHA and a version comment. PASS.

## 4. Detailed Findings & Action Items

None.

## 5. Final Verdict

**VERDICT: APPROVED**
