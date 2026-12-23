# Candid Review Report

- **Date**: 2026-12-23 (fourth round, after the rebase on `c0a90f74`, PR #902; round 1,
  fingerprint `ddb4453c…7265`, ended in CHANGES_REQUESTED; rounds 2 and 3, fingerprints
  `7e7fca3c…29de` and `dc2f9c29…0929`, were APPROVED)
- **Target Branch**: `feat/phone-pairing-first-try`
- **Base (merge-base)**: `c0a90f74`
- **Reviewed-Diff-Fingerprint**: `db3e6646cf04185ac2228030f44fda1d25d1bc4cab3fe9e952a9e079f3cc629e`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_phone_pairing_first_try.md` (new),
  `AI/walkthroughs/469_phone_pairing_first_try.md` (new), `Docs/REMOTE_COMPANION.md`,
  `android/app/build.gradle.kts`, `android/app/src/main/AndroidManifest.xml`,
  `android/app/src/main/java/org/soos/remote/{Launcher,LinkActivity}.kt`,
  `android/app/src/main/java/org/soos/remote/{Pairing,PairingScreen,ScanActivity}.kt` (new),
  `android/app/src/test/java/org/soos/remote/PairingTest.kt` (new),
  `android/gradle/libs.versions.toml`, `android/gradle/verification-metadata.xml`,
  `crates/remote/assets/app.js`, `crates/remote/assets/index.html`, `scripts/android_build.sh`,
  `tests/invariants/src/android_pairing_scan_contract.rs` (new),
  `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/remote_pairing_landing_contract.rs` (new)

No cargo, Gradle or nix build or test was run for this review (shared build lock). The review is
a reading of the frozen patch, of the code it lands in and of what PR #902 changed on `main`.
The library checks and JVM shell runs of rounds 1 and 2 still apply: `Pairing.kt` and
`PairingTest.kt` have the blob ids reviewed then.

What this round covers:

- The rebase. The rebased commit `1225b3f5` differs from the pre-rebase head `bc10ceca` only in
  `AI/DECISIONS.md` and `AI/VERIFICATION_MATRIX.md`, by the lines of #902. Its code and test
  files have the blob ids of round 3.
- Five uncommitted edits on top: `LinkActivity.kt` (one branch), the matching needle of the PPF7
  contract, one spec sentence, matrix row PPF10, one walkthrough paragraph.

## 1. Executive Summary

The change implements the owner decisions of 2026-12-22 for GitHub #899: an in-app QR scan
(camera2, ZXing core 3.5.4, both polarities), a typed PC address, a one-shot in-memory
carry-over of the scanned enrollment code, and the "Open in the soos app" card on every
`#enroll=` landing with a fixed line over Funnel.

The rebase on #902 is clean. #902 touched the proximity sources, their two JVM tests,
`android_tap_unlock_contract.rs`, two proximity documents and the registers; none of these files
is changed by this branch except the two registers, which keep both sides. I found no bad
interaction between the two changes.

The three suggestions of round 3 are applied as described. No CRITICAL or MAJOR finding. One
MINOR finding is carried over and needs the owner (no in-tree browser case for the Funnel
landing). It does not block the push.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Against the new `main` the listing is the same as before. The mechanical grep for removed check
lines has one hit, the ADR line of `AI/DECISIONS.md` (its text contains "assert"); the new line
is the old line plus this change's amendment as a suffix. The patch has 48 removed lines, the
same ones as in rounds 2 and 3. The only changes to tests that exist on `main` are the four
authorized migrations in `tests/invariants/src/android_twa_contract.rs` (59 insertions, 16
deletions, the blob of round 1):

| Change | Authorized | At least as strict |
|---|---|---|
| `PERMISSIONS` 9 to 10 (`android.permission.CAMERA`), two added assertions | migration 1 | yes |
| `LIBRARIES` 3 to 4 (`com.google.zxing:core`) | migration 2 | yes |
| `test_atw2_kotlin_sources_are_four_small_files`: group `PAIRING_KOTLIN_FILES`, three required files, under 600 lines; shell under 400 and proximity under 1,200 unchanged | migration 3 | yes |
| `test_atw2_manifest_components_are_the_shell_and_the_heartbeat`: `.ScanActivity`, not exported, no filter | migration 4 | yes |

