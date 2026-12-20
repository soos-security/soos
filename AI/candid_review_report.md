# Candid Review Report

- **Date**: 2026-12-20
- **Target Branch**: `dependabot/npm_and_yarn/tests/browser/playwright/test-1.66.0`
- **Base (merge-base)**: `3b6351e8`
- **Reviewed-Diff-Fingerprint**: `a3b4ff0296a3843004af42d3b8afb38e99c76b52b299d927020f310001eddbc2`
- **Audited Files**: `scripts/remote_browser_tests.sh`, `tests/browser/package-lock.json`, `tests/browser/package.json`

## 1. Executive Summary

Dependabot bump of the dev-only Playwright bench (`tests/browser`, never packaged, never linked
into any binary) from `@playwright/test` 1.64.0 to 1.66.0, with a follow-up commit that moves the
pinned official image to `mcr.microsoft.com/playwright:v1.66.0-noble` by index digest, the exact
`engines.node` to 26.15.0 (the Node of that image) and the lockfile root `engines` entry
accordingly. No Rust code, PAM path, daemon path, CI workflow or test assertion changes. Every
RPW-S1 condition of `tests/invariants/src/remote_playwright_contract.rs` still holds, and the
supply-chain facts were verified independently against the registries. No findings.

## 2. Test Changes

Mechanical listing over `target/candid_diff.patch`:

- Test files touched: `tests/browser/package.json`, `tests/browser/package-lock.json` (the bench
  manifest and lockfile; no spec file) and `scripts/remote_browser_tests.sh` (matched by the
  `tests?_` pattern through its name; it is the bench runner).
- Removed or changed assertions (`assert`, `#[test]`, `proptest!`, `should_panic`): none.
- New escape hatches (`#[ignore]`, `cfg(any())`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.

No test weakening: the change is a version pin move that the contract itself requires to stay
consistent (package version = image tag).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Scenario: version skew between package, lockfile and image. `package.json` devDependency,
  lockfile root devDependency, the three `node_modules/*` entries and their inter-dependencies are
  all `1.66.0`; the image tag is `v1.66.0-noble`, so RPW-S1 "image and package at one release"
  holds. PASS.
- Scenario: Node engine mismatch under `engine-strict=true` (`tests/browser/.npmrc:5`). The exact
  pin 26.15.0 matches the image's Node (stated by the author: `node --version` = v26.15.0, `npm ci
  --ignore-scripts` succeeded in the image); the packages' own `engines` require `>=20`, satisfied.
  The root `engines` in the lockfile matches `package.json`. `is_exact_semver` holds. PASS.
- Scenario: stale references. The runner comment (`scripts/remote_browser_tests.sh:36-37`) is
  updated with the new Node, npm and browser builds. Remaining `1.64` mentions are historical
  (`.github/dependabot.yml:17` title-length example, `AI/tester_contract_brand_reveal_web.md:92`
  past red-run record) and `Docs/CI_CD_AND_SECURITY.md:113` is version-agnostic. PASS.

### PAM Concurrency & Deadlines
- Not applicable: no file under `crates/` changes. PASS.

### Panic Safety & Fail-Closed
- Not applicable: no Rust or PAM code changes. The bench remains a dev-only test harness. PASS.

### Test Integrity & Anti-Weakening
- Scenario: a bump that silently relaxes the contract (extra package, install script, non-registry
  source). The lockfile is still v3, has exactly the root plus the three Playwright packages, no
  `hasInstallScript`, all `"dev": true`. Registry metadata of 1.66.0 shows no `scripts` for
  `playwright` and `playwright-core`. PASS.

### Memory, Bounds & Secrets
- Not applicable: no runtime code; no secrets, tokens or credentials in the diff. PASS.

### Supply Chain & Automation
- Image digest verified independently: `HEAD https://mcr.microsoft.com/v2/playwright/manifests/v1.66.0-noble`
  with `Accept: application/vnd.oci.image.index.v1+json` returned `content-type:
  application/vnd.oci.image.index.v1+json` and `docker-content-digest:
  sha256:34fd38488e4367bb217f88795119f8f07eb2822ee8684d7f24d3430945319bbe`, identical to
  `scripts/remote_browser_tests.sh:39` (multi-architecture index digest, as the comment states).
  PASS.
- npm integrity verified independently against `registry.npmjs.org`: the sha512 integrity values
  of `@playwright/test`, `playwright` and `playwright-core` 1.66.0 match the lockfile byte for
  byte; all `resolved` URLs are `https://registry.npmjs.org/`. PASS.
- Cooldown: `@playwright/test` 1.66.0 was published 2026-12-10T19:55:20Z, ten days before this
  review, beyond the 7-day cooldown. PASS.
- Script still references exactly one `mcr.microsoft.com/` image, used twice via
  `"$PLAYWRIGHT_IMAGE"`, and installs with `npm ci --ignore-scripts`. No workflow, permission or
  action pin changes. PASS.

### English-Only Policy
- The only prose change (runner comment) is English. PASS.

## 4. Detailed Findings & Action Items

None.

## 5. Final Verdict

**VERDICT: APPROVED**
