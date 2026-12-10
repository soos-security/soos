# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `feat/android-twa-spec`
- **Base (merge-base)**: `b5d31fa`
- **Reviewed-Diff-Fingerprint**: `bd2647db4fb234df63c029a27a80d179abbe44578ab44e1b28de82679f43b1a7`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_android_twa.md`, `AI/walkthroughs/312_android_twa_spec.md` (`AI/plan_evaluator_report.md` is excluded from the patch by design)

## 1. Executive Summary

Docs-only PR 1 of epic #735. No file outside `AI/` changed. `git diff origin/main` on `AI/DECISIONS.md`,
`AI/VERIFICATION_MATRIX.md` and `AI/BACKLOG.md` shows additions only (1, 13 and 15 lines), so the merge of main kept every
other component intact. Spec, ADR, matrix, backlog and walkthrough agree on: one https QR `#enroll=<code>`, `intent://`
link without a code, pairing confirmed by the user, heartbeat opt-in, `release.yml` unchanged, `[android]` as an
optional override. Two minor factual inaccuracies in the spec's problem statement; nothing blocking.

## 2. Test Changes (mechanical listing)

No test, fixture or source file is in the patch (`git diff origin/main --name-only` lists only `AI/` files). No removed
assertions, no escape hatches. The retirement of the ANA/ATR/AHB/AAF invariants is announced (ADR item 6, owner-approved)
but not performed here; it lands in PR 2. The matrix still carries those 47 rows as verified until then, which is consistent.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Spot-checked references: `OriginPolicy::WebOrAndroidApp` at `auth.rs:423` (inside the cited 420-426), `ANDROID_ORIGIN_PREFIX`
  at `lib.rs:320`, `AndroidRequiresFunnel`/`AndroidRequiresRpId` exist, `minSdk = 34`, `USE_BIOMETRIC` in `android_build.sh`,
  `app.js:2724` `[android]` in the tour text, `readme_contract` ~867-874, `SDP1/SDP15-SDP23`, `android_app_tests.rs` and
  `remote_android.toml` exist, `scripts/setup_android.sh` indeed does not exist, `setup.sh` has `[java]=android [unzip]=android`,
  `CI_CD_AND_SECURITY.md:82` mentions the android group, `REMOTE_COMPANION.md` has two `## 2j` headings (1304, 1382). All PASS.
- "23 files, 2,806 Kotlin lines" matches `android/app/src/main`; 12 JVM test files match. PASS.
- Retired invariant files: 4 listed files total 3,164 lines. PASS (see finding on 4,446).
- ADR supersedes exactly item (1) "Native, not a Trusted Web Activity" of ADR 2026-10-13 and names the amendments it
  affects; ADR 2026-12-09 and RLW7 are explicitly left unchanged and the owner (not CI) signs and attaches the APK, which
  does not contradict RLW7 ("creates only a draft, never uploads"). PASS.
- Scenario tried: pairing replay. The code travels only in the https QR (tailnet-only registration) and never in the intent
  link; the intent link names the package; re-pairing always asks. No contradiction found with the registration model.

### PAM Concurrency & Deadlines
No code touched. PASS.

### Panic Safety & Fail-Closed
No code touched. The heartbeat rule treats any HTTP response as reachable; a failure raises a notification only
(fail-noisy, not an access path). PASS.

### Test Integrity & Anti-Weakening
Nothing weakened; ATW2-ATW8 are honestly marked Pending with the PR that will deliver them, ATW1 Verified by the docs.
`cargo test -p soos-invariants -- matrix_citations walkthrough adr backlog sync_issue`: 65 passed, 0 failed.

### Memory, Bounds & Secrets
No code. The spec keeps the one-time code at 300 s, the same attempt limit and `0600` file as `enroll-code`; the code is
not in the intent link. PASS.

### Supply Chain & Automation
No workflow or manifest changed. The planned QR crate is subject to `cargo deny` (stated). PASS.

### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `AI/architect_spec_android_twa.md` section 1 — "Five invariant files (4,446 lines) and 59 matrix rows keep the two
  copies byte-equal": the 4,446 total includes `remote_android_contract.rs` (1,282 lines, web/PWA, which stays per section 4
  and ADR item 6); the four retired files are 3,164 lines and 47 rows (ANA, ATR, AHB, AAF), the 12 RAN rows belong to the
  web file. Correct to "four files (3,164 lines) and 47 rows" before PR 2 relies on the figures.
- **[SUGGESTION]** `AI/walkthroughs/312_android_twa_spec.md` and the ADR are dated 2026-12-11 while the commits are
  dated 2026-12-10; harmless, but align the date if the PR merges on the 10th.

## 5. Final Verdict

**VERDICT: APPROVED**
