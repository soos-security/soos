# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/android-release-apk`
- **Base (merge-base)**: `4520ccc6` (origin/main after #794 and #795; head `b3356a90`)
- **Rebase check**: the branch was rebased from `c42948a7` onto `4520ccc6`.
  - `git range-diff`: the fixup is identical (`d63eacd4` = `b3356a90`). The main commit
    (`749c8600` → `ddf45d1e`) differs only in one context line of `Docs/CI_CD_AND_SECURITY.md`,
    which comes from #793 on main.
  - Damage check: one ADR amendment item (10) in `AI/DECISIONS.md`, no duplicate matrix IDs in
    `AI/VERIFICATION_MATRIX.md`, a single walkthrough 390, and no conflict markers in `README.md`,
    `Docs/` or `AI/`.
  - The findings and test results below were made on the pre-rebase content, which this patch
    does not change. The coordinator re-runs the invariants after the rebase.
- **Reviewed-Diff-Fingerprint**: `aa47e8f61cb521a5c7c294c28ba44df5246d724428209256939dd9b589cacae5`
- **Audited Files**: `.github/workflows/android.yml`, `AI/BACKLOG.md`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/390_android_release_apk.md`,
  `Docs/CI_CD_AND_SECURITY.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/RELEASING.md`, `Docs/REMOTE_COMPANION.md`, `README.md`, `android/app/build.gradle.kts`,
  `crates/remote/src/lib.rs`, `crates/remote/tests/it/setup_render_tests.rs`, `flake.nix`,
  `scripts/android_build.sh`, `scripts/check_build_deps.sh`, `scripts/setup.sh`,
  `tests/docker/setup_packages_test.sh`, `tests/invariants/src/android_twa_contract.rs`,
  `tests/invariants/src/setup_deps_contract.rs`

## 1. Executive Summary

This is PR 4 of GitHub #735 (spec `AI/architect_spec_android_twa.md` §3.4 and §3.6). It closes
#498.

- **Build script.** It now builds only the unsigned, non-debuggable release APK. It checks the
  APK with `aapt2`: the permission allowlist, no `application-debuggable`, the application id and
  the version. The version comes from `[workspace.package] version`. A new `release [<sha256>]`
  mode checks reproducibility.
- **Workflow.** The Android workflow builds the APK twice and compares the SHA-256.
- **Setup cleanup.** The dead Android scaffolding of `setup.sh` and `check_build_deps.sh` is
  removed.
- **Docs.** `Docs/REMOTE_COMPANION.md` and `Docs/RELEASING.md` are rewritten.
- **Fingerprint.** The owner's certificate fingerprint stays a marked all-zero placeholder.

No CRITICAL or MAJOR finding.

- One deliberate deviation from the literal spec text: setup drops an existing `[android]` table
  instead of leaving it untouched. It is fail-safe and documented in the ADR amendment and the
  user docs. It is flagged for owner confirmation.
- The first review of this branch (fingerprint `d705b086…`) had MINOR-1 and SUGGESTION-1 to
  SUGGESTION-3. The fixup commit `d63eacd4` resolves all four (see section 4). MINOR-2 stays open
  for the owner.

Tests run (shared lock, `CARGO_TARGET_DIR=/home/willi363/projet/soos-wf/target`):

| Command | Result |
|---|---|
| `-p soos-invariants`, filter `android_twa` | 28 passed (with the new ATW7 release-hash test) |
| `-p soos-invariants`, filter `setup_deps` | 50 passed |
| `-p soos-invariants`, filter `sdp` | 28 passed |
| `-p soos-remote --test it android` | 33 passed |
| full `-p soos-invariants` | 1327 passed (first review; the delta adds one test and changes no other) |

Gradle, `aapt2` and the byte equality of two builds cannot run on this host, which has no JDK and
no Android SDK. Only the `Android (release build)` CI run proves them.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched:
  - `crates/remote/tests/it/setup_render_tests.rs` (doc comment only);
  - `tests/docker/setup_packages_test.sh`;
  - `tests/invariants/src/android_twa_contract.rs` (ATW7 and ATW8 added by this branch; the
    fixup adds `test_atw7_release_refuses_an_empty_expected_hash_before_gradle`, and changes the
    needle of this branch's own `test_atw7_workflow_builds_twice_and_compares` to the two-line
    `run:` block, which also requires the `test -n` guard before the rebuild);
  - `tests/invariants/src/setup_deps_contract.rs`.
- No `#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance or epsilon was added.
- No inline `mod tests` was touched.

Each removed or changed assertion is checked against these spec lines:

- §3.4: "drop `AndroidRequiresFunnel`", and setup "never renders one", its table handling "goes
  away".
- §3.6: remove `[java]=android [unzip]=android` and the table rendering, the `check_build_deps.sh`
  android group, and the references to the never-written `scripts/setup_android.sh`.
- §4: SDP1 and SDP15–SDP23 are listed for migration.

| Contract | Change | Justified | Strict counterpart |
|---|---|---|---|
| SDP1 | The three `android` package lists and the `*_ANDROID=(` arrays are no longer required. | §3.6 removes the group. | `android` must exit 2, like an unknown group. No `_ANDROID=(` may remain. The usage is pinned to the new form. |
| SDP2 | The token floor goes from 18 to 12, and `scripts/setup_android.sh` is no longer scanned. | §3.6 | 12 is exactly the three 4-token companion arrays, so there is no slack. The scanned file never existed. |
| SDP3 | `scripts/setup_android.sh` is no longer scanned. | §3.6 (the file was never written) | Unchanged otherwise. |
| SDP4 | The `java` and `unzip` → `android` pairs are removed, and so is the `android` scope. | §3.6 | Both keys must be absent. |
| SDP5 | `ANDROID_PACKAGE`, `MAX_ANDROID_CERT_FINGERPRINTS` and their cross-checks against Gradle and `soos-remote` are removed. | The constants are deleted with the table handling (§3.4). | Both names must be absent. The application id stays pinned by ATW2 `test_atw2_min_sdk_29_and_application_id` and by the new `aapt2` check. |
| SDP15–SDP16 (fixup: SDP16 now pins the exact phrase "not carried over (names only, see the backup): [android]" for every case, so it is stricter) | "Managed or user table carried over" becomes: backed up byte for byte, rewritten without the table, named among the tables not carried over, no fingerprint printed, idempotent. | §3.4 "never renders one", plus the deviation discussed in section 3. | Exact file equality and exact backup equality. Not looser. |
| SDP17 | Exit 2 with "needs Funnel" becomes exit 0 with no refusal. | §3.4 drops `AndroidRequiresFunnel`. The fake `soos-remote` follows the real one. | Exact exit code and file content. |
| SDP18 | "Non-strict table not carried over, with a note" becomes "setup renders no table header", checked by behavior and statically. | §3.4 | New and strict. |
| SDP22 | The Docker needle `...companion android` becomes `...companion"`. | §3.6 | The closing quote makes the needle stricter: no group can be appended after it. |
| SDP23 | "Render byte-equal to the fixture" becomes "the fixture is not a setup render; setup writes exactly the part of the fixture before `[android]`". | §3.4 | Exact equality with that part. |
| SDP24 | The usage needle loses `\|android`. | §3.6 | Exact. |
| `setup_packages_test.sh` | The android group, `KNOWN_GAPS` and the `fedora:android:java` gap are removed. The tool floor goes from 5 to 3. | §3.6 | 3 is exactly the three companion tools (`jq`, `dig`, `curl`). The gap assertion goes with the group. |
| Harness | `managed()` loses its table parameter. The fake `soos-remote` no longer exits 78 on `[android]` without Funnel. | This mirrors the real service: PR 2 dropped the refusal (`crates/remote/tests/it/android_app_tests.rs:186`). | n/a |

Every migration is the strict counterpart of a removal that the spec or the issue requires. None
loosens unrelated behaviour. ATW1–ATW6 are untouched.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **`workspace_version`.** I tried these inputs:
  - a trailing comment on the `version` line or on the section header;
  - a pre-release (`1.0.0-rc.1`);
  - leading zeros (`01.2.3`);
  - `100.0.0`;
  - `0.0.0`.

  All of them fail closed (exit 1):
  - The regex refuses leading zeros, so `$(( ))` never reads a number as octal.
  - Every part is at most 99, so the largest code is 999999, far below Android's limit of
    2 100 000 000.
  - Code 0 is refused.

  The current workspace version `0.1.0` gives `versionName=0.1.0 versionCode=100` (checked with
  `android_build.sh version`).
- **Argument parsing.** `release ABC` exits 2, and so do extra arguments. Since the fixup,
  `release ""` also exits 2 before Gradle runs (checked locally). The new ATW7 test proves this
  with a stub Gradle: `""`, `abc` and 64 upper-case digits never reach it, and a valid hash does.
- **`check_release_apk`.** The grep for `application-debuggable` and the anchored first-line glob
  cannot be fooled by a version that only starts with the expected one: the glob includes the
  closing quote of `versionName='X'`. PASS.
- **Gradle.**
  - The build fails at configuration when the version properties are missing. That is fail
    closed, but it also means an Android Studio sync needs `-P` flags (see SUGGESTION-1).
  - `vcsInfo.include = false`.
  - The existing `dependenciesInfo` stays off.
  - The ArtProfile tasks are disabled (the F-Droid reproducibility pattern).
  - There is no `signingConfig`.

  This matches §3.6.
- **Setup drops `[android]` (requested focus 2).**
  - *What the spec says.* §3.4 says that setup "leaves an existing table untouched and never
    renders one", and that its table handling "goes away".
  - *What the branch does.* Any table marks the file as a user file. The file is backed up
    (exclusive, 0600, compared byte for byte) and rewritten with top-level keys only. `[android]`
    is named in the "not carried over" list. ADR amendment (10)(e) and `Docs/REMOTE_COMPANION.md`
    §2o record the choice.
  - *Security.* Fail-safe:
    - Dropping an override can only fall back to the built-in fingerprint, so it never adds a
      trusted app.
    - The table no longer grants a login origin, because PR 2 removed `android:apk-key-hash`. It
      only decides which app Chrome shows full screen.
    - Values are never printed: SDP15 asserts that `FP_A` is absent from the output.
  - *User impact.* A self-builder loses full screen after each setup re-run, until they copy the
    table back from the backup. This is documented, and the run names the table.
  - *Why it helps.* A table left by the retired native-app guide replaces the built-in fingerprint
    (`crates/remote/src/config.rs:433`). It would keep the released app out of full screen
    forever.
  - *Verdict.* Acceptable and fail-safe, but it departs from the literal spec text. See MINOR-2
    (owner confirmation).

### PAM Concurrency & Deadlines

No PAM, daemon or IPC code is touched. N/A.

### Panic Safety & Fail-Closed

- **Shell.** The script runs under `set -euo pipefail`. Every external call is checked with
  `|| fail`. Expansions are quoted, and Gradle arguments go through arrays.
- **Comparison.** The reproducibility check is exact string equality against a value validated
  as 64 hex digits.
- **Placeholder.** The all-zero fingerprint matches no certificate, so it enables nothing: the
  asset links statement names no real app. PASS.

### Test Integrity & Anti-Weakening

- Section 2 lists every change. Each one is justified and strict.
- The filters `android_twa`, `setup_deps` and `sdp`, and `soos-remote --test it android`, pass.
- The full `soos-invariants` run also passed (1327 tests). `remote_offline_contract` (§2j) is not affected by
  renumbering the duplicate §2j to §2o.

### Memory, Bounds & Secrets

- No key, keystore, password or token is read or written.
- `GITHUB_OUTPUT` and `GITHUB_STEP_SUMMARY` receive only the hash and the version.
- The docs keep the signing key offline, out of CI and out of agent environments.
- `remote.toml` handling keeps the existing bounded read (`head -c MAX_REMOTE_CONFIG_BYTES`) and
  the existing backup procedure.

### Supply Chain & Automation

- **Privileges.** Only `permissions: contents: read`. No `secrets.`. `persist-credentials: false`.
- **Pins.** Every action is pinned by a 40-hex SHA. No new action is added.
- **Hash handling.** The hash travels `steps.build.outputs.apk_sha256` → `env: APK_SHA256` →
  `"$APK_SHA256"`. Nothing is interpolated into a `run:` line. The step first runs
  `test -n "$APK_SHA256"`, and the script also checks that the value is 64 lower-case hex digits.
  An empty value is therefore refused twice.
- **Uploads.** The only upload is the existing bootstrap metadata, and only on failure in a
  bootstrap run. No APK is uploaded.
- **`release.yml`.** Untouched. ATW7 asserts that it never mentions android, `.apk` or
  `apksigner`.
- **Tag trigger.** The trigger combines `tags: ["v*"]` with `paths`. GitHub does not evaluate path
  filters for tag pushes, so the job runs on every release tag, as documented.
- **Risk, not a finding.** `assembleRelease` may need release-only artifacts that are missing from
  the 402 components of `verification-metadata.xml`. Strict verification then fails the job (fail
  closed), and the owner bootstraps again. The walkthrough records this.

### English-Only Policy

All code, comments, docs and test strings are in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR-1, RESOLVED in `d63eacd4`]** `scripts/android_build.sh` and
  `.github/workflows/android.yml`. An empty expected hash used to skip the comparison. Now any
  second argument passed explicitly must be 64 lower-case hex digits, or the script exits 2
  before Gradle. The workflow step also runs `test -n "$APK_SHA256"`. Both are pinned by ATW7.
- **[MINOR-2]** `scripts/setup.sh` (`classify_remote_config`, `parse_user_remote_config`).
  - *Deviation.* On a re-run, an existing `[android]` table is backed up and dropped, while spec
    §3.4 says setup "leaves an existing table untouched".
  - *Assessment.* Fail-safe, documented (ADR item 10(e), §2o) and well reasoned, but a
    user-visible change from the approved spec text.
  - *Action.* The owner confirms it in the PR, or the spec line is amended.
- **[SUGGESTION-1, RESOLVED]** §2o now documents the `-Psoos.versionName` and
  `-Psoos.versionCode` Gradle properties, for Android Studio and for `~/.gradle/gradle.properties`.
- **[SUGGESTION-2, RESOLVED]** The job summary names `app-release-unsigned.apk`.
- **[SUGGESTION-3, RESOLVED]** SDP16 pins the exact "not carried over" phrase.

## 5. Final Verdict

**VERDICT: APPROVED**