This branch does not touch the tests #902 added or changed (`android_tap_unlock_contract.rs`,
`ProximityTapTest.kt`, `ProximityTest.kt`). No `#[ignore]`, `@Ignore`, `should_panic` or
tolerance was added.

Edit of this round to the change's own new tests (none exists on `main`): the PPF7 needle for
an empty scan result is now `resultCode == RESULT_OK -> unpaired(null)`. It follows the code
change below and pins it exactly.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Three Kotlin groups after #902, counted in the tree: shell 389 lines (cap under 400),
  proximity 1,173 (cap under 1,200), pairing 591 (cap under 600); 12 main sources, which is
  4 + 5 + 3. The migrated ATW2 test holds. PASS.
- Tests of #902 that could meet this change: PTA11 pins the test names of `ProximityTapTest.kt`
  and `ProximityTest.kt` only and does not walk the JVM test directory, so `PairingTest.kt` is
  not concerned. PTA12 reads the five proximity sources by name. PTA13 reads the tap unlock ADR
  entry and counts the rows PTA11 to PTA13. None walks every Kotlin main source. PASS.
- Contracts of this change that walk every Kotlin main source, read against the proximity files
  as #902 left them: no `.origin = `, `soos-remote`, `#enroll=`, `camera2`, `permission.CAMERA`,
  ZXing name, `PendingEnroll`, `ScanHandOff` or start of the scan screen in them. PASS.
- Registers: `AI/DECISIONS.md` holds item (14) of the tap unlock ADR once and this change's
  amendment once. `AI/VERIFICATION_MATRIX.md` holds rows PTA11 to PTA13 once each and rows PPF1
  to PPF13. PASS.
- `LinkActivity.kt:62`: a `RESULT_OK` whose text is gone now shows the plain unpaired screen. The
  scan screen sets `RESULT_OK` only for a text `fromQr` accepts and only one scan screen runs at
  a time, so this branch is reached only when the hand-off is empty (a process restart between
  the scan and its result). Nothing is stored. An invalid QR code is still answered on the scan
  screen with the fixed message. PASS.
- Everything else (parsers, polarity, hand-off, permission flow, size cap, camera lifecycle,
  launcher, web page, Playwright spec by reading): unchanged since the round that passed it.
  PASS.

### PAM Concurrency & Deadlines

Not applicable: no change under `crates/pam` or the daemon.

### Panic Safety & Fail-Closed

No new failure path in this round. PASS.

### Test Integrity & Anti-Weakening

- Section 2: only the four authorized migrations touch tests of `main`. PASS.
- The page behaviour on the Funnel sign-in screen has no in-tree browser case. FINDING 1
  (MINOR, carried over, owner decision).
- The author's local invariant run on the rebased tree covers the `android_` and `remote_`
  modules, and the green CI run is the one of the pre-rebase head. The reading above found no
  interaction with #902, but CI on the rebased head is the reference for the other modules.
  Note 2.

### Memory, Bounds & Secrets

Unchanged since round 3: the scanned text and the code stay in the process until the browser
opens the address; no frame above 1280 x 960; the app's luma array is zeroed on close. #902 does
not touch the pairing path. PASS.

### Supply Chain & Automation

Unchanged since round 1; #902 changed neither the catalog, the verification metadata, the
manifest nor `scripts/android_build.sh`. PASS.

### English-Only Policy

All added text is English. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `tests/browser/specs/pairing.spec.mjs` — carried over: no in-tree case shows the
   link and the Funnel line on the Funnel sign-in screen. It needs the owner's authorization and
   is listed in walkthrough 469 §8. Not blocking.
2. **[SUGGESTION]** Process: let CI finish on the rebased head before the merge, because the
   local invariant run covered only the `android_` and `remote_` modules.

## 5. Final Verdict

**VERDICT: APPROVED**
