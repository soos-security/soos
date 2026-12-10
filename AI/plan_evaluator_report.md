# Plan Evaluation Report
- **Date**: 2026-12-11
- **Issue**: GitHub #735 (epic) — Android app as a Trusted Web Activity shell with a one-QR install (not in `AI/BACKLOG.md`)
- **Branch**: `feat/android-twa-spec`
- **Base commit**: `c0e5ec4` (branch base); `origin/main` is now `b5d31fa`
- **Plan evaluated**: `AI/architect_spec_android_twa.md`, ADR 2026-12-11 (`AI/DECISIONS.md` line 198), matrix ATW1–ATW8
- **Owner rule applied**: "best optimized and least messy". Over-engineering counts as a defect, the same as an error.

## 1. Coverage Matrix

| Epic #735 line | Spec element | Status |
|---|---|---|
| PR 1: ADR and spec; retire the obsolete invariants and matrix rows; amend ADR 2026-10-13 | §2, §4, ADR (6); retirement moved to PR 2 | Mapped, but the epic text disagrees (F12) |
| PR 2: TWA launcher and heartbeat, delete the duplicated Kotlin | §3.1, §3.3 | Mapped; launcher library left undecided (F8); heartbeat switch over-built (F3) |
| PR 2: assetlinks `handle_all_urls`, remove `android:apk-key-hash` | §3.4 | Mapped; consumer list incomplete (F5, F6) |
| PR 2: new small contract test | §4 `android_twa_contract.rs` | Mapped; the "exact manifest" rule leaves out required elements (F8) |
| PR 3: `soos-remote phone` QR (URL and code), deep link, opens the passkey page | §3.5, §3.1 `PairActivity` | Mapped; scheme choice is unreliable and exposes the code (F1, F2) |
| PR 4: release APK not debuggable (#498); unsigned APK on the draft; owner signs | §3.6 | Mapped; conflicts with ADR 2026-12-09 (5) and RLW7 (F4) |
| PR 4: built-in fingerprint default; remove setup.sh / check_build_deps scaffolding | §3.4, §3.6 | Mapped; migration of existing `[android]` tables not specified (F6) |
| PR 4: install guide of at most 5 steps | §3.6 (3 steps) | Mapped |
| Target install, 3 user steps | §3.5, §3.6 | Mapped; the enrollment code expires during the flow (F10) |

No backlog TDD test names exist for #735; ATW2–ATW8 are the acceptance lines.

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| assetlinks relation is `get_login_creds` | `crates/remote/src/lib.rs:323` | `delegate_permission/common.get_login_creds` | Yes |
| Android origin prefix at `lib.rs:320` | `lib.rs:320` | `android:apk-key-hash:` | Yes |
| `WebOrAndroidApp` at `auth.rs:420-426` | `auth.rs:421-427`, `webauthn.rs:122,225` | login only | Yes |
| assetlinks served only with `[android]` | `server.rs:1754-1757`, `server.rs:489` | `404` without the table | Yes (the default changes this, see F6) |
| assetlinks is Funnel-public | `routes.rs:452-463` | `Route::AssetLinks` is in `is_funnel_public` | Yes |
| Funnel `/api/status` without a session answers "`401 login_required`" (§3.1) | `server.rs:1621` | **`403 login_required`** | **No** (F7) |
| The current heartbeat counts any HTTP status as reachable | `android/.../heartbeat/Heartbeat.kt` `classify` | a non-JSON refusal (for example a `502` from `tailscale serve`) is **UNREACHABLE** | Behaviour change, not stated (F7) |
| The enrollment code is a tailnet-only credential | `server.rs:1617-1618`, `app.js:541` | register routes give `403` over Funnel; the page shows enrollment in tailnet mode only | Yes |
| Enrollment code | `lib.rs:278-284` | 10 symbols, TTL **300 s**, **3** attempts | Relevant to F10 |
| Registration attestation | `webauthn.rs:357` | `fmt == "none"` only | Relevant to F1 |
| `rp_id` always written by setup | `scripts/setup.sh:1674` | yes | Yes (the `phone` refusal is OK) |
| `[android]` requires `allow_funnel` and `rp_id` | `config.rs:381-387, 579-584` | exit 78 | Not addressed by the spec (F6) |
| `FileConfig` / `FileAndroid` `deny_unknown_fields` | `config.rs:622, 656` | yes | Removing the table would break existing files (F6) |
| Release workflow uploads exactly tarballs and SUMS; `upload-artifact` and `gh release upload` forbidden | `release.yml:170-176`, `release_tag_workflow_contract.rs:327-391` (RLW7) | yes | Conflicts with §3.6 (F4) |
| Workspace version (for versionCode) | `Cargo.toml:30` | `0.1.0` | No mapping given (F11) |
| APK permission allowlist | `scripts/android_build.sh:46-52` | includes `USE_BIOMETRIC`, `USE_FINGERPRINT` (from Credential Manager) | Not in the spec (F5) |

## 3. Pillar Analysis

### Pillar 1 — Architecture and threat model
- Scenario A: a web page or another app opens `soos://pair?origin=https%3A%2F%2Fevil.<tailnet>.ts.net&code=x`. The spec stores the new origin with no confirmation. From then on the soos app opens the attacker's page. That page is full screen if it serves an assetlinks statement with the public package and fingerprint, which anyone can copy. It can show a fake status. The heartbeat then probes the attacker's server and stays quiet while the real PC is gone. → **F2 (MAJOR)**.
- Scenario B: a malicious app on the phone declares the `soos` scheme and receives the `pair` intent with the code. It shares the phone's Tailscale VPN, so it passes the tailnet-only registration gate. Attestation is `none` (`webauthn.rs:357`), so it can register its own software key with a forged `clientDataJSON.origin`. It then holds a passkey for unlock. Today the code is typed into the page and never crosses an intent. → **F1 (MAJOR)**.
- Passkeys in the TWA: the TWA is Chrome, with the real origin `https://<rp_id>`. WebAuthn and the Google Password Manager provider are the same as in Chrome, so `rp_id` and the server work unchanged, and `android:apk-key-hash` loses its only consumer (the native app). PASS.
- `handle_all_urls` gives the signing key no more than full-screen display of the real site; `get_login_creds` (a native passkey trust anchor) goes away. This lowers the trust of the key. PASS.

### Pillar 2 — PAM deadline and concurrency
- No change to `crates/pam`, the daemon IPC or a PAM path. N/A. The new `soos-remote phone` subcommand is a CLI path with no network call (§3.5). PASS.

### Pillar 3 — Panic safety and fail-closed
- Heartbeat over Funnel with the PC off: Funnel ingress forwards the TCP/TLS stream to the node, and TLS ends on the node. An offline node therefore gives a connect or TLS failure, never an HTTP status, so "any status = reachable" raises no false "reachable". This assumes TLS is validated against system CAs with no redirects, so a captive portal cannot produce a status. The spec should say so explicitly. With the PC up and soos-remote down, `tailscale serve` answers `502`; that becomes "reachable", unlike today. → **F7 (MINOR)**.
- Phone without network: two failures raise "PC unreachable". This is the accepted risk of the 2026-10-17 amendment, which the spec drops silently. → F7.

### Pillar 4 — Dependencies
- android-browser-helper (Apache-2.0) is a new Maven dependency. To the evaluator's knowledge it pulls only androidx.browser and androidx.core, with no Play Services; the dependency report must confirm this. It also needs a new trust-on-first-use bootstrap of `verification-metadata.xml` (ADR 2026-10-13 (6)), which the spec omits. A Rust QR crate with no default features, checked by `cargo deny`: fine (`qrcode` or `qrcodegen`, both MIT/Apache). → **F8 (MINOR)**.

### Pillar 5 — Data confidentiality
- The code in the URL fragment never reaches a server, and `history.replaceState` drops it from the page. Chrome's history may still keep the first entry (not verified). The risk is low: one use, 300 s, 3 attempts, tailnet only. The real exposure is the intent channel (F1).

### Pillar 6 — Test integrity
- The spec retires four invariant files with an owner approval. That part is fine. But it changes many other existing tests and contracts without listing them (`crates/remote/tests/android_app_tests.rs`, 30 tests; GUI tests; `readme_contract`; `remote_tour_contract`; `setup_deps_contract` SDP1; `setup_render_tests`). Tester-agent "Contract Migration" requires each one to be listed. → **F5 (MAJOR)**.
- Power of the planned tests: "manifest components exactly the list of 3.1" would fail against a *correct* app that needs `<queries>` or a delegation service (F8). As written it is a test that blocks the right implementation.

## 4. Findings

1. **[MAJOR] F1 — The `soos://pair` QR is unreliable and exposes the enrollment code to other apps.**
   *Evidence*: the Google Lens / Pixel camera QR flow offers "open" for http(s) URLs. For custom schemes, results vary by camera app (the evaluator is not certain of every OEM; Lens often shows the text only). An implicit `soos://` intent can be claimed by any installed app, and the registration accepts `none` attestation from any client on the tailnet (`webauthn.rs:357`).
   *Fix*: use **one** QR that encodes `https://<rp_id>/#enroll=<code>`. Every camera opens it in Chrome, and the passkey is created there; Chrome and the TWA share the provider. In tailnet mode, the page then offers "Open in the soos app": `intent://pair?origin=<location.origin>#Intent;scheme=soos;package=org.soos.remote;S.browser_fallback_url=<APK URL>;end`. This link names the package explicitly, carries **no code**, and falls back to the APK download. The `pair` deep link carries only the origin. The separate APK QR becomes optional (print the URL as text). Update ADR (5), §3.1, §3.5 and ATW3/ATW6.

2. **[MAJOR] F2 — Silent re-pairing.** Any page or app can replace the stored origin through the deep link (Scenario A).
   *Fix*: `PairActivity` always shows the host and stores it only after an explicit tap. With an origin already stored, it says "Replace <old host> with <new host>?". Add a JVM test: a link with no confirmation stores nothing.

3. **[MAJOR] F3 — The heartbeat switch (§3.3) is over-built and unreliable.**
   *Evidence*: it adds `document.referrer` detection, `app.js` code, a second externally triggerable deep link (`soos://heartbeat`, which any page can fire) and a rename. Chrome sets `document.referrer = android-app://<package>/` only on the navigation that the TWA launch intent starts. A reload, a sign-in redirect or a later navigation loses it (spec R3 admits this).
   *Fix*: drop §3.3. The opt-in becomes one checkbox on the pairing confirmation screen from F2 ("Alert me when the PC is unreachable"); checking it requests `POST_NOTIFICATIONS`. Turning it off uses Android's own per-app notification settings: the job checks `NotificationManager.areNotificationsEnabled()` and does nothing (no network) when they are off. This needs no `app.js` change, no second link and no detection. If detection is ever needed, use a launch-URL query parameter, not the referrer.

4. **[MAJOR] F4 — The release path conflicts with ADR 2026-12-09 and RLW7, and has the owner sign an artifact they did not reproduce.**
   *Evidence*: ADR 2026-12-09 (5) has the draft job upload exactly the two tarballs and `SHA256SUMS`. RLW7 forbids `upload-artifact` and `gh release upload`, and compares two builds through `BUILD_SUMS`. Building the APK there needs a JDK, the SDK and Gradle (which executes downloaded plugins) inside the `environment: release` job that holds `contents: write`. The new ADR does not say it amends 2026-12-09 (5). In the 2026-12-09 flow, the owner signs only what they rebuilt locally.
   *Fix (recommended, simplest)*: leave `release.yml` unchanged. `android.yml` builds the unsigned release APK twice and compares the hashes (reproducibility proof) on every Android PR and on `v*` tags. At release time the owner builds it locally (`scripts/android_build.sh release`, `devShells.android` on NixOS), checks that the hash equals CI's, signs it with `apksigner` and attaches it to the draft under a **fixed name** (for example `soos-remote.apk`). The APK v2/v3 signature authenticates the file, so no `SHA256SUMS` entry is needed. Document this in `Docs/RELEASING.md`. *Alternative*: keep CI in `release.yml`, but then the ADR must state that it amends 2026-12-09 (5), and RLW7 must be migrated and listed.

5. **[MAJOR] F5 — The list of files and contracts touched is incomplete.**
   The spec forgets these consumers. Each needs a PR assignment and, for tests, a justification:
   - `crates/remote/tests/android_app_tests.rs` (30 tests on `[android]` and the apk-key-hash login) and the `webauthn.rs`/`config.rs` unit tests;
   - `crates/gui/src/feature_control.rs:502-560` (`FunnelRequiredByAndroid`), `crates/gui/src/onboarding.rs:404-408`, `crates/gui/tests/remote_android_edit_tests.rs` (8 tests);
   - `crates/remote/tests/setup_render_tests.rs`, `tests/fixtures/setup/remote_android.toml`;
   - `tests/invariants/src/readme_contract.rs:867-874`;
   - `remote_tour_contract.rs:123` (the "[android]" in the web tour's Internet-access step, `app.js:2724`) and `:1646-1663` ("native Android app" in §2k and walkthrough 222);
   - `setup_deps_contract.rs` SDP1 (the `android` group);
   - `scripts/android_build.sh` (permission allowlist: drop `USE_BIOMETRIC`/`USE_FINGERPRINT`; release mode);
   - `.github/workflows/android.yml` (job name "Android (debug build)");
   - `flake.nix` `devShells.android` and `Docs/NIXOS.md` §7 (keep or drop: decide);
   - `Docs/PACKAGING_AND_PROVISIONING.md` lines 110, 118, 119, 137;
   - `README.md` lines 56-57 and 339-352;
   - `Docs/REMOTE_COMPANION.md` config table (line 2087) and route table (line 2139).

6. **[MAJOR] F6 — The `[android]` semantics after the change are undecided.**
   *Evidence*: under a TWA, `AndroidRequiresFunnel`/`AndroidRequiresRpId` protect nothing; a statement that cannot be fetched is harmless. Keeping them keeps the GUI refusal, the setup preflight refusal (`setup.sh:2514-2516`), the README and tour texts and their contracts. With a built-in default, assetlinks is served on every install, where today it answers `404` (a behaviour change for tests and docs). Removing the table outright breaks every existing file, because of `deny_unknown_fields`.
   *Fix*: state the decision. Recommended: keep `[android]` only as an override, with its syntax checks, and **drop the `allow_funnel` requirement**. That deletes `FunnelRequiredByAndroid`, the onboarding note, the preflight refusal and the tour/README sentences. State the setup.sh behaviour for an existing table after the 300-line removal (dropped with the existing "not carried over" note, which is acceptable because the default covers the official APK). State that assetlinks is now always served when `rp_id` is set.

7. **[MINOR] F7 — Heartbeat facts.**
   - The Funnel refusal is `403 login_required` (`server.rs:1621`), not `401`.
   - State that a `502` from `tailscale serve` (soos-remote down) now counts as reachable, a deliberate change from `Heartbeat.kt` `classify`.
   - Require TLS validation against system CAs with no redirect.
   - Carry over the accepted risk of a false alarm when the phone has no network (2026-10-17 amendment).
   The offline-Funnel case is correct: an offline node gives no HTTP status.

8. **[MINOR] F8 — Decide the launcher library now and make the manifest contract match reality.**
   - Use android-browser-helper's `LauncherActivity`, subclassed only to override `getLaunchingUrl()` with the stored origin. That subclass is about 20 lines and gets provider choice, the Custom Tab / browser fallback and the splash screen for free. Plain androidx.browser has `TrustedWebActivityIntentBuilder` but not `TwaLauncher`'s fallback logic, so using it means rewriting that.
   - The manifest needs `<queries><intent><action android:name="android.support.customtabs.action.CustomTabsService"/></intent></queries>` (package visibility, API 30+).
   - Web Push inside a TWA may be delegated to the app through a `TrustedWebActivityService` (android-browser-helper `DelegationService`). The evaluator is unsure whether Chrome falls back to its own site permission when the app has none. PR 2 must test Web Push in the TWA on Android 13+, and the "exact components" contract must allow that service if it is needed.
   - To the evaluator's knowledge, Chrome verifies only the site→app statement, through Google's Digital Asset Links API. A runtime-chosen origin therefore needs no `asset_statements` entry in the app, and §3.2 is correct. Confirm on a device.
   - Plan the TOFU re-bootstrap of `verification-metadata.xml`.

9. **[MINOR] F9 — `minSdk`.** `minSdk = 34` was justified only by Credential Manager (ADR 2026-10-13 A-2). The spec must state the new value: a TWA works far lower, and a lower value reaches more phones.

10. **[MINOR] F10 — Enrollment timing and Funnel landing.**
    - The code lives 300 s with 3 attempts (`lib.rs:282-284`), but §3.5 prints it next to the APK QR, before the APK download, the "unknown sources" prompt and the install. Print the pairing QR only after a key press (or as `phone --pair`), or adopt F1, where the APK step comes first.
    - A `#enroll=` landing over Funnel (Tailscale off) shows nothing (`app.js:541`). The page must say "Turn Tailscale on to add this phone".

11. **[MINOR] F11 — Reproducibility details.**
    - Give the versionCode formula (for example `major*10000 + minor*100 + patch`): it must be monotonic, or a sideloaded update is refused.
    - `SOURCE_DATE_EPOCH` is not, to the evaluator's knowledge, read by AGP; reproducibility comes from AGP's deterministic packaging, so do not claim it.
    - Decide on the AGP `META-INF/version-control-info.textproto` (deterministic per commit, or `vcsInfo.include = false`) and on the baseline profile.
    - The proof is two CI builds compared (F4).
    - Pin the release asset name for `releases/latest/download/<name>`.

12. **[MINOR] F12 — Housekeeping.**
    - ROR12 "re-pointed to `app.js`" is redundant: the JS half already asserts it, so simply drop the Kotlin half.
    - Epic #735 says that PR 1 retires the invariants, while the spec (correctly) moves that to PR 2; align the epic.
    - #735 has no `AI/BACKLOG.md` entry.
    - `Docs/REMOTE_COMPANION.md` has two "2j" sections (lines 1304, 1382); the rewrite should renumber the Android one.

## 5. Verdict
VALIDATION_VERDICT: REVISION_REQUIRED

The direction (TWA plus heartbeat, prebuilt APK, `handle_all_urls`, removing the apk-key-hash origin) is sound. Six MAJOR findings need a spec revision first:
- F1, F2: pairing security and reliability;
- F3: an over-built heartbeat switch;
- F4: a release path that contradicts ADR 2026-12-09 and RLW7;
- F5: an incomplete migration list;
- F6: undecided `[android]` semantics.
