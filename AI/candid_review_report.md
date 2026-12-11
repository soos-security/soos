# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `feat/android-twa-app`
- **Base (merge-base)**: `c14b5ab` (after merge commit `c1999a5` of `origin/main`)
- **Reviewed-Diff-Fingerprint**: `db6a5cf9d4ec352b37737cd0e123f6adf246bdf79cbb5a89cecdde5c7d4ff78c`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_android_twa.md`,
  `AI/auditor_report_android_twa.md`, `AI/walkthroughs/317_android_twa_shell.md`, `Docs/GUI_APPLICATION.md`,
  `Docs/NIXOS.md`, `Docs/REMOTE_COMPANION.md`, `README.md`, `android/app/build.gradle.kts`,
  `android/app/src/main/AndroidManifest.xml`, `android/app/src/main/java/org/soos/remote/{Launcher,LinkActivity,Heartbeat,Store}.kt`
  (new), every removed native source under `android/app/src/main/java/org/soos/remote/{alerts,auth,cards,config,data,heartbeat,net,tour,ui}/`
  and `MainActivity.kt`, `android/app/src/main/res/values/{colors,strings,themes}.xml`,
  `android/app/src/test/java/org/soos/remote/{OriginPolicyTest,ReachabilityTrackerTest}.kt` (new) and the 12 removed JVM
  test files, `android/build.gradle.kts`, `android/settings.gradle.kts`, `android/gradle/libs.versions.toml`,
  `android/gradle/verification-metadata.xml`, `crates/gui/src/{feature_control,onboarding}.rs`,
  `crates/gui/tests/remote_android_edit_tests.rs`, `crates/remote/assets/{app.js,index.html}`,
  `crates/remote/src/{auth,config,lib,main,routes,server,webauthn}.rs`, `crates/remote/tests/android_app_tests.rs`,
  `scripts/android_build.sh`, `tests/browser/fixtures.mjs`, `tests/browser/specs/pairing.spec.mjs`,
  `tests/invariants/src/{android_twa_contract,lib,readme_contract,remote_companion_contract,remote_cross_browser_contract,remote_owner_reachability_contract,remote_playwright_contract,remote_tour_contract}.rs`,
  removed `tests/invariants/src/{android_native_contract,android_heartbeat_contract,android_tour_contract,android_alerts_feedback_contract}.rs`.

## 1. Executive Summary

PR 2 of GitHub #735: the native Compose app (about 2,800 Kotlin lines) is replaced by a Trusted Web Activity
shell of four Kotlin files (`Launcher`, `LinkActivity`, `Heartbeat`, `Store`). `soos-remote` drops the
`android:apk-key-hash:` login origin and serves a `handle_all_urls` Digital Asset Links statement on every install
(the built-in placeholder fingerprint until PR 4, or the `[android]` override). The `[android]` table loses its
`rp_id` and Funnel requirements, and the GUI loses its matching Funnel refusal. `app.js` gains the `#enroll=` landing
with the "Open in the soos app" intent link. The diff matches ADR 2026-12-11 (items 1–9), spec revision 3
and auditor constraints C1–C30. There is no CRITICAL or MAJOR finding, only two MINOR notes and two suggestions (§4).

