# Architect Spec — Android App as a Trusted Web Activity Shell (GitHub #735)

Status: PR 1 of 4 (decision and spec, docs only), revision 3: round 1 findings F1–F12 resolved, round 2 APPROVED
with minor notes N1–N11 folded in (`AI/plan_evaluator_report.md`). Owner decisions of 2026-12-11 on #735. Guiding rule from the owner:
**"best optimized and least messy"** — less code, fewer files, fewer special cases, nothing duplicated.

## 1. Problem

- `android/` is 2,806 Kotlin lines (23 files) that re-implement `crates/remote/assets/app.js` (status, lock, passkey
  login, alerts and acknowledgement, battery and offline cards, the 11-step tour). Five invariant files (4,446 lines)
  and 59 matrix rows keep the two copies byte-equal.
- The app lacks unlock, camera view, Web Push, ring and lost mode, which the web app has. Its only exclusive feature is
  the background "PC unreachable" heartbeat (#359 part C).
- Installing it takes about 17 manual steps (JDK 17, Android SDK, `keytool`, a hand-copied fingerprint, `apksigner`
  re-signing, sideload, typing the URL), and the APK is a debuggable debug build (#498).

## 2. Decisions (owner, 2026-12-11)

| # | Decision |
|---|---|
| D1 | The app is a **Trusted Web Activity** (TWA) shell around the soos-remote web app, plus one native module: the heartbeat. |
| D2 | The APK is **prebuilt**, reproducible and not debuggable, signed by the owner with one dedicated key, published with the GitHub release. Users need no JDK, SDK or `keytool`. |
| D3 | **Both access paths** stay: tailnet without sign-in, Funnel with a passkey. Passkeys run in Chrome; the app has no credential code. |
| D4 | **QR pairing**: `soos-remote phone` prints a QR code on the PC. |

These supersede item (1) "Native, not a Trusted Web Activity" of ADR 2026-10-13 "Native Android App". ADR 2026-12-09
(release workflow) is **not** changed: CI never attaches or signs the APK (3.6).

## 3. Target design

### 3.1 Pairing flow (one QR, no custom scheme)

`soos-remote phone` (PR 3) prints **one** QR code of `https://<rp_id>/#enroll=<code>` with a fresh one-time code
(same generator, file, 300 s expiry and attempt limit as `soos-remote enroll-code`), plus the same URL as text.

1. The phone camera opens the https URL in Chrome (reliable on every camera app; no other app can claim it). The
   phone must be on the tailnet: registration stays tailnet-only, exactly as today.
2. The web page reads `#enroll=<code>`, pre-fills it, drops the fragment (`history.replaceState`) and the user creates
   the passkey in Chrome **right away**, inside the code's lifetime. Chrome and the TWA share the same passkey
   provider. On an `#enroll=` landing the first-run tour is not offered (it would cover the enroll card while the
   300 s code runs). Over Funnel without a session the page goes to the sign-in view; the fragment handling and the
   one-line hint "Connect Tailscale on this phone, then scan again" run on that path too.
3. On every `#enroll=` landing (before and after enrollment, so a reinstall or re-pair needs no new code and no
   second passkey) the page shows **"Open in the soos app"**: an
   `intent://pair?origin=<origin>#Intent;scheme=soos;package=org.soos.remote;S.browser_fallback_url=<APK URL>;end`
   link (the fallback URL URL-encoded). It names the package explicitly (no other app receives it) and carries **no
   code**. Chrome uses the fallback only when the app is not installed: it then opens the APK download; after
   install, the user taps the link again.
4. The app's `LinkActivity` validates the origin (`https`, host ending `.ts.net`, no path other than `/`, no port,
   user info, query or fragment), shows **"Pair with <host>?"** with a checkbox **"Alert me when the PC is
   unreachable"**, and stores the origin only after the user taps **Pair** (also when an origin is already stored:
   re-pairing always asks). Invalid link → error text, nothing stored.

### 3.2 App (`android/app`, target: under 400 Kotlin lines, 4 files)

