# Walkthrough 469 — Phone app pairing works on the first try (web and Android parts)

- **Date**: 2026-12-22
- **Issue**: GitHub #899 (stays open for the desktop "Pair a phone" action) — **Branch**: `feat/phone-pairing-first-try`
- **Spec**: `AI/architect_spec_phone_pairing_first_try.md` — **Doc**: `Docs/REMOTE_COMPANION.md` §2o
- **ADR**: 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install", amendment of 2026-12-22
  "the app scans the pairing QR code"
- **Matrix criteria**: PPF1–PPF12 (new), PPF13 (owner hardware check, pending)

## 1. Problem

The owner reinstalled the Android app and could not pair it without a USB cable and `adb`. Two causes:

- The app's unpaired screen was one line of text ("Scan the QR code shown by soos-remote phone on your PC") with no
  button and no other way in.
- The page showed "Open in the soos app" only inside the enrollment card, and that card exists only on a page served
  over the tailnet. The phone had reached the PC over Funnel (its name lookup went around Tailscale DNS), so the page
  showed the sign-in screen and no link.

## 2. Owner decisions (2026-12-22)

The app scans the QR code itself: `android.permission.CAMERA` (tenth permission, asked only at the Scan tap) and the
pure-Java `com.google.zxing:core` are approved; framework camera2 only, no Play Services, ML Kit or CameraX. The
unpaired screen also takes a typed PC address. The page offers "Open in the soos app" on every `#enroll=` landing.
Every owner step is to move to the desktop app later, so texts name the action first and the command as today's way;
`crates/gui` is not touched. Four test migrations in `android_twa_contract.rs` are authorized and nothing else.

## 3. Design

