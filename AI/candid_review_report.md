# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `feat/android-ci-release-signing`
- **Base (merge-base)**: `6ba60574` (rebased onto main with #855; `git range-diff` shows the three commits identical, tests re-run green)
- **Reviewed-Diff-Fingerprint**: `c3f2ee67bc467577d53222adcbc2de5969ae5e360e1b2bd2e3fc01cfe231a49c`
- **Audited Files**: `.github/workflows/release.yml`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/433_android_ci_release_signing.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/RELEASING.md`,
  `Docs/REMOTE_COMPANION.md`, `scripts/android_release_fingerprint.sh`,
  `tests/invariants/src/android_release_signing_contract.rs`, `tests/invariants/src/android_twa_contract.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/release_tag_workflow_contract.rs`

## 1. Executive Summary

GitHub #735 (owner decision of 2026-12-13): a new `android-apk` job of `release.yml` builds the
release APK of the verified commit twice, signs it with the keystore from four environment
secrets, checks a single signer whose certificate SHA-256 equals `BUILT_IN_ANDROID_CERT_FINGERPRINT`,
re-checks the tag object, then attaches `soos-android.apk` and its `.sha256` to the draft. The
job is fail-closed on every path that was tried. The changes to the RLW5, RLW7 and ATW7 assertions
are narrow, and the new ATW10 and ATW11 contracts re-pin the exempted constraints for the new job.
No CRITICAL or MAJOR finding. The three MINOR or SUGGESTION items below are optional.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: `android_release_signing_contract.rs` (new), `android_twa_contract.rs`,
  `lib.rs` (module registration), `release_tag_workflow_contract.rs`.
- No new `#[ignore]`, `should_panic`, tolerance or epsilon.
- Removed or changed assertions:
  - **RLW5**: the "exactly one job writes" check (`1`, draft) becomes "exactly two" (`2`), and
    each of `draft` and `android-apk` must hold `contents: write`. `verify` and `build` stay
    read-only, and the top-level `contents: read` stays. This is justified by the owner decision
    (ADR amendment). It is narrow: a third writer still fails.
  - **RLW7**: the forbidden-token scan (`secrets.`, `gh release upload`, `upload-artifact`, …)
    now runs on the workflow minus the `android-apk` job. `GH_TOKEN:` is pinned to 1 outside that
    job and 2 in total. The `${{` inside `run:` injection scan still covers the whole file,
    the new job included. The exempted constraints are re-pinned for the job by ATW10: one
    `gh release upload`, one `GH_TOKEN`, no debug APK, secrets only in specific steps, no echo,
    and no `upload-artifact` or cache. This is justified and narrow.
  - **RLW7 (verified commit)**: `android-apk` is added to the jobs that must check out
    `github.sha` and compare it with the verified commit. This strengthens the test.
  - **ATW7**: "release.yml never mentions android, .apk or apksigner" becomes "no job other than
    `android-apk` mentions them". The section heading needle changes to "(signed by CI)". This is
    justified by the owner decision. See MINOR-1 for the slice boundary.
- Every new test runs a real check: ATW11 executes the script on fixtures for the exit codes 0, 1 and 2.

## 3. Deep Reasoning Audit

### Logic & Architecture
Scenarios tried:
- **Draft failed**: `needs: [verify, draft]` means the job never runs. PASS.
- **Placeholder constant (the current `[0; 32]`)**: the script exits 1 before any build. I ran
  it on the branch: exit 1, empty stdout. The job fails red and attaches nothing. PASS.
- **Non-canonical constant**: an `[0x00, …]` form that is all zeros also exits 1. A malformed
  value or a duplicate declaration exits 2. PASS.
- **Unsigned APK swapped between the build and signing**: the step re-hashes the file against
  `steps.build.outputs.apk_sha256`. PASS.
- **Re-run after a partial upload**: `gh release upload` without `--clobber` fails on an
  existing asset. PASS (it fails closed).

### PAM Concurrency & Deadlines
Not touched (no PAM code changes). PASS.

### Panic Safety & Fail-Closed
Scenarios tried:
- **Wrong key in the secrets**: the digest differs, the signed APK is deleted, the step exits 1,
  and the upload step is skipped. PASS.
- **Two signers, or a change in the `apksigner` output format**: the line count is not 1, or the
  digest is empty, so the job fails. PASS.
- **Corrupt base64**: `base64 -d` fails under the step shell's `-eo pipefail`. PASS.
- **Empty `EXPECTED_FINGERPRINT`**: the `[[ =~ ^[0-9a-f]{64}$ ]]` check fails, and errexit
  applies to a failed `[[`. PASS.
- **Upload order**: the signer check, then the tag-object re-check, then the upload. Each step
  depends on the success of the previous one. PASS.

### Test Integrity & Anti-Weakening
See section 2. The test changes are narrow, and the exempted constraints are re-pinned.
`cargo test --locked -p soos-invariants --all-features --lib` passes with each filter:
`release` (63 passed), `android` (61 passed), `atw` (36 passed).

### Memory, Bounds & Secrets
Scenarios tried:
- **Logs**: no `set -x` and no `echo` of a secret. The passwords reach `apksigner` through
  `env:KS_PASS` and `env:KEY_PASS`, not its argv. GitHub masks the secrets.
- **Keystore**: created under `umask 077` in `$RUNNER_TEMP`, `chmod 0600`, deleted right after
  signing and again in an `if: always()` step.
- **Artifacts and cache**: no cache in `setup-java`, no `upload-artifact`, and the keystore is
  never under the workspace. PASS.
- The key alias goes on the `apksigner` command line. It is masked in logs and is not
  confidential (SUGGESTION-3).

### Supply Chain & Automation
Scenarios tried:
- **Forks, pull requests and branches**: the trigger is `push: tags: v*` only. The job also
  requires `github.repository == 'soos-security/soos'`, `push` and `refs/tags/v`, and runs in
  the environment `release`. A fork's tag push skips the job. PASS.
- **Injection**: `github.ref_name` and the `needs.*` outputs reach the shell only through
  `env:`. No `${{` appears inside `run:`, and RLW7 scans the whole file. The tag is already
  validated by `release_verify_tag.sh` in `verify`. PASS.
- **Pinning and permissions**: `checkout` and `setup-java` are pinned by a 40-hex SHA, and
  `persist-credentials: false` is set. The job-level permission is `contents: write` only, which
  is needed for the upload. The token is handed only to the upload step. PASS.
- **Same-job isolation**: the Gradle build (third-party plugins under
  `--dependency-verification strict` and `--no-daemon`) runs in the same job before the secrets
  enter the signing step. See SUGGESTION-2.

### English-Only Policy
All code, comments, docs, the ADR amendment and the walkthrough are in English. PASS.
The docs match the workflow on: the four secret names, 0600, `always()`, the placeholder
failing before the build, the single-signer check, and the manual fallback.

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/invariants/src/android_twa_contract.rs` (ATW7). `apk_job` is sliced from
  `\n  android-apk:\n` to the end of the file, so a job added after `android-apk` would also be
  exempt from the "no APK mention" check. Use the job-bounded `job()` helper, as RLW7 does, in a
  later change. It is not exploitable today, because `android-apk` is the last job.
- **[SUGGESTION]** `.github/workflows/release.yml` `android-apk`. The signing step runs in the
  same job, after build steps that execute third-party Gradle code. That code could leave a
  process behind or tamper with `$ANDROID_HOME/build-tools`. `--no-daemon` and strict dependency
  verification mitigate this. Stronger isolation would need a separate signing job, which
  conflicts with the "no Actions artifact" rule, so this is noted only as residual risk.
- **[SUGGESTION]** `--ks-key-alias "$KEY_ALIAS"` puts the alias on the command line. It is not
  confidential, so no change is needed.

## 5. Final Verdict

**VERDICT: APPROVED**