| File | Role |
|---|---|
| `Launcher.kt` | Extends android-browser-helper `LauncherActivity`, overrides `getLaunchingUrl()` with the stored origin (it also handles the Custom Tab fallback). No origin stored → starts `LinkActivity` with the "Scan the QR code shown by `soos-remote phone`" text and finishes **before** any TWA launch (never a null URL; PR 2 uses the library's own hook if it has one, else checks in `onCreate` before `super`). |
| `LinkActivity.kt` | The `soos://pair` handler and confirmation screen of 3.1 step 4 (plain Views). The checkbox creates the notification channel, requests `POST_NOTIFICATIONS` on API 33+ only, and schedules or cancels the heartbeat job. |
| `Heartbeat.kt` | Persisted JobScheduler job every 15 min. Skips when notifications are disabled (`areNotificationsEnabled()`) or when there is no validated network. `GET <origin>/api/status`, 5 s timeout, no redirects, system CAs only, no cookie. **Any HTTP response is "reachable"** (including `403 login_required` over Funnel and a `502` from `tailscale serve` when the PC is on but `soos-remote` is down); only no response (TLS or connect failure, timeout) counts as a failure. Two consecutive failures → one notification "PC unreachable"; the next success → "PC reachable again". A Funnel node that is offline yields no HTTP response (TLS ends on the node), so it never reads as reachable. Accepted residual, carried over: a phone with a network that does not reach the tailnet can raise a false alarm. |
| `Store.kt` | SharedPreferences: the origin, the heartbeat flag and the heartbeat's state (consecutive failures, alerted). Nothing else. |

- **minSdk 29** (the old minSdk 34 existed only for Credential Manager); targetSdk/compileSdk unchanged.
- Manifest: `ACCESS_NETWORK_STATE` (the validated-network check, so an offline phone never raises a false alarm), `INTERNET`, `POST_NOTIFICATIONS`, `RECEIVE_BOOT_COMPLETED`; `Launcher` (launcher), `LinkActivity`
  (`soos` scheme, host `pair`, `BROWSABLE`), the guarded `JobService`; the `<queries>` entry for
  `android.support.customtabs.action.CustomTabsService`; `allowBackup=false`; cleartext off. If Web Push inside the
  TWA needs android-browser-helper's notification `DelegationService`, PR 2 adds it after testing on a device; the
  contract (4) allows exactly that optional service.
- Dependencies: android-browser-helper (brings `androidx.browser`), `core-ktx`. **No** Compose, Credential Manager,
  coroutines, WebView, Firebase or Play Services. `verification-metadata.xml` is regenerated for the new set.
- Removed: everything else under `android/app/src/main` and the 12 JVM test files of the old features.

### 3.3 Full screen versus address bar

Chrome verifies only the site → app Digital Asset Links statement, through Google's public fetcher, so a
runtime-chosen origin needs no `asset_statements` in the app. That works over Funnel (public `*.ts.net`). A
tailnet-only PC is not reachable from that fetcher: the TWA falls back to a Custom Tab with an address bar;
everything still works. Documented, to be confirmed on a device in PR 2.

### 3.4 Server (`crates/remote`) and the `[android]` table

- `/.well-known/assetlinks.json`: relation **`delegate_permission/common.handle_all_urls`**, served on **every**
  install with the built-in fingerprint (3.6); a public statement, harmless to serve.
- Remove the `android:apk-key-hash:` login origin (`WebOrAndroidApp`, `lib.rs:320`, `auth.rs:420-426`): passkeys in a
  TWA use the web origin, so `rp_id` works unchanged.
- `[android]` becomes an **optional override** of the fingerprint (and package) for a self-built APK: keep it
  parseable (existing files keep working under `deny_unknown_fields`), drop `AndroidRequiresFunnel` and
  `AndroidRequiresRpId`. `setup.sh` leaves an existing table untouched and never renders one (its ~300 lines of table
  handling go away in PR 4).
- `app.js`: read `#enroll=<code>` (3.1 step 2), the "Open in the soos app" intent link after enrollment (3.1 step 3),
  the Funnel hint. Nothing else in the web app changes.

### 3.5 `soos-remote phone` (PR 3)

Prints the one QR (UTF-8 half blocks, pure-Rust QR crate without default features, licence checked by
`cargo deny`) and the URL as text; refuses with exit 2 and one line when `rp_id` is not configured. Persists the code
exactly like `enroll-code` (same file, `0600`, expiry).

### 3.6 Distribution (PR 4)

- `assembleRelease`, `isDebuggable=false`, `isMinifyEnabled=false` (no R8 rules to maintain), VCS info and
  dependency-info blocks disabled, no baseline profile; `versionCode = major*10000 + minor*100 + patch` of
  `[workspace.package] version`, `versionName` = that version.
- `.github/workflows/android.yml` builds the unsigned release APK **twice** and compares the SHA-256 (reproducibility
  check), also on `v*` tags, and prints the SHA-256 in the job summary so the owner can compare the release commit;
  no APK upload (the existing `verification-metadata.xml` bootstrap upload is unchanged; ADR 2026-12-09 and RLW7
  unchanged; `release.yml` untouched). `android_build.sh` passes the version and refuses a minor or patch above 99
  (the versionCode formula's limit).
- Owner step (Docs/RELEASING.md): rebuild the unsigned APK locally (`nix develop .#android`), compare its hash with
  CI's, sign with `apksigner` and the dedicated key, attach it to the draft release under the fixed name
  `soos-android.apk` (so `https://github.com/soos-security/soos/releases/latest/download/soos-android.apk` is stable).
  Attaching the APK is a required checklist step: that URL follows the newest published, non-prerelease release, so
  a release published without it breaks every fallback link.
- The key's SHA-256 becomes the built-in fingerprint constant in `crates/remote/src/lib.rs`.
- Remove the dead Android scaffolding: `setup.sh` `[java]=android [unzip]=android` and table rendering,
  `check_build_deps.sh` android group, the references to the never-written `scripts/setup_android.sh`.
- Install guide (Docs/REMOTE_COMPANION.md §2j rewritten, duplicate 2j numbering fixed): (1) `setup.sh` on the PC;
  (2) Tailscale on the phone; (3) `soos-remote phone`, scan, create the passkey, tap "Open in the soos app" (installs
  the APK the first time).

## 4. Affected files (complete list from the plan evaluation)

- **Retired with the features they pin** (owner-approved, ADR item 6): `tests/invariants/src/android_native_contract.rs`
  (ANA*), `android_tour_contract.rs` (ATR*), `android_heartbeat_contract.rs` (AHB*), `android_alerts_feedback_contract.rs`
  (AAF*); the Kotlin half of `remote_owner_reachability_contract.rs` ROR12 (dropped, not re-pointed).
  `remote_android_contract.rs` (web/PWA) stays.
- **Rust tests to migrate in PR 2/PR 4**: `crates/remote/tests/android_app_tests.rs` (30 tests: origin policy and table
  rules), `crates/gui` `FunnelRequiredByAndroid` refusal, its onboarding note and `remote_android_edit_tests` (8 tests),
  `setup_render_tests.rs` and `tests/fixtures/setup/remote_android.toml`, `setup_deps_contract` SDP1 and SDP15–SDP23,
  `readme_contract` (lines ~867–874), `remote_tour_contract` (`[android]` in the tour text, `app.js:2724`).
- **Build and CI**: `scripts/android_build.sh` permission allowlist (drop `USE_BIOMETRIC`, `USE_FINGERPRINT`) and tasks
  (`assembleRelease`), `.github/workflows/android.yml` (job name, double build), `flake.nix` `devShells.android`,
  `Docs/NIXOS.md` §7.
- **Docs**: `Docs/REMOTE_COMPANION.md` (§2j, config and route tables, §8 residuals), `Docs/PACKAGING_AND_PROVISIONING.md`,
  `README.md`, `Docs/RELEASING.md`, `Docs/GUI_APPLICATION.md`, `Docs/CI_CD_AND_SECURITY.md` (line ~82).
- **Also**: `tests/docker/setup_packages_test.sh` (SDP22), the "native Android app" texts pinned by
  `remote_tour_contract.rs`, the unit tests inside `crates/remote/src/{config,webauthn,auth}.rs`, the module
  registrations in `tests/invariants/src/lib.rs`. The web/PWA Android tests (`remote_android_contract.rs`, RAN*) are
  not affected.
- **New contract** `tests/invariants/src/android_twa_contract.rs` (one module): manifest permissions and components exactly
  as 3.2 (with the optional `DelegationService`); no forbidden dependency; no secret file; release build type not
  debuggable; assetlinks relation `handle_all_urls`; no `android:apk-key-hash` origin left.
- **Kotlin JVM tests**: origin and link validation, the heartbeat reachability rule. **Rust tests**: assetlinks body,
  removed origin, `[android]` override parsing, `phone` output. **Playwright bench**: `#enroll=` pre-fill and the
  intent link.

## 5. Delivery

| PR | Scope | Closes |
|---|---|---|
| 1 | This spec, the ADR, matrix component `android-twa` (rows planned), BACKLOG entry for #735 | — |
| 2 | App rewrite (3.1 step 4, 3.2, 3.3), server 3.4 (built-in fingerprint as a placeholder constant until PR 4), `app.js` 3.4, invariant and test migration (4) | #357 |
| 3 | `soos-remote phone` (3.5) | — |
| 4 | Release APK, reproducibility check, owner signing, fingerprint constant (3.6), setup cleanup, install guide | #498, #735 |

## 6. Risks

- R1 TWA requires a browser that supports it (Chrome); others fall back to a Custom Tab. Documented.
- R2 Full screen depends on public Digital Asset Links verification (3.3). Documented.
- R3 Web Push inside a TWA may need the notification delegation service; tested on a device in PR 2.
- R4 One owner signing key is the trust anchor of every install; losing it means users reinstall. Recorded next to the
  release key in Docs/RELEASING.md.
- R5 Re-pairing to another `*.ts.net` host is always confirmed by the user with the host shown (3.1 step 4); an
  attacker site could still copy the public assetlinks statement and show full screen after a confirmed pairing.
