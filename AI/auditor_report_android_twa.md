# Auditor Report — Android App as a Trusted Web Activity Shell (GitHub #735, PR 2)

Phase 3 audit of the approved spec `AI/architect_spec_android_twa.md` (revision 3, with the
architect amendment of commit 38415ca: `ACCESS_NETWORK_STATE` and the persisted heartbeat state in
`Store.kt`), ADR 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install",
and the red contract of commits 88cb66b and 38415ca (`git diff origin/main...HEAD`):
`android/app/src/test/.../{OriginPolicyTest,ReachabilityTrackerTest}.kt`,
`crates/remote/tests/android_app_tests.rs`, `crates/gui/tests/remote_android_edit_tests.rs`,
`tests/browser/specs/pairing.spec.mjs`, `tests/invariants/src/android_twa_contract.rs`.

Code about to change, read for this audit: `crates/remote/src/{lib,config,server,webauthn,main}.rs`
(the `[android]` binding, `asset_links_response`, `parse_client_data_with_policy`),
`crates/remote/assets/app.js` (enrollment card, tour), `android/` (current native tree, manifest,
catalog, `settings.gradle.kts`), `scripts/android_build.sh`.

## Threat summary

| Surface | Threat | Where handled |
|---|---|---|
| `#enroll=<code>` fragment | One-time enrollment secret in a URL: history, Referer, logs, intent link, storage, DOM injection | C9–C14 |
| `soos://pair` (`LinkActivity`, exported, `BROWSABLE`) | Any web page or app can fire it: origin spoofing, parser confusion, tapjacking of **Pair** | C1–C5 |
| `Launcher` (exported launcher) | Another app starts it with an arbitrary `https` URL in the intent data | C6 |
| Heartbeat job | Network hygiene, main-thread I/O, unbounded wait or read, stale state | C15–C20 |
| Notifications | Mutable `PendingIntent`, permission on API 33+ | C21–C22 |
| `assetlinks.json` / WebAuthn | Empty or wrong statement, leftover app origin | C23–C26 |
| Gradle supply chain | New Google Maven artifacts trusted on first use | C27–C29 |

