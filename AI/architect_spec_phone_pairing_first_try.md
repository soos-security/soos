# Architect Spec — Phone App Pairing Works on the First Try (GitHub #899, web and Android parts)

- **Branch**: `feat/phone-pairing-first-try` (from `main` at `0ee19f87`, rebased on `5e4c09bd`)
- **ADR**: 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install", amendment
  of 2026-12-22 "the app scans the pairing QR code" (written by this change).
- **Owner decisions (2026-12-22, binding, given directly by the owner)**:
  - OD-1 The app scans the pairing QR code itself. `android.permission.CAMERA` is approved (tenth
    permission), requested at run time only when the user taps Scan, refusable. `com.google.zxing:core`
    (pure Java) is approved as the decoder. No Google Play Services, ML Kit or CameraX: the framework
    `android.hardware.camera2` API. The same QR code keeps working with the phone's camera app.
  - OD-2 The unpaired screen also accepts a typed PC address through the same `OriginPolicy`.
  - OD-3 "Open in the soos app" is offered on every `#enroll=` landing, the Funnel sign-in screen
    included. Storing the PC origin in the app grants nothing. Adding a passkey stays tailnet-only
    (server unchanged) and an `#enroll=` landing still never opens the passkey prompt by itself.
  - OD-4 Every owner step will move to the desktop GUI (its rework is a separate change; `crates/gui`
    is not touched here). User texts name the action first and the command as today's way.
  - OD-5 Four test migrations are authorized, each at least as strict: `PERMISSIONS` 9 to 10
    (`CAMERA`), `LIBRARIES` 3 to 4 (`com.google.zxing:core`), a new named Kotlin group for the
    pairing scan with its exact file list and line cap, one more activity (the scan screen, not
    exported, no intent filter). Nothing else in an existing test changes.

## 1. Scope

Web: the page offers the intent link on every `#enroll=` landing and says why the enrollment card is
missing when it was served over Funnel. Android: the unpaired screen gets numbered steps, a Scan
button and a typed-address field; a new scan screen decodes the QR code; a scanned enrollment code is
carried once, in memory, to the page the app opens after Pair. No server change. No GUI change.

## 2. Files

| File | Kind | Content |
|---|---|---|
| `crates/remote/assets/index.html` | changed | new `section.pairing`, a class and no id because RMC-S50 and RMO-S12 pin the page's id set (heading, `p.pairing-funnel`, the one `a.open-in-app`); the link leaves the enrollment card |
| `crates/remote/assets/app.js` | changed | `readEnrollLanding` shows the pairing card; `showPairingMode(mode)` shows the Funnel line; one `intent://` builder |
| `android/.../Pairing.kt` | new, pure, JVM-tested | `PairingTarget`, `PairingInput`, `PendingEnroll`, `ScanHandOff`, `PairingText`, `ScanGeometry`, `QrFrame` |
| `android/.../PairingScreen.kt` | new, Android views | the unpaired screen (steps, Scan button, message line, address field, Continue) |
| `android/.../ScanActivity.kt` | new, Android | the scan screen: run-time `CAMERA` request, camera2 preview, `QrFrame.decode`, result |
| `android/.../LinkActivity.kt` | changed (shell) | unpaired screen instead of one line; scan result and typed address lead to the same confirmation |
| `android/.../Launcher.kt` | changed (shell) | the launching URL is the validated origin plus `PendingEnroll.take` |
| `AndroidManifest.xml` | changed | `CAMERA`; `<uses-feature android.hardware.camera required=false>`; unexported `ScanActivity`, portrait, no filter |
| `android/gradle/libs.versions.toml`, `app/build.gradle.kts`, `gradle/verification-metadata.xml` | changed | `zxing = "3.5.4"`, `zxing-core`, three verified artifacts (jar, pom, parent pom) |
| `scripts/android_build.sh` | changed | `CAMERA` in the APK allowlist |

ZXing version: 3.5.4 (2025-11-11). 3.6.0 was published on 2026-12-19, three days before this change;
by analogy with the seven-day wait the repository applies to its automated GitHub Actions and npm
updates (`.github/dependabot.yml`; Gradle dependencies have no automated update), 3.6.0 is a
follow-up bump, tracked by hand.

## 3. Types (package `org.soos.remote`, all in `Pairing.kt`, no Android import)

- `class PairingTarget(val origin: String, val code: String?)`: a validated origin and, from an
  enrollment QR code only, its one-time code.