**Web** (`index.html`, `app.js`). The single `a.open-in-app` moved out of the enrollment card into a new card,
`section.pairing` (a class and no id: RMC-S50 and RMO-S12 pin the page's id set). `readEnrollLanding` still builds the
link with the one `intent://` builder (page origin and APK fallback, never the code) and now shows that card on every
landing. `resume` calls the new `showPairingMode(state.mode)`: on a landing whose auth state says `funnel`, the card
also shows one fixed line ("This page reached the PC over the internet … The soos app can be paired right now with the
link below."). The sign-in hint "Connect Tailscale on this phone, then scan again" is unchanged. Nothing is stored, no
request is added, the fragment is still dropped, and a landing still never starts the passkey prompt.

**Android, pure rules** (`Pairing.kt`, JVM-tested). `PairingInput.fromQr` accepts exactly the enrollment URL, a bare
origin and a `soos://pair?origin=` link, every origin through the existing `OriginPolicy`; `fromTyped` accepts a host or
an https origin and never upgrades `http://`. `PendingEnroll` holds a scanned code in process memory for one take
within 60 s. `PairingText` holds every text. `QrFrame` copies the luma plane and decodes it with ZXing's `QRCodeReader`
(QR codes only, dark on light and light on dark; every decoder failure is "no code"). `ScanGeometry` picks a frame
size within 1280 x 960 or none, and computes the preview crop. `ScanHandOff` carries the scanned text from the scan
screen to the pairing screen in process memory.

**Android, screens.** `PairingScreen.kt` builds the unpaired screen inside `LinkActivity`: three numbered steps, the
**Scan the QR code** button, one message line, the address field and **Continue**. `ScanActivity.kt` is the scan screen:
not exported, portrait, started for a result. It asks for the camera when it is not granted (a refusal ends it with
`RESULT_DENIED` and the unpaired screen explains and keeps the address field), opens the back camera with one repeating
preview request to a `TextureView` and a `YUV_420_888` reader, and ends with a bare `RESULT_OK` only for a text
`fromQr` accepts. All camera state lives on one handler thread; the camera follows the foreground (`onPause` closes it), a
camera that opens late is closed at once, and the frame buffer is zeroed on close. `LinkActivity` parses the returned
text again, shows **Pair with <host>?**, and on **Pair** stores the origin and puts the code into `PendingEnroll`;
`Launcher` appends `PendingEnroll.take(...)` to the validated stored origin, once.

**Dependency.** ZXing core 3.5.4, pinned in the catalog, three verified artifacts (jar, pom, parent pom), SHA-256
compared with Maven Central. Version 3.6.0 is three days old (2026-12-19). By analogy with the seven-day wait the
repository applies to its automated GitHub Actions and npm updates (Gradle dependencies have no automated update),
it is a later bump, tracked by hand. The brief asked for the latest stable release: this is the one deviation.

## 4. Auditor constraints (Phase 3) and how they are met

1. The origin is written only by the Pair tap, after the host was shown (one `.origin = ` in the app, PPF7).
2. Scan results and typed text reach nothing without `OriginPolicy`; the scan result is parsed twice (PPF6).
3. The code is never in `Store`, a bundle, an intent extra, a log or a notification; inside the app it stays in
   process memory and it leaves the app once, as the fragment of the address the browser opens (PPF6).
4. No frame leaves memory: preview template only, no file, bitmap, log or network class in the three files (PPF10).
5. `ScanActivity` is not exported and has no filter; the exported components stay two (PPF9, ATW2).
6. Decoder input is bounded and QR-only; decoder exceptions are "no code" (PPF8, PPF10).
7. The carry-over was judged safe and kept: a hostile QR code needs the user's confirmation of the host, and a code
   the PC did not issue is refused there, exactly as when the same QR code is scanned with the camera app.

## 5. Tests

- **JVM** `PairingTest` (16 tests): payload rules with about forty hostile inputs, typed address rules, the code
  pattern, `PendingEnroll` (once, 60 s, validated), the texts, frame size and crop, a real QR frame encoded by ZXing's
  writer and decoded by `QrFrame` (alone and inside a 640 x 480 frame, dark on light and light on dark), another
  barcode format, noise, bad sizes, the luma copy with a row stride, the scan hand-off.
- **Rust invariants** `android_pairing_scan_contract` (PPF6, PPF7, PPF9–PPF12) and `remote_pairing_landing_contract`
  (PPF1–PPF3, PPF12), 10 tests. Red first: 8 of them and the three tests that follow the migrated constants failed
  before the shell, manifest, page and documents changed (the other two only needed the scan screen draft and the
  catalog pin, which already existed).
- **Authorized migrations** in `android_twa_contract.rs`: `PERMISSIONS` 9 → 10, `LIBRARIES` 3 → 4, the pairing
  Kotlin group (three files, under 600 lines), one more unexported filterless activity.
- **Android build** `scripts/android_build.sh verify`: unit tests, lint (0 errors) and the unsigned release APK with
  strict dependency verification.
- **Browser evidence, out of tree.** RPW-S3 pins the bench's spec list and the existing spec files are not edited, so
  six cases ran as a throw-away spec in a copy of the bench, in the pinned Playwright container (`--network none`):
  the Funnel landing shows the link with the exact address, the Funnel line and the hint, starts no passkey ceremony,
  sends no request with the code and stores nothing; the tailnet landing shows exactly one link and no Funnel line; a
  signed-in Funnel landing shows both; without a landing the card stays hidden; a malformed fragment still offers the
  link and fills nothing; the Funnel line follows the mode of the latest auth state. 6 cases x 3 engines green. The
  existing `pairing`, `signin` and `degradation` specs are green on Chromium and Firefox; on the local WebKit build one
  `pairing` case fails, and two fail identically against `origin/main`'s assets (local environment, as in walkthrough
  464). CI's browser job is the reference.

## 6. Candid review, first round (CHANGES_REQUESTED) and what changed

The independent reviewer found one major defect and several minor ones. All were fixed before the push except
the missing in-tree browser case, which needs the owner's authorization (section 8).

- **Major: light-on-dark QR codes were not read.** `soos-remote phone` draws the code with the terminal's own
  colours, so a light terminal shows it inverted, and ZXing's `QRCodeReader` does not try that by itself. The scan
  screen would have waited forever. `QrFrame.decode` now tries both polarities; a JVM test decodes an inverted
  frame.
- The scanned text no longer travels as an activity-result extra (which crosses the system server): it goes
  through `ScanHandOff`, so the claim "in process memory" is true.
- `ScanGeometry.pick` no longer falls back to a size above the cap.
- The camera permission is asked whenever the screen comes to the front without it (once per screen), so a
  screen restored after Android took a one-time grant back asks again instead of showing a black preview; an
  interrupted request is not treated as a refusal.
- A late callback of a replaced camera or session no longer ends a fresh one.
- Wording: the seven-day wait is cited by analogy (it covers GitHub Actions and npm, not Gradle).

**Edits to this change's own new tests after the red commit** (none of them is a test that exists on `main`):
the page card lost its id (`section.pairing`, class only, with an added "no id" assertion) because RMC-S50 and
RMO-S12 pin the page's id set; the row prefix PFT became PPF (PFT was taken); rustfmt; and, with the review fixes,
the hand-off replaced the result extra in PPF6, `pick` returns no size above the cap (the JVM expectation changed
from "the smallest" to "none"), and assertions for both polarities and the permission flow were added.

**Second round (APPROVED, minors fixed anyway, third round on the final tree).** A double tap on Scan opened two
scan screens, and the second, empty result replaced the confirmation with "This is not a soos pairing code": the
pairing screen now starts one scan screen at a time. The permission is no longer asked on a finishing screen, and
an interrupted request is retried once, then counts as a refusal. Wording: the 60 seconds run from the Pair tap
(the scan hand-off and the pending target live as long as their screens); a frame is a luma array plus the
inverted copy ZXing makes while decoding.

**Third round (APPROVED), then a rebase on #902.** Three suggestions were applied with the rebase: a scan result
whose text is gone (the app was restarted in between) now shows the plain unpaired screen instead of "This is not
a soos pairing code"; the spec says an interrupted permission request is asked once more; matrix row PPF10 cites
the test that pins "one scan screen at a time". A fourth round covers the rebased tree.

## 7. What the owner sees

- App installed, not paired: three steps, **Scan the QR code**, and "Or type the address of your PC". Scan, allow the
  camera, check the name, **Pair**: over the tailnet the page opens with the code filled in; over Funnel it shows the
  sign-in screen with the Funnel line.
- Camera refused: a message says so; type `pc-name.tailnet-name.ts.net`, **Continue**, **Pair**.
- Phone camera app, page over Funnel: the sign-in screen now also shows the card with **Open in the soos app**.

## 8. Still open

- PPF13, the owner's hardware check: the scan screen could not be run on a device here (no emulator, and the
  connected phone must not be used). The preview transform is the untested part; decoding does not depend on it.
- Android 16 ignores the portrait lock on large screens (tablets, unfolded foldables): the preview can then look
  rotated; scanning still works.
- Inside the app, the page opened after **Pair** is an `#enroll=` landing, so it also shows "Open in the soos app"
  (the link only reopens the pairing screen). Hiding it needs `document.referrer`, not verifiable without a device.
- No browser case in the tree shows the link and the Funnel line on the Funnel sign-in screen: RPW-S3 pins the
  bench's spec list and the existing specs are not edited. Adding one to `pairing.spec.mjs` needs the owner's
  authorization; the six cases of section 5 are ready.
- `test_pxa2_manifest_permissions_are_exactly_the_allowlist` keeps its message "the nine permissions" (the edit was
  not authorized).
- The desktop "Pair a phone" action belongs to the GUI rework; #899 stays open for it. Bump ZXing to 3.6.0 after
  2026-12-26.
