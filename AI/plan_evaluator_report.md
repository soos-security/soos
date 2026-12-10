# Plan Evaluation Report
- **Date**: 2026-12-11
- **Issue**: GitHub #735 (epic) — Android app as a Trusted Web Activity shell with a one-QR install (`AI/BACKLOG.md` "Android App as a Trusted Web Activity Shell")
- **Branch**: `feat/android-twa-spec`
- **Base commit**: `b5d31fa` (`origin/main`, merged into the branch by `d7f80db`)
- **Round**: 2. Plan evaluated: `AI/architect_spec_android_twa.md` revision 2, ADR 2026-12-11 (`AI/DECISIONS.md` line 199), matrix ATW1–ATW8, the new BACKLOG entry. Round 1 (`bf236a3`) raised F1–F12 with REVISION_REQUIRED.
- **Owner rule applied**: "best optimized and least messy". Over-engineering counts as a defect, the same as an error.

## 1. Round 1 Findings: Resolution

| # | Round 1 finding | Revision 2 | Status |
|---|---|---|---|
| F1 | `soos://` QR unreliable, exposes the code | §3.1: one QR `https://<rp_id>/#enroll=<code>`, passkey created in Chrome, then an `intent://pair?origin=…;package=org.soos.remote;S.browser_fallback_url=<APK URL>` link with no code; ADR (5) and ATW3/ATW6 match | Resolved (see N1 for the re-pair path) |
| F2 | Silent re-pairing | §3.1 step 4: "Pair with <host>?" on every link, also when an origin is stored; invalid link stores nothing; R5 | Resolved |
| F3 | Over-built heartbeat switch | §3.3 referrer and `soos://heartbeat` gone; one checkbox on the pairing screen; `areNotificationsEnabled()` skip | Resolved (see N4 for API < 33) |
| F4 | Release path vs ADR 2026-12-09 / RLW7 | §3.6: `release.yml` and RLW7 untouched; `android.yml` builds twice and compares; owner rebuilds, compares, signs, attaches | Resolved (see N2 for which CI run the owner compares with) |
| F5 | Incomplete affected-file list | §4 lists the round 1 items | Mostly resolved; residue in N6 |
| F6 | `[android]` semantics | §3.4: optional override, still parsed (`deny_unknown_fields` safe), `AndroidRequiresFunnel`/`AndroidRequiresRpId` dropped, setup never renders it, assetlinks served on every install | Resolved |
| F7 | Heartbeat facts | §3.2 `Heartbeat.kt`: `403 login_required`, `502` from `tailscale serve` = reachable, system CAs, no redirects, no cookie, no-network skip, residual carried over, offline-Funnel reasoning | Resolved |
| F8 | Launcher library and manifest | `LauncherActivity` + `getLaunchingUrl()`, `<queries>` CustomTabsService, optional `DelegationService` allowed by the contract, `verification-metadata.xml` regenerated | Resolved (see N8, N10) |
| F9 | minSdk | minSdk 29 | Resolved (see N4) |
| F10 | Code lifetime and Funnel landing | Enrollment happens first, inside the 300 s; APK install comes after; Funnel hint line | Resolved (see N3, N5) |
| F11 | Reproducibility details | versionCode `major*10000 + minor*100 + patch`, VCS info and dependency-info off, no baseline profile, no R8, fixed asset name `soos-android.apk`; `SOURCE_DATE_EPOCH` no longer claimed | Resolved (see N2, N9, N11) |
| F12 | Housekeeping | ROR12 Kotlin half dropped; epic #735 now says retirement is in PR 2; BACKLOG entry added; duplicate 2j renumbered | Resolved |

## 2. Coverage Matrix