## Audit Constraints — Issue #735 (PR 2)

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | `OriginPolicy.parse` is a pure, allocation-bounded parser: reject input longer than 253 + 8 bytes **before** any work; ASCII only (any byte > 0x7E, control char, space, `\`, `%`, `@`, `[`, `]`, `_` refused); scheme compared case-insensitively to `https` then rebuilt as `https://`; host lower-cased; every label 1–63 chars of `[a-z0-9-]`, not starting or ending with `-`; at least one label before `ts.net`; no trailing dot, no empty label; optional single trailing `/` only. Never uses `java.net.URI`/`URL`/`android.net.Uri` for the decision (their lenient parsing differs across API levels). | `LinkActivity.kt::OriginPolicy.parse` | `OriginPolicyTest` + tester gaps T1 |
| C2 | `OriginPolicy.fromLink` matches the literal prefix `soos://pair?origin=` (scheme case per test), takes the rest as exactly one value with no `&`, `#` or second `origin`, percent-decodes it **exactly once** (strict `%XX`, malformed escape refused, `+` not turned into a space), then calls `parse`. A decoded value that still contains `%` is refused by C1 (no double decoding). | `LinkActivity.kt::OriginPolicy.fromLink` | `OriginPolicyTest` + T1 |
| C3 | `LinkActivity` reads only `intent.dataString` and only for `ACTION_VIEW`; it ignores every extra, the referrer and `getCallingPackage`. Invalid link: fixed error text, nothing stored, heartbeat untouched. The question text shows the normalized host from `parse`, never the raw input. | `LinkActivity.kt` | review; `test_atw3_link_activity_answers_only_soos_pair` (grep `OriginPolicy`) |
| C4 | The origin, the heartbeat flag and the reset heartbeat state are written **only** in the **Pair** click handler (also when an origin is already stored); no write in `onCreate`/`onNewIntent`. The **Pair** button sets `filterTouchesWhenObscured = true` (tapjacking by an overlay; no extra permission). | `LinkActivity.kt` | review; developer grep `filterTouchesWhenObscured` |
| C5 | Re-pairing (new or same origin) resets `failures = 0`, `alerted = false`; unchecking the box cancels the job (fixed job id) and resets the state; checking it schedules the job only after the origin is stored. | `LinkActivity.kt`, `Store.kt` | review; tester gap T6 |
| C6 | `Launcher.getLaunchingUrl()` returns **only** `Uri.parse(<stored origin>)` after re-validating it with `OriginPolicy.parse`; it never returns `super.getLaunchingUrl()`, never reads `intent.data`, and appends no path or query from the intent. No valid stored origin: start `LinkActivity` (explicit intent) and `finish()` before `super.onCreate` launches anything. No WebView fallback type, no `DEFAULT_URL` meta-data pointing elsewhere. | `Launcher.kt` | review; contract greps (`getLaunchingUrl`, no `webview`); tester gap T5 |
| C7 | Exactly the components and exports pinned by ATW2; `LinkActivity` declares `android:taskAffinity=""` and `android:excludeFromRecents="true"` (no task hijack of the confirmation screen, no stale screen in Recents). | `AndroidManifest.xml` | review |
| C8 | Keep `android:dataExtractionRules` (excluding all domains for cloud backup and device transfer) next to `allowBackup="false"`: on API 31+ `allowBackup` alone does not cover device-to-device transfer. | `AndroidManifest.xml`, `res/xml/data_extraction_rules.xml` | review; tester gap T7 |
| C9 | `app.js` reads `location.hash` **once** at start, before the tour and before any fetch; accepts only `^#enroll=[0-9A-Za-z-]{1,16}$`; any other `#enroll=` value is not pre-filled. Whenever the hash starts with `#enroll=` (valid or not) it is dropped with `history.replaceState(null, "", location.pathname + location.search)`; never `pushState`, never `location.hash = ""` (that leaves a `#` entry). | `app.js` | `pairing.spec.mjs` + T8 |
| C10 | The code is written only to `enrollCode.value` (never `innerHTML`, `textContent` of a visible element, `setText`, feedback, `console.*`, `localStorage`, `sessionStorage`, a cookie or any URL). It is sent only by the existing user-initiated `requestEnroll` POST body; **no automatic submit** on landing (it would burn an attempt of the limited code without a user gesture for `credentials.create`). | `app.js` | `pairing.spec.mjs` (localStorage) + T8/T9 |
| C11 | The intent link is built only from constants and `encodeURIComponent(location.origin)`: `"intent://pair?origin=" + enc(origin) + "#Intent;scheme=soos;package=org.soos.remote;S.browser_fallback_url=" + enc(ANDROID_APK_URL) + ";end"`; never from the fragment, the code, `document.referrer` or any server response; set with `setAttribute("href", ...)` on a created `<a>`; no `target`, no `window.open`. | `app.js` | `pairing.spec.mjs` exact `href`; `test_atw3_app_js_pairing_constants` |
| C12 | `ANDROID_APK_URL` stays the exact `https://github.com/soos-security/soos/releases/latest/download/soos-android.apk` constant (no `http`, no configurable value). | `app.js` | `test_atw3_app_js_pairing_constants` |
| C13 | The tour is suppressed on an `#enroll=` landing without writing the "seen" key; the Funnel hint is a fixed text set with `setText`. | `app.js` | `pairing.spec.mjs` |
| C14 | Server side: no change may log the request target, `Referer` or `register-options` body; `Referrer-Policy: no-referrer` and the CSP of `http.rs` stay unchanged (fragments never reach the server; this keeps the code out of any outbound Referer). | `crates/remote/src/http.rs`, `server.rs` | existing header tests; review |
| C15 | Heartbeat probe: `HttpsURLConnection` only (cast refused otherwise), `requestMethod = "GET"`, `instanceFollowRedirects = false`, `useCaches = false`, `connectTimeout = 5_000` **and** `readTimeout = 5_000`, no `Cookie`/`Authorization` header, no `CookieHandler`, no custom `TrustManager`/`HostnameVerifier`/`SSLSocketFactory` (system CAs via the network security config). | `Heartbeat.kt` | `test_atw4_heartbeat_job_shape` + T3 |
| C16 | The probe reads `responseCode` only and never reads the body (`inputStream`/`errorStream` untouched); `disconnect()` in `finally`. Any `IOException`/`RuntimeException` (TLS, connect, timeout, `-1`) maps to `null` → failure; nothing is rethrown, nothing logged. | `Heartbeat.kt` | T3; contract forbids `Log.*`/`println` |
| C17 | The probe URL is `OriginPolicy.parse(stored) + "/api/status"`; an absent or invalid stored origin cancels the job and returns without network. | `Heartbeat.kt` | review; T4 |
| C18 | `onStartJob` does no network on the main thread: one plain `Thread` (no coroutines), returns `true`, calls `jobFinished(params, false)` in `finally`; `onStopJob` returns `false`. One probe per run, no retry loop. | `Heartbeat.kt` | review |
| C19 | `shouldProbe` uses `areNotificationsEnabled()` and `NET_CAPABILITY_VALIDATED` of the active network (`ACCESS_NETWORK_STATE`); a skip does not touch the stored counter. The job is periodic 15 min, `setPersisted(true)`, `setRequiredNetworkType(NETWORK_TYPE_ANY)`. | `Heartbeat.kt` | `ReachabilityTrackerTest`, `test_atw4_heartbeat_job_shape` |
| C20 | `ReachabilityTracker` clamps a restored `failures` to `0..2` before use (no `Int` overflow on `+1`); the counter and alert flag are persisted after every recorded probe. | `Heartbeat.kt`, `Store.kt` | `aCorruptStoredCounterIsClamped` |
| C21 | The notification `PendingIntent` targets `Launcher` by explicit class with `FLAG_IMMUTABLE` (`or FLAG_UPDATE_CURRENT` allowed); no mutable or implicit `PendingIntent` anywhere. Notification texts are the fixed `Notice` titles; no origin, IP or error text in them. | `Heartbeat.kt` | developer grep `FLAG_IMMUTABLE`; T10 |
| C22 | `POST_NOTIFICATIONS` is requested only when `Build.VERSION.SDK_INT >= 33` and only from the checkbox; denial leaves the flag on but `areNotificationsEnabled()` makes every run a skip. Channel created before scheduling. | `LinkActivity.kt` | review |
| C23 | `Shared.asset_links` becomes a non-optional `Vec<u8>` computed once at start from the `[android]` override or `AndroidAppConfig::built_in()`, independent of `rp_id`; the route never serves an empty `200` (replace `unwrap_or_default()` by a value that cannot be empty, or assert non-empty at construction and fall back to the built-in body). No log line names the package or fingerprint. | `config.rs::asset_links_json`, `server.rs` | `test_atw5_asset_links_*` |
| C24 | `BUILT_IN_ANDROID_CERT_FINGERPRINT` stays the all-zero placeholder in PR 2 (matches no real certificate, so it grants nothing); PR 4 replaces it. No code path treats the placeholder specially. | `lib.rs` | `test_atw5_built_in_app_is_the_soos_package_and_fingerprint` |
| C25 | Remove `ANDROID_ORIGIN_PREFIX`, `OriginPolicy::WebOrAndroidApp`, `ClientOrigin::AndroidApp`, `RelyingParty::with_android_app`, `AndroidAppConfig::origins` and the `androidPackageName` member; origin comparison stays byte-exact to `https://<rp_id>`; `crossOrigin`/`topOrigin` rules unchanged. `[android]` keeps `deny_unknown_fields`, the package and fingerprint validation and the redacted `Debug`. | `webauthn.rs`, `auth.rs`, `config.rs`, `server.rs` | `test_atw5_*`, `test_atw5_no_apk_key_hash_origin_left` |
| C26 | Zero new `unwrap`/`expect`/`panic!`/indexing/unchecked arithmetic in `crates/remote/src` and `crates/gui/src` production code; workspace lints stay as they are. | remote, gui | `cargo clippy -D warnings` |
| C27 | Gradle: exact pins for `com.google.androidbrowserhelper:androidbrowserhelper` and `androidx.core:core-ktx`; Google Maven content filter keeps `com.google.*`/`androidx.*` there; `verification-metadata.xml` regenerated by `scripts/android_build.sh bootstrap` on an **empty** cache (no stale Compose/credentials/coroutines entries), SHA-256 only, no `<trust>`; the PR states the `androidbrowserhelper` AAR/POM SHA-256 cross-checked against an independent HTTPS download from `dl.google.com`. | `android/gradle/*` | `test_atw2_no_forbidden_dependency`; PR body |
| C28 | `android_build.sh`: `ALLOWED_PERMISSIONS` exactly `ACCESS_NETWORK_STATE`, `INTERNET`, `POST_NOTIFICATIONS`, `RECEIVE_BOOT_COMPLETED` and the androidx `DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`; if the merged APK carries any other permission (e.g. from the library), fail and return to the architect rather than widening the list. Header comment rewritten (no Credential Manager/biometric text). | `scripts/android_build.sh` | `test_atw2_manifest_permissions_are_exactly_four`; CI `check_permissions` |
| C29 | No keystore, signing config or APK committed; `release` build type `isDebuggable = false`, `isMinifyEnabled = false`. | `android/app/build.gradle.kts` | `test_atw2_release_build_type_is_not_debuggable`, `test_atw2_no_secret_files_under_android` |
| C30 | English only in code, strings, comments and the report; no test modified or weakened. | all | `candid_review.sh` |

## Accepted residuals (documented, not blocking)

- R-a The enroll URL may remain in the QR scanner's history and in Chrome's history database
  (the entry recorded at navigation, before `replaceState`). Mitigated by the 300 s expiry, the
  attempt limit and single use; record it in `Docs/REMOTE_COMPANION.md` §8 in PR 4.
- R-b Spec R5: after a user-confirmed pairing, any `*.ts.net` site can copy the public statement.
- R-c The merged manifest may gain library components (`androidx.profileinstaller`
  `ProfileInstallReceiver`, guarded by `android.permission.DUMP`; `androidx.startup` provider,
  not exported). The static contract checks the source manifest only; see tester gap T11.

## Tester gaps (recommended additive tests; no test was edited by the auditor)

- T1 `OriginPolicyTest.refusesEverythingElse` lacks: non-ASCII/IDN homograph host
  (`https://pс.tail1234.ts.net` with Cyrillic `с`), backslash (`https://evil.example\.ts.net`,
  `https:\\pc.ts.net`), percent-encoding inside the origin (`https://pc%2Etail1234.ts.net`,
  `https://pc.tail1234.ts.net%2F`), leading/trailing hyphen labels (`https://-pc.ts.net`,
  `https://pc-.ts.net`), a 64-char label, a tab, `https:/pc.ts.net`, `https:///pc.ts.net`. `refusesAnyOtherLink` lacks: double
  encoding (`origin=https%253A%252F%252F...`), malformed escapes (`%2`, `%zz`), `%00`, `+`,
  an unencoded `@` (`origin=https%3A%2F%2Fevil.example%40pc.ts.net`), an encoded `#`
  (`%23`), a link of excessive length.
- T2 `pairQuestion` with a punycode (`xn--`) host: the text must show the ASCII form.
- T3 `test_atw4_heartbeat_job_shape` accepts a single `5_000`: require both
  `connectTimeout` and `readTimeout`, `useCaches = false`, and forbid `inputStream`/`errorStream`
  /`readBytes`/`readText` in `Heartbeat.kt` (body never read).
- T4 No check that the heartbeat re-validates the stored origin (`OriginPolicy` named in
  `Heartbeat.kt`).
- T5 No check that `Launcher.kt` names `OriginPolicy` and not `super.getLaunchingUrl` or
  `intent.data` (C6).
- T6 No test that re-pairing resets the heartbeat state (a pure `Store`-free helper or a grep).
- T7 The contract dropped the `dataExtractionRules` pin of the old ANA9.
- T8 `pairing.spec.mjs`: no case for a malformed or hostile fragment (`#enroll=<img src=x onerror=...>`,
  a 10 KB value, `#enroll=` empty): must not pre-fill, must not inject, must still drop the fragment.
- T9 `pairing.spec.mjs`: the Funnel case checks neither `localStorage`/`sessionStorage` nor the
  history call counts; no test asserts that no request is sent on landing (no auto-submit,
  code absent from every request URL and body until the user taps Enroll).
- T10 No grep for `FLAG_IMMUTABLE` and no `FLAG_MUTABLE` in the Kotlin sources.
- T11 `check_permissions` covers permissions only; an `aapt2 dump xmltree` check of exported
  components in the merged manifest would close R-c (can be scheduled with PR 4's release CI).

## Pre-existing violations found (not introduced by this change)

- `config.rs::AndroidAppConfig::asset_links_json` ends with `unwrap_or_default()`: an
  (unreachable) serialization failure would serve an empty `200` body. Addressed by C23.
- `app.js` tour text (line ~2718) still tells the user to remove the `[android]` table; the
  contract `test_atw5_no_apk_key_hash_origin_left` requires its removal in PR 2.

## Clearance: CLEARED

No blocking finding: the spec and the contract are sound; the risks above are closed by
C1–C30, which the developer must satisfy. Tester gaps T1–T11 are recommended additive tests (they
strengthen, never weaken, the contract) and may be added by the tester before or alongside the
developer phase.
