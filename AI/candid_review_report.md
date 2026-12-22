# Candid Review Report

- **Date**: 2026-12-22
- **Target Branch**: `feat/android-release-fingerprint`
- **Base (merge-base)**: `1286d052`
- **Reviewed-Diff-Fingerprint**: `d0373306f30c2e7238b84b47506dd252f64bf6e3f2d654f77f1bd7a951871738`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/467_android_release_fingerprint.md`,
  `Docs/CI_CD_AND_SECURITY.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/RELEASING.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/remote/src/lib.rs`, `crates/remote/tests/it/android_app_tests.rs`,
  `tests/invariants/src/android_release_signing_contract.rs`, `tests/invariants/src/setup_user_phase_contract.rs`

## 1. Executive Summary

The change replaces the all-zero placeholder `BUILT_IN_ANDROID_CERT_FINGERPRINT` in `soos-remote` with 32 byte
literals (owner decision of 2026-12-22, GitHub #735), updates the documents that called the constant pending,
adds matrix row ATW12 with three new tests, and migrates one existing invariant test whose placeholder case read
the real `lib.rs`. The only production change is a public constant (the SHA-256 of a public certificate, not a
secret). I checked that the 32 bytes, the hex string in the comment, the three test constants, the docs, the ADR
and the matrix all hold the same value, and ran the read-only `scripts/android_release_fingerprint.sh` against
the checkout: it prints `c6f055c6...80f1d` with exit 0. No cargo build or test was run (owner constraint: another
build was running), so the test results are reasoned from the code, not executed.

## 2. Test Changes (mechanical listing)

- Files touched: `crates/remote/tests/it/android_app_tests.rs` (1 test added),
  `tests/invariants/src/android_release_signing_contract.rs` (2 tests added, header comment updated),
  `tests/invariants/src/setup_user_phase_contract.rs` (1 test modified).
- Removed or changed assertion lines (`^-` with assert/#[test]/...): **none**.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none**.
- Inline `mod tests` changes: **none**.
- **Modified test** `test_spp_usb_install_only_of_a_verified_apk` (`setup_user_phase_contract.rs:4173-4202`):
  - Before: the `"is the placeholder"` skip case fed the real `crates/remote/src/lib.rs` (then `[0; 32]`) to
    `setup_android_app.sh` and expected one `[SKIP]` line with that reason, nothing fetched, nothing installed.
  - After: the same case uses the synthetic source `pub const BUILT_IN_ANDROID_CERT_FINGERPRINT: [u8; 32] = [0; 32];`,
    which is the exact text the real file had, with the same `check(..., "is the placeholder", false)`. The other three
    "cannot be read" cases are unchanged.
  - Added: the real `lib.rs` is now fed to the helper with `FAKE_SIGNERS` set to one signer equal to the owner digest,
    and the exact `[DONE] ... (signature verified)` line plus an `adb install` call are required. Then `pinned` is restored
    before the later cases, so they still run against the synthetic pinned source as before.
  - Verdict: the placeholder refusal still covers the same input and the same expectations. The real-checkout
    case now asserts more: a plausible wrong constant fails it, because the helper would print
    "not signed by the pinned release certificate". The original case could no longer hold once the real
    constant changed, so the migration is required. The owner authorization is claimed in the code comment
    and in walkthrough 467 §4, and I cannot verify it from the diff. **Coverage is kept and strengthened.**
- New ATW12 tests can fail on a wrong implementation. All three check the exact 64-hex value: the constant bytes,
  the `AA:BB` form in the built-in `assetlinks.json`, and the script's stdout plus exit 0. The doc test checks for
  the stale "placeholder pending" wording. As a side effect, the existing `test_atw5_config_values_never_reach_debug_or_errors`
  (which asserts `Debug` of `AndroidAppConfig::built_in()` never prints the built-in fingerprint) now checks a
  non-trivial value.

## 3. Deep Reasoning Audit

### Logic & Architecture
- I parsed the new constant with the fingerprint script (`[0x..]{32}` with a trailing comma, spread over two rustfmt
  lines, and exactly one declaration: the doc comment holds the hex but not the `DECL` prefix). The script exits 0 and
  its output matches. PASS.
- `test_atw11_fingerprint_script_prints_the_pin_and_refuses_the_placeholder` accepts real exit `0 | 1`: still PASS.
- `test_atw7_owner_signing_step_is_documented` needs `OWNER DECISION` and `Docs/RELEASING.md` in the comment block
  just before the declaration. The new comment has both (`OWNER DECISION of 2026-12-22`, `` `Docs/RELEASING.md` section 2.7 ``).
  PASS. The RELEASING §2.7 needles of ATW7 and ATW11 (`no APK`, `never printed`, `reuse`, `separate pull request`,
  `backup`, `losing it`, `dedicated`, `never in the repository`, `Temurin 17.0.16+8`) are all still present. PASS.
- The placeholder refusals in `android_release_fingerprint.sh` (exit 1) and `setup_android_app.sh` (skip) are unchanged,
  so a revert to `[0; 32]` still fails closed in CI and setup. PASS.
- I cannot check from the repository that the value is the real certificate of the owner's key. The hardware check ATW9
  against the first signed release is the real confirmation. Residual, not a defect.

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. N/A, PASS.

### Panic Safety & Fail-Closed
- The production change is a `const` array with no new code path. A wrong value only means Chrome shows an address bar,
  CI refuses to sign (the signer does not match), and setup skips the USB install. All of these fail closed. PASS.

### Test Integrity & Anti-Weakening
- See section 2: no assertion removed, one owner-authorized migration that keeps the placeholder case byte-identical
  and adds a positive real-checkout case. PASS.

### Memory, Bounds & Secrets
- The value is the SHA-256 of a public signing certificate, which is published by design in `assetlinks.json`. No
  keystore, password or `SOOS_ANDROID_*` secret appears in the diff. The docs name the local keystore path and alias
  (`~/soos-android.jks`, `soos`), which RELEASING §2.7 already used in its `keytool` commands. These are not secrets. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. PASS.

### English-Only Policy
- All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/invariants/src/android_twa_contract.rs:1627-1630,1672` (not in the diff): the ATW7 doc comment
  still says the built-in fingerprint "stays a marked placeholder until the owner sets it", and its assertion message
  says "the placeholder is marked". The assertion still passes, but the wording is now stale. It can be refreshed in
  a follow-up without changing the check.
- **[SUGGESTION]** The owner hex string is duplicated in three test files (`android_app_tests.rs:846`,
  `android_release_signing_contract.rs:455`, `setup_user_phase_contract.rs:4194`). This is acceptable as independent
  expectations. A future key rotation has to update all three (and the docs that the ATW12 doc test pins).

## 5. Final Verdict

**VERDICT: APPROVED**