Local evidence on this host (shared target dir): `soos-remote --test android_app_tests` 22/22 green;
`soos-invariants` filtered on `android_twa`, `readme_contract`, `remote_companion`, `remote_cross_browser`,
`remote_owner_reachability`, `remote_playwright`, `remote_tour`, `remote_android` 95/95 green;
`soos-gui --test remote_android_edit_tests` 8/8 green; `scripts/android_build.sh ci` (assembleDebug, JVM tests,
lint, merged-APK permission check) BUILD SUCCESSFUL. The Playwright bench (`pairing.spec.mjs`) was not run here,
because the fixture server cannot start in this container; CI runs it.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- The patch adds no `#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, `@Ignore`, `test.skip` or `.only(`.
- **Retired (owner-approved, ADR 2026-12-11 item 6, spec §4)**: `tests/invariants/src/android_native_contract.rs`
  (ANA*), `android_tour_contract.rs` (ATR*), `android_heartbeat_contract.rs` (AHB*),
  `android_alerts_feedback_contract.rs` (AAF*) and the 12 JVM tests of the removed native features
  (`AlertsFeedbackTest`, `ApiJsonTest`, `CardModelTest`, `HeartbeatControllerTest`, `HeartbeatPolicyTest`,
  `HeartbeatTextsTest`, `PasskeyJsonTest`, `PcUrlTest`, `SessionCookieTest`, `SharedApiTest`, `SoosApiTest`,
  `TourControllerTest`). They pin code that no longer exists. `android_twa_contract.rs` (ATW2–ATW5),
  `OriginPolicyTest` and `ReachabilityTrackerTest` replace them.
- **`crates/remote/tests/android_app_tests.rs`** (spec §4 "Rust tests to migrate"): the `rp_id`/Funnel
  requirement tests become `test_atw5_config_android_needs_neither_rp_id_nor_funnel`. The app-origin acceptance
  tests (ANA2, login acceptance) become refusal tests (`test_atw5_app_origin_is_refused_by_the_verifier`,
  `test_atw5_login_refuses_the_app_origin`, `test_atw5_check_assertion_refuses_the_app_origin_for_every_purpose`).
  The byte-identical-404 and need-`rp_id` assetlinks tests become `test_atw5_asset_links_built_in_on_every_install`.
  The package, fingerprint, redaction, ordering, method and host tests are kept. ADR items 3–4 and ATW5 justify the change.
- **`crates/gui/tests/remote_android_edit_tests.rs`** GAK1/GAK3/GAK5/GAK6: the `FunnelRequiredByAndroid`
  refusal is migrated to "Funnel turns off above `[android]`". The new assertions are stricter (byte-identical
  table, exact line diff, one restart per change). ADR item 3 justifies it (the Funnel requirement is dropped).
- **`readme_contract.rs`**: the `[android]` needle is removed from the dependent-key list, and a new negative check
  forbids the retired Funnel claims (strengthening). Spec §4 lists it.
- **`remote_companion_contract.rs` RMC-S8 / `remote_cross_browser_contract.rs` RXB-S8**: one `replacen(..., 1)`
  exemption of the exact `ANDROID_APK_URL` constant line; any second https URL still fails. ADR item 9 records it.
- **`remote_owner_reachability_contract.rs` ROR12**: the Kotlin half is dropped with `SoosApp.kt` (spec §4 names it).
- **`remote_tour_contract.rs`**: the `[android]` and "native Android app" needles are dropped (spec §4).
- **`remote_playwright_contract.rs`**: `pairing.spec.mjs` and its six titles are added (strengthening).

## 3. Deep Reasoning Audit

### Logic & Architecture
- `OriginPolicy.parse`: I tried `https://evil.com/.ts.net`, `https://a@b.ts.net`, `https://pc.ts.net:443`,
  `https://pc.ts.net//`, `https://.ts.net`, `https://ts.net`, `https://pc.ts.net.`, an upper-case scheme and host,
  a Cyrillic host and `%2E` inside the host. Every non-normal form is refused: a printable-ASCII prefilter runs
  first, then labels are restricted to `[a-z0-9-]`, so `/`, `:`, `@`, `%` and `\` all land in a label and fail. PASS.
- `fromLink`: `&`, `#`, double encoding (`%253A` decodes once to `%3A`, which the labels then refuse), malformed
  escapes and non-ASCII after decoding are all refused. The prefix is matched literally. PASS.
- `Launcher` without an origin: the android-browser-helper 2.6.2 bytecode confirms that `launchTwa()` returns
  early on `isFinishing()`. `getLaunchingUrl()` uses only the stored, re-validated origin. PASS.
- `Heartbeat`: two failures give one notice, and a success after an alert gives one notice. The counter is clamped. A skip
  without notifications or without a validated network does not touch the counter. An invalid or absent origin cancels the job. PASS.
- Server: `asset_links_json` is now formatted by hand. This is safe because `AndroidAppConfig` can only be built by
  `built_in()` or by the validated `[android]` parser (package segments `[A-Za-z][A-Za-z0-9_]*`, hex digests), so
  no JSON escaping is needed. The largest body is about 128 + 2×97 + 120 bytes, under `MAX_ASSET_LINKS_BYTES`. `rp` no longer
  carries Android state, and `parse_client_data` compares the origin byte for byte. PASS.
- `app.js`: the fragment is read once, before `resume()` (the first fetch) and before `buildTourCard`. The pattern is
  `^#enroll=[0-9A-Za-z-]{1,16}$`, and `replaceState` runs on every `#enroll=` prefix. The code is written only to
  `enrollCode.value`, with no auto-submit. The intent link is built from constants and `encodeURIComponent(location.origin)`
  through `setAttribute`. `state.enrollment` stays true on the tailnet after enrollment
  (`server.rs:796`), so the link is still reachable after the passkey is created (spec §3.1 step 3). PASS.
- FINDING (MINOR, see §4): re-pairing while a previous TWA session is still alive does not switch the origin.

### PAM Concurrency & Deadlines
- No change under `crates/pam`, and no PAM path is touched. PASS (not applicable).

### Panic Safety & Fail-Closed
- There is no new `unwrap`/`expect`/`panic!`/indexing in `crates/remote/src` or `crates/gui/src` production code. The
  old path where `unwrap_or_default()` in `asset_links_json` could serve an empty body is gone (C23). Removing the app origin
  narrows acceptance to the web origin for every ceremony, so there is no fail-open path. PASS.
- Kotlin: the job thread has `try/finally` without `catch`. The probe catches `IOException`/`RuntimeException`;
  the rest (`getSystemService`, prefs) does not throw in practice. PASS, with a SUGGESTION.

### Test Integrity & Anti-Weakening
- Every removed or changed assertion maps to ADR 2026-12-11 item 6 or item 9, or to spec §4 (see §2). The new
  tests fail on plausible wrong implementations (lenient URI parsing, a re-read of `intent.data`, a mutable
  `PendingIntent`, a body read, a missing timeout, `get_login_creds`). PASS.
- A doc comment overstates what is checked: `test_atw2_no_forbidden_dependency` says coroutines are absent from the verified
  transitive set, but `verification-metadata.xml` lists `kotlinx-coroutines-*` (pulled in transitively by `androidx.core` /
  lifecycle and the Kotlin plugin). The check itself makes no such claim. MINOR, wording only.

### Memory, Bounds & Secrets
- The enrollment code stays in `enrollCode.value` until the user taps Enroll, and the intent link carries no code;
  Playwright T8/T9 pin both. `OriginPolicy` caps the input length before doing any work. The heartbeat sends no cookie or auth header, reads no body and
  logs nothing, and its notification texts are fixed. `Store` keeps only the origin, the switch, the counter and the flag; backup and
  device transfer are excluded. PASS.

### Supply Chain & Automation
- Catalog: exact pins (`androidbrowserhelper` 2.6.2, `core-ktx` 1.17.0, JUnit), the Google Maven content filter,
  `FAIL_ON_PROJECT_REPOS`, and metadata with SHA-256 only and no `<trust>`. `androidx.browser` resolves to `1.9.0-alpha04`
  (a transitive dependency of android-browser-helper 2.6.2), noted. The `android_build.sh` allowlist is exactly the four permissions
  plus the androidx receiver permission (C28). No workflow changes. C27's independent `dl.google.com`
  cross-check belongs in the PR body.
- `scripts/android_build.sh ci` run locally: BUILD SUCCESSFUL, and the merged-APK permission check passed.

### English-Only Policy
- Code, comments, strings, docs, the walkthrough and the matrix rows are in English. PASS.

## 4. Detailed Findings & Action Items

Re-review of commit `f2c0ab6` (delta against the previous fingerprint `3ad18c77…`): only
`LinkActivity.kt` (Pair starts `Launcher` with `FLAG_ACTIVITY_NEW_TASK or FLAG_ACTIVITY_CLEAR_TASK`),
`Heartbeat.kt` (`catch (_: RuntimeException)` in the job thread, `jobFinished` still in `finally`) and
the `test_atw2_no_forbidden_dependency` doc comment changed; no assertion changed, no other file
changed. Earlier notes 1–3 are addressed.

Re-review of commit `0d9dd93`: the only change is the restored
`com.android.tools.build:aapt2:8.13.2-14304508` component of `android/gradle/verification-metadata.xml`
(the `-linux.jar` and `.pom` SHA-256 values), byte-identical to the block on `origin/main` (same AGP 8.13.2);
it was missing because the metadata was regenerated on NixOS, where the SDK's own aapt2 is used. No
`<trust>`, no other file changed.

Re-review after merge `c1999a5` of `origin/main` `c14b5ab` (intruder alarm 1b, #745): the
branch's own diff against the new merge-base is identical to the previous reviewed diff (same 14,443 patch
lines; only hunk context differs, in `AI/DECISIONS.md` where both ADR lines are kept, and in
`crates/remote/src/config.rs` around the `ring`/intruder checks that precede the unchanged
`android_config(table)` call). `c14b5ab` touches no `crates/remote/assets`, no `webauthn.rs`/`auth.rs` and
no `android/` file, and no intruder code names a removed Android type, the app origin or the assetlinks
route; `Route::AssetLinks` and `Shared::asset_links` are unchanged. PASS.

- **[MINOR]** `android/app/src/main/java/org/soos/remote/LinkActivity.kt:54-57` — `CLEAR_TASK` finishes
  the old `Launcher`, but its `onDestroy` (which decrements `LauncherActivity.sLauncherActivitiesAlive`)
  can run after the new `Launcher.onCreate`; the new instance then sees "TWA already running" with no
  intent data and finishes without launching (the user lands on the home screen; tapping the icon
  again opens the new origin). Hardening: also set the confirmed origin as the intent data
  (`.setData(Uri.parse(origin))`), which skips that check while `Launcher` keeps ignoring the data
  in favour of the stored origin. Confirm the re-pair path on the device test.
- **[SUGGESTION]** PR body: state the SHA-256 cross-check of `androidbrowserhelper-2.6.2.aar` against
  `dl.google.com` (C27) and mention the `androidx.browser` alpha transitive dependency.

## 5. Final Verdict

**VERDICT: APPROVED**
