# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `fix/lock-eyes-refused-red`
- **Base (merge-base)**: `a5d6e321`
- **Reviewed-Diff-Fingerprint**: `3f7fe7d327e566d71b339f49b852e715819e6e72082b97ad1d20f1c8b74dec34`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/510_lock_eyes_refused_red.md`, `Docs/LOCKSCREEN_WIDGET.md`, `packaging/quickshell/SoosLockEyes/LockEyesFeed.qml`, `packaging/quickshell/SoosLockEyes/core/eyes.mjs`, `packaging/quickshell/SoosLockEyes/core/moods.mjs`, `packaging/quickshell/SoosLockEyes/core/palette.mjs`, `tests/lock-eyes/fixed_bar.test.mjs`

## 1. Executive Summary

Second review of GitHub #1049, of the amended commit `1a745f95`. The first one requested changes: with the double-blink
intent gesture the refusal of a seen face was always lost, and there were three minor findings. All four are fixed and
were checked again by simulation. No blocking finding remains.

Checks run: `scripts/lock_eyes_tests.sh` (166 passed, 0 failed), `scripts/lock_eyes_hover_check.sh` (7 passed,
offscreen), `scripts/lock_eyes_qml_check.sh` (ready, offscreen), `scripts/candid_review.sh` (passed), and simulations of
the core. The daemon and `soos-lockstatus` were read, not run. Not run: cargo (excluded for this review).

## 2. Test Changes (mechanical listing from step 3, with justification per change)

`tests/lock-eyes/fixed_bar.test.mjs`: five `LEB7` tests and one helper added. Against `origin/main` no line of any test
file is removed or changed. Between the two versions of this unmerged change, one `LEB7` expectation was reversed (the
face bit going back to false during a scan): the daemon never takes the bit back within a scan, so the new expectation
is the right one. No new `#[ignore]`, disabled `cfg`, `should_panic` or tolerance.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Plain scan with a face, then the end without the bit, as the daemon sends it: refusal shown. PASS
- Intent scan (`awaiting_intent` throughout) with a face: refusal shown; without one: nothing. PASS
- A face, then 60 s of `scanning` without one, then the end: nothing. PASS
- After deep sleep, with the feed applied one property at a time: no face before, then an empty refusal: nothing; no
  signal at all: refusal as before; a scan with a face: scan look as before. PASS
- The scan cooldown still counts only faces seen in `scanning`. PASS
- `CLASSIC` and the painting without a palette are identical to the version before #1045 (6,412 paints, zero
  difference), so the other lockers do not change. PASS
- Known limit: a face first seen in about the last second of a scan can be missed (400 ms reveal delay, 500 ms poll).

### PAM Concurrency & Deadlines

- `crates/` is untouched. PASS

### Panic Safety & Fail-Closed

- Only a flag and a colour choice are added; the module has no influence on authentication. PASS

### Test Integrity & Anti-Weakening

- The new tests cover the intent sequence, the replaced scan and a light bar, which the first version missed. PASS

### Memory, Bounds & Secrets

- One boolean per controller; the choice of the red is a loop of three. A refusal look tells a person at the locked
  screen that a face was seen, which the scan look of #840 already shows. PASS
- Contrast: Breeze Light and the light Qt default now get `#C4122F`; Breeze Dark, Adwaita Light, black and white get
  `#FF4D5E`. On a mid grey bar no red reaches 3:1 and the calm colour stays, as section 14.7 of the page says. PASS
- Flash: the LEB4 test paints the refusal with the soos and four desktop palettes and finds no red flash. PASS

### Supply Chain & Automation

- No script, dependency or workflow change. PASS

### English-Only Policy

- PASS

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `packaging/quickshell/SoosLockEyes/LockEyesFeed.qml:51`: the comment says "for the first line"; the
  rule applies whenever there was no face bit before, for example after the daemon was away.

## 5. Final Verdict

**VERDICT: APPROVED**
