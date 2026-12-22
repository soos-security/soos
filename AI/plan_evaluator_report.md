# Plan Evaluation Report
- **Date**: 2026-12-22
- **Issue**: GitHub #899 — feat(android): make phone app pairing work on the first try (GitHub-only, no backlog id; web and Android parts)
- **Branch**: `feat/phone-pairing-first-try`
- **Base commit**: `0ee19f87` (the branch was later rebased on `5e4c09bd`)
- **Spec**: `AI/architect_spec_phone_pairing_first_try.md` (owner decisions OD-1..OD-5 of 2026-12-22 are binding and are not re-debated here)
- **Evaluator**: written by the delivering agent, not by a separate one. The independent evaluator
  sub-agent was stopped by the session coordinator (usage limit) before it wrote anything, so this
  report has no second pair of eyes; the candid review (Phase 5) is the independent check.

## 1. Coverage Matrix
| Acceptance line (issue #899 and owner decisions) | Spec element | Status |
|---|---|---|
| A fresh install pairs with only the phone camera and one tap, over Funnel or over the tailnet | §4 Web (card on every landing), §4 Scan screen, PPF1, PPF4, PPF9, PPF10 | Covered statically and by JVM tests; no committed browser test (F5) |
| "Browser test plus a JVM test of the unpaired-screen text" | PPF7 (`PairingTest`), PPF1–PPF3 (Rust static) | JVM part covered; browser part run out of tree only (F5) |
| Passkey registration stays refused on the Funnel path (existing tests unchanged) | §1 "No server change" | Covered: no file under `crates/remote/src` changes |
| Docs updated (pairing section) | PPF12 | Covered |
| OD-1 app scans, `CAMERA` on tap, ZXing core, camera2 only, QR still works in the camera app | §2, §3 `QrFrame`, §4 Scan screen | Covered; lint needs the feature tags (F2) |
| OD-2 typed address through `OriginPolicy` | §3 `PairingInput.fromTyped` | Covered |
| OD-3 link on every `#enroll=` landing; no automatic prompt | §4 Web | Covered; the link also shows inside the app after the carry-over (F4) |
| OD-4 GUI untouched; command named as today's way | §3 `PairingText` | Covered |
| OD-5 four migrations, nothing else | §2 | Covered; one stale assertion message stays (F6) |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `OriginPolicy` accepts at most 261 characters; a link at most 19 + 783 | `LinkActivity.kt` `MAX_INPUT = MAX_HOST + 8`, `MAX_LINK = 3 * MAX_INPUT`, `LINK` | 261; 802 | Yes (`MAX_TYPED`, `MAX_QR`) |
| Web code pattern `[0-9A-Za-z-]{1,16}` | `app.js` `ENROLL_FRAGMENT_PATTERN` | `/^#enroll=[0-9A-Za-z-]{1,16}$/` | Yes |
| QR printed by the PC | `crates/remote/src/phone.rs` | `https://<rp_id>/#enroll=<XXXXX-XXXXX>` | Yes |
| Shell Kotlin lines stay under 400 | `wc -l` of the four shell files | 345 before the change | Room for about 50 lines; the unpaired views go to the new group |
| `getLaunchingUrl` is read once per launch | `javap` of `LauncherActivity` 2.6.2 | one call site, in `launchTwa()` | Yes |
| Start-up branch pinned by RAP-S5 | `remote_auto_sign_in_contract.rs` | `if(readEnrollLanding()){tourOffered=true;autoSignInOnLanding=false;}` | Kept as is |
| One `intent://` text in `app.js` | `test_atw3_app_js_pairing_constants` | count must be 1 | Kept: one element, one builder |
| Bench locators | `tests/browser/specs/pairing.spec.mjs` | `getByRole("link", { name })`, `getByText(hint)` in strict mode | One link element and a Funnel line that does not contain the hint |
| ZXing core has no runtime dependency | `core-3.5.4.pom` | JUnit, test scope only | Yes |
| ZXing 3.6.0 release date | Maven Central listing | 2026-12-19 23:50 | Three days old; by analogy with the 7-day wait of `.github/dependabot.yml` (GitHub Actions and npm only): 3.5.4 pinned |

## 3. Pillar Analysis
### Pillar 1 — Architecture and threat model
- Failure scenario: a hostile QR code names the user's own PC with an attacker's code. The app
  shows the real host, the user taps Pair, the page opens with that code pre-filled. Result: the
  PC refuses a code it did not issue; the same QR code scanned with the camera app does exactly
  this today. PASS.
- Failure scenario: another app starts the exported `Launcher` between the Pair tap and the app's
  own start. Result: the app itself opens the validated origin with the code; the caller receives
  nothing. PASS.
- Failure scenario: another app forges a scan result. Result: only the activity started for the
  result can answer, `ScanActivity` is not exported, and the text is parsed again and confirmed by
  the user. PASS.
### Pillar 2 — Deadlines and concurrency
- No PAM or daemon code changes. Camera: a camera that opens after the screen left the front must
  be closed (the spec confines camera state to one thread that ends only when no open is pending).
  FINDING F1 (minor): the frame must go back to the camera before it is decoded.
### Pillar 3 — Panic safety and fail-closed
- Failure scenario: ZXing throws an unchecked exception on a damaged code. Result: `QrFrame.decode`
  catches `ReaderException` and `RuntimeException` and returns "no code". PASS.
- Failure scenario: the camera permission is revoked while the screen is open. Result: Android
  ends the process; a `SecurityException` at open is a camera failure. PASS.
### Pillar 4 — Dependencies
- One new library, pure Java, no transitive runtime dependency, exact pin, three checksums.
  FINDING F3 (minor, decision recorded): 3.5.4 instead of the three-day-old 3.6.0.
### Pillar 5 — Data confidentiality
- Failure scenario: the enrollment code is written to disk through a saved-state bundle. Result:
  the spec keeps the pending target through `onRetainNonConfigurationInstance` only and forbids
  `onSaveInstanceState`. PASS.
- Failure scenario: a frame is kept. Result: one luma array, overwritten per frame, zeroed on
  close; preview template only. PASS.
### Pillar 6 — Test integrity
- Only the four authorized migrations change `android_twa_contract.rs`. FINDING F6 (minor).
- Power of the new tests: `PairingTest` refuses about forty hostile payloads and decodes a real QR
  frame produced by ZXing's own writer; a parser that accepted any `https` host, a code of 17
  characters or a bare host would fail it. The static web tests compare whole squashed functions,
  so a link placed back in the enrollment card or a second builder fails them. FINDING F5.

## 4. Findings
- **[MINOR] F1** The frame reader has two buffers; decoding while one is held can stall the preview.
  Required change: copy the luma plane, close the image, then decode. Applied in the spec's
  implementation (`ScanActivity.onFrame`) and pinned by PPF10.
- **[MINOR] F2** Android lint reports a camera permission without an optional
  `<uses-feature>` as an error. Required change: declare `android.hardware.camera` and
  `android.hardware.camera.autofocus` with `required="false"`. No existing test forbids the tag.
- **[MINOR] F3** "Latest stable" ZXing is 3.6.0, published three days ago. The repository waits
  seven days for its automated updates (GitHub Actions, npm); the same caution is applied here. Decision: pin 3.5.4, state it in the ADR, bump later.
- **[MINOR] F4** After the carry-over the page is an `#enroll=` landing inside the app, so it also
  shows "Open in the soos app". Harmless (the link reopens the pairing screen) but odd. Hiding it
  needs a signal that cannot be verified without a device (`document.referrer`); left as a
  follow-up and stated in the walkthrough.
- **[MINOR] F5** No committed browser test: RPW-S3 pins the bench's spec list and titles and the
  existing spec files are not edited. The behaviour is covered by static tests and by extra bench
  cases run out of tree, as for #893.
- **[MINOR] F6** `test_pxa2_manifest_permissions_are_exactly_the_allowlist` keeps its assertion
  message "the nine permissions" (it compares against the shared `PERMISSIONS`, now ten). The
  message is not one of the four authorized edits; it is reported to the owner, not changed.
- **[MINOR] F7** The scan screen cannot be run on a device here (no emulator; the connected phone
  must not be used). The decoding path is JVM-tested end to end; the preview is locked to portrait
  with a tested crop so the untested part is small. The owner's first scan is the hardware check.
- **[MAJOR, fixed in the spec] F8** The first version of the spec gave the new card an id
  (`section#pairing`). `remote_brand_contract::test_rmc_s50_ui_contract_ids_labels_and_attributes_are_kept`
  and `remote_motion_contract::test_rmo_s12_csp_assets_ids_and_labels_unchanged` pin the exact id set
  of the page, and they are not among the authorized migrations. This evaluation missed it; the
  first full run of the invariants found it. Required change, applied: the card has a class and no
  id (`section.pairing`, selected with `querySelector`, like the ring and intruder cards).
- **[MINOR, fixed] F9** The matrix prefix `PFT` was already used by three PAM rows. The rows of this
  change are `PPF1`–`PPF13`.

## 5. Verdict
First pass: no critical or major finding seen; F1 and F2 applied before the tests were frozen.
Re-evaluation after the first full invariant run: F8 (major) was real and is fixed in the spec, the
page and the new tests; RMC-S50 and RMO-S12 pass unchanged. No open critical or major finding.

VALIDATION_VERDICT: APPROVED
