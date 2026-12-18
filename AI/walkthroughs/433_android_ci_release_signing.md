# Walkthrough 433 — CI Signs the Release APK

- **Date**: 2026-12-18
- **Issue**: GitHub #735 (owner decision of 2026-12-13 posted on the issue) — **Branch**:
  `feat/android-ci-release-signing`
- **ADR**: amendment 2026-12-13 of ADR 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install"
  (amends decision 2, item (3) and PR 4 items (b) and (c)); cross-reference on ADR 2026-12-09 "Release Versioning,
  Changelog, SSH Release Signing and a Draft-Only Tag Workflow"
- **Matrix criteria**: ATW10–ATW11 (new); RLW5, RLW7 and ATW7 amended

## 1. Context

PR #796 made the release APK reproducible and left signing to the owner: rebuild locally, compare the hash, sign
with `apksigner`, attach to the draft. The owner decided on 2026-12-13 that CI signs it instead. The key is stored
once as secrets; every release then gets a signed `soos-android.apk`, and the fingerprint stays fixed so the
built-in `[android]` default keeps working.

## 2. Design

- **Job `android-apk`** (`Release: signed Android APK`) in `.github/workflows/release.yml`, after `verify` and
  `draft`. A reusable call of `android.yml` was rejected: that workflow also runs on pull requests and must keep
  no secret, and the APK must belong to the verified tag and attach to the draft that `release.yml` creates.
- **Scope**: `if:` limits it to `soos-security/soos`, the `push` event and `refs/tags/v*`; the workflow keeps its
  tag-only trigger. Environment `release` (required reviewer, `v*` deployments only) holds the four secrets
  `SOOS_ANDROID_KEYSTORE_B64`, `SOOS_ANDROID_KEYSTORE_PASSWORD`, `SOOS_ANDROID_KEY_ALIAS` and
  `SOOS_ANDROID_KEY_PASSWORD`. `contents: write` on this job and `draft` only.
- **Steps**: secret check (notice and `present=false` when one is missing, every later step gated on it) →
  checkout of the verified commit → `scripts/android_release_fingerprint.sh` (fails on the placeholder before any
  build) → the same toolchain and two builds as `android.yml` → sign: hash of the unsigned APK rechecked, keystore
  decoded into `$RUNNER_TEMP` under `umask 077` and `chmod 0600`, `apksigner sign` with `--ks-pass env:` and
  `--key-pass env:`, keystore removed, `apksigner verify --print-certs` must show exactly one signer equal to the
  pin → `always()` keystore removal → tag object recheck → `gh release upload` of `soos-android.apk` and
  `soos-android.apk.sha256`.
- **`scripts/android_release_fingerprint.sh`**: prints `BUILT_IN_ANDROID_CERT_FINGERPRINT` as 64 lower-case hex
  digits; exit 1 for the all-zero placeholder (or 32 zero literals), exit 2 for anything that is not one
  declaration of `[0; 32]` or exactly 32 `0x..` literals. It reads one file and never a key.
- `::add-mask::` is not used: the four values are secrets, which GitHub masks, and no step derives a printable
  secret from them. The fingerprint is public.

## 3. Tests (`tests/invariants/src/android_release_signing_contract.rs`)

- ATW10: tag-only trigger and job condition, environment, permissions; SHA pins, verified commit, toolchain lines
  equal to `android.yml`, build order; skip with a notice; keystore in `$RUNNER_TEMP`, 0600, removed in
  `always()`; fingerprint check before the tag recheck and the upload, upload of the two files only; secrets only
  as `env:` values of two steps, never printed.
- ATW11: the fingerprint script on fixtures (pinned, placeholder, zeros, 31 bytes, two declarations, none, bad
  hex) and on the real file; owner guide, ADR, matrix and this walkthrough.

## 4. Assertions amended (old → new)

- RLW5: exactly one `contents: write`, on `draft` → exactly two, on `draft` and `android-apk`.
- RLW7: `secrets.` and `gh release upload` forbidden in all of `release.yml` → forbidden outside `android-apk`;
  `GH_TOKEN:` once in the file → once outside `android-apk`, twice in the file; job names list gains
  `Release: signed Android APK`. The verified-commit check now also covers `android-apk` (added, not relaxed).
- ATW7 (workflow): `release.yml` never mentions `android`, `.apk` or `apksigner` → only its `android-apk` job does.
- ATW7 (docs): heading `### 2.7 Android app APK (owner-signed)` → `### 2.7 Android app APK (signed by CI)`; every
  other needle kept (the manual path stays as the fallback).

## 5. Owner steps (once)

Reuse or create the key, compare its fingerprint with the script (change the constant by a separate pull request
if needed), set the four secrets with `gh secret set ... --env release`, keep an offline backup
(`Docs/RELEASING.md` §2.7).

## 6. Not verified here

No Gradle, Android or GitHub run: the first real run is the first release tag with the secrets set. While
`BUILT_IN_ANDROID_CERT_FINGERPRINT` is the placeholder, the job fails closed when the secrets are set and skips
when they are not.
