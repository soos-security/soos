# Walkthrough 475 — Android scan screen: a steady viewfinder over the preview

- **Date**: 2026-12-23
- **Issue**: GitHub #899 (follow-up of PR #903; the issue stays open for the desktop "Pair a phone" action) — **Branch**: `feat/scan-viewfinder-frame`
- **ADR**: 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install", amendment 2026-12-23 "a viewfinder on the scan screen, and the pairing line cap"
- **Matrix criteria**: PPF13 (owner hardware check, now done), PPF14 (new)

## 1. Problem

The owner ran the pairing scan of #903 on a real phone on 2026-12-23 (OnePlus Open CPH2551, a
foldable, Android API 37): the preview was correct, the QR code printed by `soos-remote phone` was
read quickly, **Pair with <host>?** was shown and pairing completed. That closes the hardware check
PPF13. His feedback: the scan screen lacks a frame showing where to put the QR code.

## 2. Design

- **Geometry, pure** (`Pairing.kt`): `ScanGeometry.viewfinder(viewWidth, viewHeight)` returns a
  `Viewfinder(left, top, side, radius, hintCentre)`: a square of two thirds of the shorter side,
  centred (the preview is a centre crop, so the square sits on the middle of the camera frame),
  corners of `side / 16`, and the vertical centre of the band below it for the hint line. Views
  that are empty, under 2 px on a side or over 16,384 px give `null` (nothing drawn).
  `hintSize(preferred, measured, viewWidth, band)` fits the hint text to 90 % of the width and
  60 % of the band below the square, or 0 (not drawn).
- **Drawing, thin** (`ScanActivity.kt`): a private `ViewfinderView` lies over the `TextureView` in
  one `FrameLayout` of the same size. `onDraw` dims the outside with one even-odd path (full view
  minus the rounded square), strokes the rounded square in white (3 dp), and draws
  `PairingText.SCAN_PROMPT` ("Point the camera at the pairing QR code", shortened from the old
  sentence) centred in the band. No allocation in `onDraw`, no animation, no timer; it takes no
  touch and never reads a camera pixel. The text line above the preview now reads **Scan the QR
  code** and still turns into "This is not a soos pairing code" on a wrong code.
- **Rotation and foldables**: the screen is declared portrait, but Android 16 and later ignore
  that on large screens such as the inner screen of a foldable, so the preview can be landscape or
  near-square there. Every draw recomputes the square from the current view size, and a resize
  (fold, unfold, split screen) lays the view out again and redraws it; the square is centred on
  the preview whatever its shape, with the hint below it.
- **Decoding unchanged**: `onFrame`, `QrFrame.copyLuma` and `QrFrame.decode` never name the
  viewfinder; the decoder still reads the whole luma frame in both polarities, so a code outside
  the square is read too.
- **Size cap**: the three pairing sources grew from 591 to 698 lines; the owner raised
  `MAX_PAIRING_KOTLIN_LINES` from 600 to 800 on 2026-12-23 (nothing else in that test changed; its
  doc comment still says "under 600", not authorized to change).

## 3. Tests

- `PairingTest` (JVM, written first): `viewfinderIsACentredSquareOfTwoThirdsOfTheShorterSide`
  (portrait, landscape, the foldable's inner screen both ways, exact boxes, degenerate and absurd
  sizes), `hintSizeFitsTheWidthAndTheBandBelowTheSquare`, `scanHintIsOneShortLine`.
- `android_pairing_scan_contract::test_ppf14_scan_screen_draws_a_steady_viewfinder_and_decodes_the_whole_frame`:
  the overlay shares the preview's frame layout, draws through `ScanGeometry`, uses no animation or
  redraw loop; the frame path and the decoder never name the viewfinder and still decode the full
  frame in both polarities; the documents (PPF13 done, PPF14, the amendment, this walkthrough).
- Migrated (owner-authorized): `android_twa_contract::test_atw2_kotlin_sources_are_four_small_files`,
  cap 600 → 800.

## 4. Not done

Hiding **Open in the soos app** on the page opened inside the app stays a follow-up: it needs
`document.referrer`, which `test_ppf3_landing_stores_and_sends_nothing` forbids in the landing
functions, and its behaviour under the owner's Trusted Web Activity provider (Brave) cannot be
checked here without a device. Not verified on a device either: the viewfinder itself (no device
run by the agent); the owner sees it with the next APK.