- `object PairingInput`
  - `const val MAX_QR = 802` (the longest `soos://pair` link `OriginPolicy.fromLink` accepts),
    `const val MAX_TYPED = 261` (the longest input `OriginPolicy.parse` accepts), `MAX_CODE = 16`.
  - `fun fromQr(text: String): PairingTarget?`: `null` when longer than `MAX_QR` or when any
    character is outside `'!'..'~'`. Then exactly one of: `soos://pair?origin=…` through
    `OriginPolicy.fromLink` (no code); `https://<host>.ts.net[/]` through `OriginPolicy.parse` (no
    code); `<that origin>[/]#enroll=<code>` with `code` matching `[0-9A-Za-z-]{1,16}`. Anything
    else is `null`.
  - `fun fromTyped(raw: String): String?`: `null` when longer than `2 * MAX_TYPED`; trims; adds
    `https://` when the text holds no `://`; then `OriginPolicy.parse`. `http://…` is refused,
    never upgraded.
  - `fun validCode(code: String): Boolean`.
- `object PendingEnroll` (the only holder of the code after Pair; process memory only)
  - `const val TTL_MS = 60_000L`
  - `fun put(code: String?, nowMs: Long)`: keeps `code` only when `validCode`, else clears.
  - `fun take(nowMs: Long): String`: clears, and returns `"/#enroll=<code>"` when a code was put at
    most `TTL_MS` before `nowMs` (and not after it), else `""`.
- `object ScanHandOff`: `put(text: String?)` and `take(): String?` (clears). The text of a finished
  scan between the scan screen and the pairing screen, in process memory (it may hold a code, so it
  is not an activity-result extra). It has no expiry: every scan result overwrites it and every
  result delivery empties it.
- `object PairingText`: every text of the unpaired and scan screens (`STEPS`, `SCAN`, `CAMERA_APP`,
  `ADDRESS_LABEL`, `ADDRESS_HINT`, `CONTINUE`, `ADDRESS_INVALID`, `SCAN_PROMPT`, `NOT_PAIRING_CODE`, `CAMERA_DENIED`,
  `CAMERA_FAILED`, `CANCEL`). `STEPS` is three numbered lines; the command `soos-remote phone`
  appears only as `(today: run soos-remote phone in a terminal)`.
- `object ScanGeometry`
  - `fun pick(sizes: List<Pair<Int, Int>>): Pair<Int, Int>?`: the largest area within 1280 x 960;
    `null` when no size fits (a larger frame is never used: the scan then fails over to the
    typed address).
  - `fun crop(viewWidth, viewHeight, bufferWidth, bufferHeight): Pair<Float, Float>`: the two scale
    factors (one is 1, the other at least 1) that turn the stretched portrait preview into a centre
    crop; `(1f, 1f)` for a non-positive input.
- `object QrFrame`
  - `fun copyLuma(plane: ByteBuffer, rowStride: Int, width: Int, height: Int, out: ByteArray): Boolean`:
    copies `height` rows of `width` bytes; `false` (nothing decoded) on any size that does not fit.
  - `fun decode(luma: ByteArray, width: Int, height: Int): String?`: `QRCodeReader` only (QR codes,
    no other format); every ZXing `ReaderException` and `RuntimeException` gives `null`.

## 4. Behaviour

**Unpaired screen** (`LinkActivity` opened without a link, or with an invalid one): the steps, the
**Scan the QR code** button, one message line, the address field and **Continue**. An invalid typed
address or an invalid scan shows a fixed message; nothing is stored. A valid one shows the existing
confirmation (`Pair with <host>?`, the alert checkbox, **Pair**). `Store` is written only by the Pair
tap, as before. The pending target survives a configuration change in memory only
(`onRetainNonConfigurationInstance`); it is never written to a saved-state `Bundle`.

