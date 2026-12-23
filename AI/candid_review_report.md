# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `feat/scan-viewfinder-frame`
- **Base (merge-base)**: `28bb6740`
- **Reviewed-Diff-Fingerprint**: `d441c8f14a22660d2a9add89c85bba7b2c2d66abc0ba606c023e811f122864f0`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/475_scan_viewfinder_frame.md` (new), `Docs/REMOTE_COMPANION.md`, `android/app/src/main/java/org/soos/remote/Pairing.kt`, `android/app/src/main/java/org/soos/remote/ScanActivity.kt`, `android/app/src/test/java/org/soos/remote/PairingTest.kt`, `tests/invariants/src/android_pairing_scan_contract.rs`, `tests/invariants/src/android_twa_contract.rs`

## 1. Executive Summary

The change adds a static viewfinder overlay (`ViewfinderView`) over the camera preview of the
Android pairing scan screen, with pure, JVM-tested geometry (`ScanGeometry.viewfinder`,
`ScanGeometry.hintSize`), shortens `PairingText.SCAN_PROMPT`, records the owner's PPF13 hardware
check, adds matrix row PPF14 and invariant PPF14, and raises the pairing Kotlin line cap from
600 to 800 under an owner decision recorded in the ADR amendment. No Rust production code, no
PAM, daemon, IPC, permission, manifest or dependency change. The decoder path (`onFrame`,
`QrFrame.copyLuma`, `QrFrame.decode`) is untouched. No defect blocking merge was found.

## 2. Test Changes

Mechanical listing from the frozen patch:
- Removed/changed assertion lines (`^-.*assert|#[test]`): none in test code (only the ADR line,
  which is the same paragraph extended with the new amendment; the prior text is unchanged).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance/epsilon): none.
- Inline test modules touched: none.
- Test files touched:
  - `tests/invariants/src/android_twa_contract.rs`: `MAX_PAIRING_KOTLIN_LINES` 600 → 800. This
    loosens a size bound. It is justified by the ADR amendment 2026-12-23 item (c), recorded as
    an owner-authorized migration, limited to the constant (the file list and every other
    assertion unchanged; the stale "under 600 lines" doc comment at line 828 left as-is,
    explicitly noted as not authorized to change). Actual total: 698 lines (215 + 71 + 412).
  - `tests/invariants/src/android_pairing_scan_contract.rs`: additive only (new PPF14 test and two
    constants; one module doc line extended).
  - `android/app/src/test/java/org/soos/remote/PairingTest.kt`: additive only (three new tests).
    The existing `stepsAreNumberedAndNameTheCommandOnlyAsTodaysWay` still covers the shortened
    `SCAN_PROMPT` (printable ASCII, non-blank, no `soos-remote` mention).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Geometry: checked by hand the JVM expectations: 1080x1880 → side 720, left 180, top 580,
  radius 45, hint centre 580+720+(1880−1300)/2 = 1590; 1880x1080 → (580, 180, 720, 45, 990).
  `hintSize(48, 1800, 1000, 400)` = min(48, 24, 240) = 24; `(48, 600, 2000, 50)` = 30. NaN
  `preferred` returns 0 via `!(preferred > 0f)`. PASS.
- Degenerate views: `1 x 100` gives side 0 → null; 16,385+ → null; negatives → null; Int overflow
  impossible (≤ 16,384 × 2). In landscape the band below the square is `height − bottom` ≥ 1/6 of
  the height, so the hint shrinks rather than overflows; `size < 1f` skips drawing. PASS.
- Status line now shows `PairingText.SCAN` ("Scan the QR code"); the wrong-code path still sets
  `NOT_PAIRING_CODE` (unchanged code). `SCAN_PROMPT` is now only the overlay text and
  `contentDescription`. PASS.
- Layout: `FrameLayout` holding `TextureView` and overlay with MATCH_PARENT, replacing the
  `TextureView` in the same weighted slot, so the preview transform (computed from the
  `TextureView` size) is unaffected. The overlay is a plain non-clickable `View`, so it takes no
  touch and the Cancel button is outside it. PASS.
- Scope matches the owner feedback recorded in PPF13/PPF14; no scope creep (no new file,
  activity, permission or dependency). PASS.

### PAM Concurrency & Deadlines
- No PAM, daemon or Rust production change. N/A, PASS.

### Panic Safety & Fail-Closed
- Kotlin `onDraw`: null-safe early return; no `!!` in production code (only in the JVM test).
  No authorization path touched. PASS.

### Test Integrity & Anti-Weakening
- The only loosened bound (line cap) is owner-authorized and documented in the ADR, matrix PPF10
  and walkthrough. New PPF14 invariant would fail against a plausible wrong implementation
  (overlay not in the same `FrameLayout`, an animation/invalidate loop, the decoder cropped to
  the viewfinder, a missing bound on view size). Ran
  `cargo test -p soos-invariants --lib -- android_ ppf`: 80 passed, 4 failed, all four in
  `setup_deps_contract` SDP* (pre-existing NixOS host limitation, no `/usr/bin/bash`), PPF14 and
  ATW2 green. JVM tests were not run here (Gradle not run); verified by hand above. PASS.

### Memory, Bounds & Secrets
- `onDraw` reuses `Path`/`RectF`/`Paint`; no per-frame allocation beyond the `Viewfinder` data
  object, bounded. The overlay never reads camera pixels; no frame, code or log added. PASS.

### Supply Chain & Automation
- No `Cargo.*`, Gradle catalog, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
- All added code, comments, docs, walkthrough and texts are English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/android_twa_contract.rs:828` — the doc comment of
  `test_atw2_kotlin_sources_are_four_small_files` still says "under 600 lines" while the bound is
  800. Already acknowledged in the ADR as not authorized; update it in a later owner-approved
  pass.
- **[SUGGESTION]** `android/app/src/main/java/org/soos/remote/ScanActivity.kt` (`ViewfinderView`) —
  setting `importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO` or keeping the
  `contentDescription` is a UX choice; current behaviour (announces the hint) is acceptable.

## 5. Final Verdict

**VERDICT: APPROVED**
