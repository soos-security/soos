# Architect Spec — Android App as a Trusted Web Activity Shell (GitHub #735)

Status: PR 1 of 4 (decision and spec, docs only). Owner decisions of 2026-12-11 on #735. Guiding rule from the
owner: **"best optimized and least messy"** — less code, fewer files, fewer special cases, nothing duplicated.

## 1. Problem

- `android/` is 2,806 Kotlin lines (23 files) that re-implement `crates/remote/assets/app.js` (status, lock,
  passkey login, alerts and acknowledgement, battery and offline cards, the 11-step tour). Five invariant files
  (4,446 lines) and 59 matrix rows keep the two copies byte-equal.
- The app lacks unlock, camera view, Web Push, ring and lost mode, which the web app has. Its only exclusive
  feature is the background "PC unreachable" heartbeat (#359 part C).
- Installing it takes about 17 manual steps (JDK 17, Android SDK, `keytool`, a hand-copied fingerprint, `apksigner`
  re-signing, sideload, typing the URL), and the APK is a debuggable debug build (#498).

## 2. Decisions (owner, 2026-12-11)

| # | Decision |
|---|---|
| D1 | The app is a **Trusted Web Activity** (TWA) shell around the soos-remote web app, plus one native module: the heartbeat. |
| D2 | The APK is **prebuilt**: CI builds a reproducible, non-debuggable release APK; the owner signs it with one dedicated key; it is published with the GitHub release. Users need no JDK, SDK or `keytool`. |
| D3 | **Both access paths** stay: tailnet without sign-in, Funnel with a passkey. Passkeys run in Chrome; the app has no credential code. |
| D4 | **QR pairing**: `soos-remote phone` prints QR codes on the PC; scanning one opens the app already configured. |

These supersede item (1) "Native, not a Trusted Web Activity" of ADR 2026-10-13 "Native Android App".

## 3. Target design

### 3.1 App (`android/app`, target: under 400 Kotlin lines, 4-5 files)

| File | Role |
|---|---|
| `MainActivity.kt` | Entry point. Reads the stored PC origin; none stored → shows one "Scan the QR code shown by `soos-remote phone`" screen. Origin stored → launches the TWA (`androidx.browser` `TrustedWebActivityIntentBuilder` through `TwaLauncher` of android-browser-helper, or the plain androidx API if it covers launch and fallback) at that origin. |
| `PairActivity.kt` | Handles the `soos://pair?origin=https%3A%2F%2F<host>.ts.net&code=<code>` deep link: validates the origin (`https`, host ending `.ts.net`, no path, port, user info, query or fragment), stores it, launches the TWA at `<origin>/#enroll=<code>`. Invalid link → error text, nothing stored. |
| `Heartbeat.kt` | The kept native module, reduced: a persisted JobScheduler job every 15 min; `GET <origin>/api/status` with a 5 s timeout, no redirect, no cookie; **any HTTP status from the server counts as reachable** (a `401 login_required` over Funnel proves the PC is up); two consecutive failures → one local notification "PC unreachable"; a later success → "PC reachable again". Opt-in from a switch (see 3.3). |
| `Store.kt` (optional, may fold into the others) | SharedPreferences: the origin and the heartbeat on/off flag. Nothing else is stored. |

- Manifest: `INTERNET`, `POST_NOTIFICATIONS`, `RECEIVE_BOOT_COMPLETED`; one launcher activity, one deep-link
  activity (`soos` scheme, host `pair`), the guarded `JobService`; `allowBackup=false`; cleartext off.
- Dependencies: `androidx.browser` (and android-browser-helper if used), `core-ktx`. **No** Compose, no
  Credential Manager, no coroutines, no WebView, no Firebase or Play Services. The UI outside the TWA is two
  plain-View screens (pairing prompt and heartbeat switch), no framework.
- Removed: everything else under `android/app/src/main` and the 12 JVM test files of the old features.

### 3.2 Full screen versus address bar

Chrome hides its address bar only when it verifies the origin's Digital Asset Links statement for the app's
signing key, through Google's public fetcher. That works over Funnel (public `*.ts.net`). A tailnet-only PC is
not reachable from that fetcher: the TWA falls back to a Chrome Custom Tab with an address bar; everything still
works. Documented, not worked around.

### 3.3 Heartbeat switch

The switch lives in the web app (`app.js`), not in native UI: when the page runs inside the app (Chrome reports
the TWA through `document.referrer` = `android-app://org.soos.remote/`), the settings card shows "Alert me when
the PC is unreachable"; toggling it opens `soos://heartbeat?on=1|0`, handled by `PairActivity` (rename to
`LinkActivity`), which also triggers the notification-permission request. If this proves unreliable in PR 2, the
fallback is a native switch on the `MainActivity` screen reachable from a launcher shortcut; the choice is made in
PR 2 with the evidence, not here.

### 3.4 Server (`crates/remote`)

- `/.well-known/assetlinks.json`: relation **`delegate_permission/common.handle_all_urls`** (TWA) instead of
  `delegate_permission/common.get_login_creds`.
- Remove the `android:apk-key-hash:` login origin (`WebOrAndroidApp`, `lib.rs:320`, `auth.rs:420-426`): passkeys
  in a TWA use the web origin.
- `[android]` table: becomes optional with a **built-in default** fingerprint (the owner's APK signing key, a
  constant in `crates/remote/src/lib.rs`, filled in PR 4). The table stays only to override it (a self-built APK).
- Keep everything else of the web app unchanged, except the enrollment page reading `#enroll=<code>` (pre-fill,
  then `history.replaceState` to drop the fragment) and the heartbeat switch of 3.3.

### 3.5 `soos-remote phone` (PR 3)

One subcommand that prints, in the terminal (UTF-8 half-block QR, a pure-Rust QR crate with no default features,
licence checked by `cargo deny`):

1. a QR code of the APK download URL of the latest release (constant pattern, no network call);
2. a fresh one-time enrollment code (same generator, file and expiry as `soos-remote enroll-code`) and a QR code of
   `soos://pair?origin=<rp_id origin>&code=<code>`;
3. the same two values as text, for a phone that cannot scan.

It refuses to run (exit 2, one line) when `rp_id` is not configured. The code stays a tailnet-only registration
credential, exactly as today.

### 3.6 Distribution (PR 4)

- `assembleRelease`, `isDebuggable=false`, `isMinifyEnabled=false` (no R8 config to maintain), reproducible
  (`SOURCE_DATE_EPOCH`, fixed versionCode from the workspace version).
- `.github/workflows/release.yml` builds the unsigned release APK and attaches it to the **draft** release; the
  owner signs it with `apksigner` (Docs/RELEASING.md) before publishing. CI holds no key (ADR 2026-12-09 rule).
- The built-in fingerprint constant (3.4) is that key's SHA-256.
- Remove the dead Android scaffolding: `setup.sh` `[java]=android [unzip]=android`, the `[android]` table
  re-rendering in `setup.sh` (about 300 lines; the default makes it unnecessary), `check_build_deps.sh` android
  group, and the references to the never-written `scripts/setup_android.sh`.
- Install guide (Docs/REMOTE_COMPANION.md §2j rewritten): 3 user steps (setup on the PC; Tailscale and the APK on
  the phone; `soos-remote phone` and scan).

## 4. Tests and invariants

- **Retired with the features they pin** (owner-approved by the 2026-12-11 refactor decision, recorded in the ADR):
  `tests/invariants/src/android_native_contract.rs`, `android_tour_contract.rs`, `android_heartbeat_contract.rs`,
  `android_alerts_feedback_contract.rs`; matrix rows ANA*, ATR*, AHB*, AAF* move to a "retired (#735)" note.
  `remote_android_contract.rs` (web/PWA parity) stays. The ROR12 read of `SoosApp.kt` is re-pointed to `app.js`.
- **New, small** (`tests/invariants/src/android_twa_contract.rs`, one module): manifest permissions and components
  are exactly the list of 3.1; no forbidden dependency (Compose, Credential Manager, WebView, Firebase, Play
  Services); no secret file; the release build type is not debuggable; the assetlinks relation is
  `handle_all_urls`; the server has no `android:apk-key-hash` origin left.
- **Kotlin JVM tests**: origin and deep-link validation, the heartbeat reachability rule (any HTTP status = up, two
  failures = one notification). Nothing else.
- **Rust tests**: assetlinks body, removed origin, `phone` output (QR present, code persisted like `enroll-code`,
  refusal without `rp_id`), `#enroll=` handling covered by the Playwright bench.

## 5. Delivery

| PR | Scope | Closes |
|---|---|---|
| 1 | This spec, the ADR, matrix component `android-twa` (rows planned) | — |
| 2 | App rewrite (3.1, 3.3), server 3.4 except the default fingerprint, invariant migration (4) | #357 |
| 3 | `soos-remote phone` (3.5), `#enroll=` in `app.js` | — |
| 4 | Release APK and signing (3.6), default fingerprint, setup cleanup, install guide | #498, #735 |

## 6. Risks

- R1 TWA requires a browser that supports it (Chrome; other browsers fall back to a Custom Tab). Documented.
- R2 Full screen depends on public Digital Asset Links verification (3.2). Documented.
- R3 `document.referrer` detection of the TWA (3.3) is best effort; PR 2 decides with evidence.
- R4 A single owner signing key becomes the trust anchor of every install; losing it means users reinstall.
  Recorded next to the release key in Docs/RELEASING.md.
