# Walkthrough 390: Reproducible Release APK, Owner Signing and the Three-Step Install

GitHub #735 (Android TWA rebuild), PR 4 of the plan in `AI/architect_spec_android_twa.md` §3.6.
Branch `feat/android-release-apk`. Closes #498 (the only supported Android artifact was a
debuggable debug build). ADR 2026-12-11 "Android App as a Trusted Web Activity Shell With a
One-QR Install", amendment item (10). Matrix rows ATW7–ATW9 and the migrated SDP rows.

## Context

PR 2 rebuilt the app as a Trusted Web Activity and PR 3 added `soos-remote phone`. The build
script still produced only `app-debug.apk`, which is debuggable: with adb access, a debugger
could attach to the app. `setup.sh` still carried the dead scaffolding of the never-written
`--android` opt-in (the `android` package group, the `java` and `unzip` tools) and ~150 lines that
read, carried over and re-rendered an `[android]` table, with a Funnel refusal that `soos-remote`
no longer enforces. The install guide was the 17-step native-app text under a second `## 2j.`
heading.

## Change

- **Build script** (`scripts/android_build.sh`): tasks `testDebugUnitTest lintDebug
  assembleRelease`; the checked APK is `app-release-unsigned.apk`. `check_release_apk` runs
  `aapt2 dump badging` and fails on `application-debuggable`, on another application id or on a
  version other than the one derived from `[workspace.package] version`
  (`versionCode = major*10000 + minor*100 + patch`, each part at most 99, passed as
  `-Psoos.versionName` / `-Psoos.versionCode`). New modes: `release [<sha256>]` rebuilds from
  clean (`--rerun-tasks clean assembleRelease`), runs the checks, prints the SHA-256 (also to the
  job summary) and fails when it differs from the given one; `version` prints the derived version
  without a JDK. The script never reads a key and never signs.
- **Gradle** (`android/app/build.gradle.kts`): version from the two properties (configuration
  fails without them), `vcsInfo.include = false` on the release build type, every `*ArtProfile*`
  task disabled, dependency info already off, no signing config.
- **CI** (`.github/workflows/android.yml`): job `android-release`, "Android (release build)", also
  on `v*` tags; step 1 `android_build.sh ci` writes `apk_sha256`; step 2 passes it through the
  environment to `android_build.sh release "$APK_SHA256"`. Timeout 60 min for the two builds.
  Same pins, `contents: read`, no secret, no APK upload. `release.yml` and `ci.yml` untouched.
- **Fingerprint**: `BUILT_IN_ANDROID_CERT_FINGERPRINT` stays all zeros, now marked
  "OWNER DECISION PENDING" with a pointer to `Docs/RELEASING.md` §2.7. No key was generated.
- **Setup cleanup**: `REQUIRED_TOOLS` loses `[java]=android [unzip]=android`;
  `check_build_deps.sh` loses the `android` group; `setup.sh` loses `ANDROID_PACKAGE`,
  `MAX_ANDROID_CERT_FINGERPRINTS`, `FILE_ANDROID_FPS`, `parse_android_fps`,
  `USER_ANDROID_DROPPED`, the render of the table, the managed-grammar and user-file table
  handling, the "cannot sign in" note and the Funnel preflight refusal. A file with an `[android]`
  table is now a user file: backed up, rewritten with its top-level keys, and the table named in
  the "not carried over" list like any other table. `tests/docker/setup_packages_test.sh` drops
  the group and its Fedora JDK known gap.
- **Docs**: `Docs/REMOTE_COMPANION.md` §2o "Android app (Trusted Web Activity)" (three install
  steps, pairing, full screen, self-built override, PC unreachable alerts, CI, owner check)
  replaces the second §2j, with the cross-references, §4, §5, §7, §8 and §9 updated;
  `Docs/RELEASING.md` §2.7, release step 6 and owner checklist item 8; `Docs/CI_CD_AND_SECURITY.md`
  (Android workflow section, `setup-packages` row); `Docs/PACKAGING_AND_PROVISIONING.md`;
  `Docs/NIXOS.md` §7; `README.md`.

## Contracts (TDD)

New tests in `tests/invariants/src/android_twa_contract.rs`: ATW7 (build script, version formula
run on scratch `Cargo.toml` files, Gradle reproducibility, workflow double build, owner step and
marked placeholder) and ATW8 (scaffolding removed, three-step guide). The red run failed 15 of
the selected tests (`atw7`, `atw8`, `sdp`); the two build-script tests passed in that run because
the script had been edited first.

Migrated contracts (the removed scaffolding, approved by ADR item 6 and spec §4), old → new:

- SDP1 `test_sdp1_companion_and_android_groups` → `test_sdp1_companion_group_and_no_android_group`:
  the three `android` lists, the `*_ANDROID=(` arrays and the `|android>` usage are no longer
  required; the `android` group must exit 2 like an unknown group.
- SDP2: token threshold `>= 18` → `>= 12` (the eight android tokens are gone);
  `scripts/setup_android.sh` dropped from the scanned files (also in SDP3).
- SDP4: `("java", "android")`, `("unzip", "android")` removed; both keys must be absent; the
  `SCOPES` list drops `android`.
- SDP5: `ANDROID_PACKAGE` and `MAX_ANDROID_CERT_FINGERPRINTS` must be absent (were required).
- SDP15–SDP18: "managed grammar keeps a trailing `[android]` block", "user block carried over",
  "binding needs Funnel" (exit 2) and "non-strict table dropped with a note" → "managed file
  with the table is backed up without it", "user table not carried over", "never needs Funnel"
  (exit 0), "setup renders no table".
- SDP22: the Docker test needle `build gui models companion android` → `build gui models companion"`.
- SDP23: "render byte-equal to the fixture" → "the fixture is not a setup render" (setup writes it
  without the table).
- SDP24: PACKAGING needle `<build|gui|models|companion|android>` → `<build|gui|models|companion>`.
- Harness: `managed()` lost its `[android]` parameter; the fake `soos-remote` no longer refuses
  `[android]` without Funnel.

## What only CI or the owner can verify

- Gradle cannot run on the development host: the release build, the `vcsInfo` and ArtProfile
  settings, the strict dependency verification of `assembleRelease` (if the metadata lacks a
  release-only artifact, the job fails and the owner re-bootstraps), the `aapt2` checks and the
  byte equality of the two builds are first proven by the `Android (release build)` run.
- The owner creates the signing key, sets the fingerprint and runs the release step and the
  hardware check (ATW9).
- Not touched: `.github/workflows/ci.yml` still says "companion and android groups" in the comment
  of job 6i (another PR owns that file).