**Scan screen** (`ScanActivity`, started for a result by `LinkActivity` only): asks for `CAMERA` when
it is not granted, each time it comes to the front without it (once per screen; an interrupted
request is asked once more, then counts as a refusal); a refusal ends the screen with `RESULT_DENIED` and the unpaired screen explains and
keeps the address field. With the permission: back camera, one preview size from `ScanGeometry.pick`
for both the `TextureView` and a `YUV_420_888` `ImageReader`, `TEMPLATE_PREVIEW` only. Each frame:
luma plane into one reused array, `QrFrame.decode` (dark on light, then light on dark: a light
terminal shows the PC's code inverted), `PairingInput.fromQr`. A valid target ends the screen with
a bare `RESULT_OK`; the decoded text crosses to `LinkActivity` through `ScanHandOff` (process
memory, one take), never through the result intent; an invalid QR code shows `NOT_PAIRING_CODE` and scanning
goes on. The camera opens only while the screen is resumed and closes in `onPause`; all camera state
lives on one handler thread that ends only when no open is pending; the luma array is zeroed when the
camera closes. A camera error ends the screen with `RESULT_FAILED`.

**Carry-over**: on Pair, `PendingEnroll.put(target.code, now)` (a link or typed target clears it).
`Launcher` appends `PendingEnroll.take(now)` to the validated stored origin, once. The page then reads
`#enroll=<code>` exactly as from the camera app. The origin is never taken from the scan result
directly: `LinkActivity` parses the returned text again and the user confirms the host.

**Web**: `readEnrollLanding` sets the link (the one `intent://` builder) and shows `section.pairing`
on every `#enroll=` landing; it still pre-fills only a well-formed code, drops the fragment and
returns `true` (the start-up branch `tourOffered = true; autoSignInOnLanding = false;` is unchanged).
`resume` calls `showPairingMode(state.mode)`: on a landing, `p.pairing-funnel` holds the fixed Funnel
line and is visible only when `mode === "funnel"`. The sign-in card keeps its hint "Connect Tailscale
on this phone, then scan again". No inline script or style, no new request, nothing stored.

## 5. Security invariants

1. The stored origin is written only after the user taps Pair on a host shown by `OriginPolicy`.
2. No intent extra, scan result or typed text reaches `Store` or the launching URL without
   `OriginPolicy` (`LinkActivity` re-parses; `Launcher` re-parses the stored origin).
3. The enrollment code is never in `Store`, a `Bundle`, an intent extra, a notification or a log.
   Inside the app it stays in process memory (`ScanHandOff` and the pending target while the scan and confirmation screens
   live, then at most 60 s in `PendingEnroll` after the Pair tap); it leaves the app once, as the fragment of the validated address the browser
   opens, exactly as when the camera app opens that address.
4. Frames: no file, no bitmap, no log, no network; `TEMPLATE_PREVIEW` only; an in-memory luma array
   (ZXing makes an inverted copy of it while decoding, left to the garbage collector), zeroed on close. `ScanActivity` and `Pairing.kt` name no network class.
5. `ScanActivity` is not exported and has no intent filter; the exported components stay two.
6. Decoder input is bounded: frames at most 1280 x 960 (no fallback to a larger size), text at most 802 printable ASCII characters,
   QR codes only; every decoder failure is "no code".
7. Web: the intent link carries the page origin only; the code is in no request, link or storage; an
   `#enroll=` landing never starts a passkey prompt.
8. Dependency verification stays strict; only the three ZXing entries are added.

## 6. Acceptance (matrix rows PPF1 to PPF12)

| Row | Criterion | Evidence |
|---|---|---|
| PPF1 | Intent link on every `#enroll=` landing, in a card outside the sign-in and enrollment cards; one builder | `remote_pairing_landing_contract` + bench cases run out of tree |
| PPF2 | Funnel line only on a Funnel landing; fixed text; sign-in hint kept | same |
| PPF3 | Landing hygiene: no storage, no request, no inline code, no prompt, fragment dropped | same |
| PPF4 | QR payload rules | `PairingTest` (JVM) |
| PPF5 | Typed address rules | `PairingTest` |
| PPF6 | Carry-over: one shot, 60 s, validated code only; never stored or logged | `PairingTest` + `android_pairing_scan_contract` |
| PPF7 | Unpaired-screen texts: three steps, command only as today's way | `PairingTest` |
| PPF8 | QR codes only; decoder failures are "no code"; frame geometry | `PairingTest` |
| PPF9 | Manifest: `CAMERA` once, optional camera feature, unexported filterless portrait `ScanActivity` | `android_pairing_scan_contract` + migrated ATW2 |
| PPF10 | Scan hygiene: camera2 only, preview template only, released on pause, no storage, log or network, run-time request only in `ScanActivity` | `android_pairing_scan_contract` |
| PPF11 | ZXing pinned and verified (exact version, three checksums) | `android_pairing_scan_contract` + migrated ATW2 |
| PPF12 | Docs, ADR amendment, matrix, walkthrough | both new modules |