| Acceptance line (epic #735 / ATW) | Spec element | Status |
|---|---|---|
| ATW1 decision and spec recorded | ADR 2026-12-11, spec | Mapped |
| ATW2 TWA shell + heartbeat only, exact manifest | §3.2 | Mapped; ATW2 points to "spec §3.1", the manifest is in §3.2 (N7) |
| ATW3 one https QR, intent link, confirmed pairing | §3.1 | Mapped |
| ATW4 heartbeat rule | §3.2 `Heartbeat.kt` | Mapped |
| ATW5 `handle_all_urls`, no apk-key-hash origin, `[android]` override | §3.4 | Mapped |
| ATW6 `soos-remote phone` | §3.5 | Mapped |
| ATW7 reproducible, not debuggable, owner-signed, built-in fingerprint | §3.6 | Mapped; the CI comparison point is underspecified (N2) |
| ATW8 three-step guide, scaffolding removed | §3.6 | Mapped |

No backlog TDD test names exist for #735; ATW2–ATW8 are the acceptance lines.

## 3. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| apk-key-hash prefix at `lib.rs:320` | `crates/remote/src/lib.rs:320` | `android:apk-key-hash:` | Yes |
| `WebOrAndroidApp` at `auth.rs:420-426` | `auth.rs:419-427` | login only | Yes |
| Funnel `/api/status` without session | `server.rs:1621` | `403 login_required` | Yes |
| `AndroidRequiresFunnel` / `AndroidRequiresRpId` | `config.rs:383-387, 580-583` | present | Yes (to drop) |
| `rp_id` host ends `.ts.net` (pair link validation) | `config.rs:896-899` `validate_rp_id` | valid DNS name ending `.ts.net` | Yes, the `LinkActivity` rule matches |
| `#enroll` pre-fill works on the tailnet without sign-in | `server.rs:805` (`enrollment` = tailnet and `rp_id`), `app.js:541` `showApp` | the enroll section is shown in tailnet mode without login | Yes |
| Over Funnel without a session the page lands on sign-in | `app.js` `resume()` → `showLogin()` | `showApp` (and `enrollSection`) never runs | Relevant to N5 |
| First visit opens the 11-step tour | `app.js:2994` `offerTour` → `openTour` when no stored flag | a fresh Chrome profile on the phone sees the tour first | Relevant to N3 |
| CSP does not block an `intent:` navigation | `http.rs:264` | no `navigate-to`; `form-action 'none'` only | Yes |
| minSdk today | `android/app/build.gradle.kts:20` | 34 (compile/target 36) | Spec changes it to 29 |
| `android.yml` triggers | `.github/workflows/android.yml:17-30` | PR/push on `android/**`, the build script, the workflow; `workflow_dispatch`; no tag, no `Cargo.toml` | Relevant to N2 |
| Release job | `release.yml:162-170` | `gh release create --draft --verify-tag`, no prerelease flag | `releases/latest/download/` resolves once published (N9) |
| Workspace version | `Cargo.toml:30` | `0.1.0` → versionCode 100 | Yes |
| Repository | `git remote` | `soos-security/soos` | Matches the §3.6 URL |

## 4. Pillar Analysis

### Pillar 1 — Architecture and threat model
- Scenario: a page fires `intent://pair?origin=https://evil.<tailnet>.ts.net…`. The app shows "Pair with evil…?", and nothing is stored without a tap. Re-pairing always asks. PASS; the residual (a confirmed pairing with an attacker host gets full screen through a copied public statement) is recorded as R5.
- Scenario: another app claims `soos://`. The link is an explicit-package `intent://` that carries no code, so a claiming app learns only the public origin. PASS.
- Scenario: the user reinstalls the app or clears its data. The only path back to `LinkActivity` is the link shown after a *successful enrollment*, so each reinstall forces a new enrollment code and a duplicate passkey. Not a security hole, but messy. → N1 (MINOR).

### Pillar 2 — PAM deadline and concurrency
- No change to `crates/pam`, daemon IPC or any PAM path; `soos-remote phone` is an offline CLI path. N/A, PASS.

### Pillar 3 — Panic safety and fail-closed
- Heartbeat, PC off on the tailnet: connect to the 100.x address times out → failure. PC on, soos-remote down: `tailscale serve` answers 502 → reachable (stated and intended). PC off, Funnel: TLS ends on the node, so no HTTP status → failure. A captive portal cannot produce a status because of system-CA validation and no redirects. PASS.
- Phone on Wi-Fi with the Tailscale VPN switched off and a tailnet-only PC: two failures → false "PC unreachable". This is covered by the carried-over residual ("a network that does not reach the tailnet"), which is accepted. PASS.
- `Launcher` with no origin stored: `LauncherActivity.onCreate` launches the TWA from `getLaunchingUrl()`, so the redirect to `LinkActivity` must happen before any launch, never with a null or empty URL. → N10 (MINOR).

### Pillar 4 — Dependencies
- android-browser-helper (Apache-2.0, brings `androidx.browser`) plus `core-ktx`; no Play Services, Firebase or Compose. The Rust QR crate has no default features and is checked by `cargo deny`. PASS. The Gradle TOFU bootstrap still needs its artifact upload, which §3.6 words contradict. → N8 (MINOR).

### Pillar 5 — Data confidentiality
- The code lives only in the URL fragment (never sent to a server) and is cleared by `history.replaceState`; the intent link carries no code. The app stores only the origin and a flag. `allowBackup=false`. PASS.

### Pillar 6 — Test integrity
- The retired invariant files are owner-approved (ADR item 6); the migrated Rust tests are listed by file. A few consumers are still missing from §4. → N6 (MINOR).
- Test power: the "exact manifest" contract now allows the optional `DelegationService` and the `<queries>` entry, so it no longer blocks a correct app. The JVM rule "any HTTP response = reachable" fails against the old `classify` (non-JSON → unreachable), as required. The Playwright bench should also assert that the fragment is removed (`location.hash === ""` after load), or a wrong implementation that leaves the code in the URL passes. → part of N3.

## 5. New Findings (round 2)

1. **[MINOR] N1 — Re-pairing and reinstall need a fresh enrollment.**
   *Evidence*: §3.1 step 3 shows "Open in the soos app" only after a successful enrollment. After a reinstall, cleared app data, or the first-time install where the user taps the link before the APK finished installing and then reloads the page, the only way back to `LinkActivity` is a second code and a second passkey.
   *Fix*: show the link whenever the page was opened from a `#enroll=` landing (tailnet mode), before and after the enrollment, with the code still kept out of the link. One condition, no detection. A re-pair is then "scan, tap the link", and an unused code simply expires. Note in the spec that Chrome uses `S.browser_fallback_url` only when the package is not installed, and that the fallback value must be URL-encoded inside the intent URI.

2. **[MINOR] N2 — The CI hash the owner compares with may not exist for the release commit.**
   *Evidence*: versionCode and versionName come from `[workspace.package] version` (`Cargo.toml`), but `android.yml` only runs on changes under `android/**`, the build script or the workflow (lines 17-30). The version bump of a release therefore changes the APK without any CI build of it.
   *Fix*: state that `android.yml` also runs on `v*` tag pushes (or that the owner dispatches it on the tag through the existing `workflow_dispatch`) and prints the APK SHA-256 in the job summary. Pass the version from `scripts/android_build.sh` (for example `-PsoosVersion=`), instead of having Gradle parse `Cargo.toml`.

3. **[MINOR] N3 — The first landing opens the 11-step tour over the enrollment.**
   *Evidence*: `offerTour()` opens the tour on any first visit (`app.js:2994`). The phone's Chrome is a fresh visitor, so the tour covers the enroll card while the 300 s code is running.
   *Fix*: do not offer the tour on a `#enroll=` landing (one condition next to the pre-fill). The tour is then offered at the first TWA launch, which shares Chrome's storage. The bench asserts the pre-fill, that the hash is cleared and that no tour opened.

4. **[MINOR] N4 — `POST_NOTIFICATIONS` with minSdk 29.**
   *Evidence*: this runtime permission exists only from API 33. On API 29–32, requesting it is denied immediately, and the permission is not needed.
   *Fix*: request it only when `SDK_INT >= 33`; `areNotificationsEnabled()` stays the single gate on every API level. Create the notification channel before the first notification (API 26+). `RECEIVE_BOOT_COMPLETED` is correctly present for the persisted job (`setPersisted(true)` throws without it), and the JobService is guarded by `BIND_JOB_SERVICE`. The 15-minute period is the JobScheduler minimum.

5. **[MINOR] N5 — The Funnel hint must live on the sign-in path.**
   *Evidence*: over Funnel without a session, `resume()` calls `showLogin()`, and `showApp()` (where the enroll section lives) never runs.
   *Fix*: state that the `#enroll=` fragment is read before `resume()` branches, and that the "Connect Tailscale on this phone, then scan again" line shows on the sign-in screen. The fragment is cleared there too.

6. **[MINOR] N6 — Residue of the affected-file list.**
   Add to §4: `Docs/GUI_APPLICATION.md` (lines ~270-275, the `[android]` Internet-access refusal); `Docs/CI_CD_AND_SECURITY.md:82` and `tests/docker/setup_packages_test.sh` (`ALL_GROUPS`/`INSTALLED_GROUPS` contain `android`, SDP22); the "native Android app" texts of `remote_tour_contract.rs` (~1646-1663, §2k and walkthrough 222), beyond the `[android]` tour sentence; the `config.rs`/`webauthn.rs`/`auth.rs` unit tests of the removed origin policy; the `tests/invariants/src/lib.rs` module registrations. The web-Android tests (`android_webauthn_tests.rs`, `android_assets_tests.rs`, `android_push_tests.rs`, push-protocol/push-sender Android tests) are unaffected; say so, so that PR 2 does not touch them.

7. **[MINOR] N7 — Stale reference.** ATW2 says "exactly as spec §3.1"; the manifest is in §3.2. Fix the row.

8. **[MINOR] N8 — `android.yml` "no upload, no artifact" contradicts the Gradle TOFU bootstrap.**
   *Evidence*: the current workflow uploads the generated `verification-metadata.xml` and fails while it lists no component (header, lines 10-13). §3.2 regenerates that file for the new dependency set.
   *Fix*: write "no APK upload"; the bootstrap artifact for the owner's review stays.

9. **[MINOR] N9 — `releases/latest/download/soos-android.apk` breaks on any published release without the APK.**
   *Evidence*: `latest` resolves only to the newest published, non-prerelease release. A draft is invisible, so the attach-to-draft flow works. But a release published without the asset makes the fallback link of every installed `app.js` answer 404.
   *Fix*: make attaching `soos-android.apk` a required checklist step before publishing in `Docs/RELEASING.md`, and never mark a release prerelease (or state the consequence).

10. **[MINOR] N10 — `Launcher` without an origin.**
    *Evidence*: `LauncherActivity` launches from `onCreate` using `getLaunchingUrl()`.
    *Fix*: the spec should say the redirect to `LinkActivity` happens before the TWA launch, through the library's deferred-launch hook if it has one (to be verified against the pinned android-browser-helper version), otherwise by checking in `onCreate` and finishing. A JVM or contract test checks that a missing origin never yields a launch URL.

11. **[MINOR] N11 — versionCode bound.** `major*10000 + minor*100 + patch` is monotonic only while minor and patch stay below 100. State that bound, and have `scripts/android_build.sh` refuse a version outside it.

Observations, not findings: `soos-remote phone` and `enroll-code` share the generator and file, which is right. Folding the QR into `enroll-code --qr` would be one subcommand fewer, but D4 names `phone`, so this is left to the owner. Between PR 2 and PR 4, assetlinks serves the placeholder fingerprint; this is harmless, because no APK matches it.

## 6. Verdict
VALIDATION_VERDICT: APPROVED

All six round 1 MAJOR findings (F1–F6) are resolved and the six MINOR ones are addressed. The revision is smaller and cleaner than revision 1: one QR, no custom-scheme QR, no referrer detection, `release.yml` untouched, and `[android]` reduced to an override. No new CRITICAL or MAJOR issue was found. N1–N11 are MINOR. Fold them into the spec text or into the PR that owns them (N1, N3, N4, N5, N7, N10 in PR 2; N2, N8, N9, N11 in PR 4; N6 split between PR 2 and PR 4) before the tester-agent writes the corresponding tests.
