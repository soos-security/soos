# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `feat/lock-eyes-fixed-bar`
- **Base (merge-base)**: `c4a28421`
- **Reviewed-Diff-Fingerprint**: `b0a72ec31b049d8d31cf8e499d6abc4661059156ef8d1fe3be26d987a6be9c25`
- **Audited Files**: `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_lock_eyes_mascot.md`, `AI/walkthroughs/508_lock_eyes_fixed_bar.md`, `Docs/LOCKSCREEN_WIDGET.md`, `packaging/quickshell/SoosLockDesigns/Eyes.qml`, `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml`, `packaging/quickshell/SoosLockEyes/core/brain.mjs`, `packaging/quickshell/SoosLockEyes/core/constants.mjs`, `packaging/quickshell/SoosLockEyes/core/gesture.mjs`, `packaging/quickshell/SoosLockEyes/core/giant.mjs`, `packaging/quickshell/SoosLockEyes/core/index.mjs`, `packaging/quickshell/SoosLockEyes/core/mascot.mjs`, `packaging/quickshell/SoosLockEyes/core/mascot_canvas.mjs`, `packaging/quickshell/SoosLockEyes/core/mascot_eyes.mjs`, `packaging/quickshell/SoosLockEyes/core/mascot_fast.mjs`, `packaging/quickshell/SoosLockEyes/core/mascot_plan.mjs`, `packaging/quickshell/SoosLockEyes/core/mascot_texture.mjs`, `packaging/quickshell/SoosLockEyes/core/mascot_walker.mjs`, `packaging/quickshell/SoosLockEyes/core/moods.mjs`, `packaging/quickshell/SoosLockEyes/core/padlock.mjs`, `packaging/quickshell/SoosLockEyes/core/painter.mjs`, `packaging/quickshell/SoosLockEyes/core/palette.mjs`, `packaging/quickshell/SoosLockEyes/core/pointer.mjs`, `packaging/quickshell/SoosLockEyes/core/shape.mjs`, `packaging/quickshell/SoosLockEyes/core/stage.mjs`, `packaging/quickshell/SoosLockEyes/core/stagepaint.mjs`, `packaging/quickshell/SoosLockEyes/core/swipe.mjs`, `packaging/quickshell/SoosLockEyes/core/tap.mjs`, `packaging/quickshell/SoosLockEyes/core/walker.mjs`, `packaging/quickshell/SoosLockEyes/core/wall.mjs`, `save.sh`, `scripts/install.sh`, `scripts/lock_eyes_hover_check.sh`, `scripts/lock_eyes_mascot_qml_check.sh`, `scripts/lock_eyes_paint_bench.sh`, `scripts/uninstall.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_mascot_contract.rs`, `tests/lock-eyes/face_signal.test.mjs`, `tests/lock-eyes/fixed_bar.test.mjs`, `tests/lock-eyes/giant_brain.test.mjs`, `tests/lock-eyes/giant_entry.test.mjs`, `tests/lock-eyes/giant_exit.test.mjs`, `tests/lock-eyes/giant_helpers.mjs`, `tests/lock-eyes/giant_static.test.mjs`, `tests/lock-eyes/giant_wall.test.mjs`, `tests/lock-eyes/hover_passthrough.test.mjs`, `tests/lock-eyes/mascot_canvas.test.mjs`, `tests/lock-eyes/mascot_feel.test.mjs`, `tests/lock-eyes/mascot_flash.test.mjs`, `tests/lock-eyes/mascot_games.test.mjs`, `tests/lock-eyes/mascot_gesture.test.mjs`, `tests/lock-eyes/mascot_helpers.mjs`, `tests/lock-eyes/mascot_hidpi.test.mjs`, `tests/lock-eyes/mascot_keepout.test.mjs`, `tests/lock-eyes/mascot_paint.test.mjs`, `tests/lock-eyes/mascot_paint_helpers.mjs`, `tests/lock-eyes/mascot_port.test.mjs`, `tests/lock-eyes/mascot_shape.test.mjs`, `tests/lock-eyes/mascot_stage.test.mjs`, `tests/lock-eyes/mascot_static.test.mjs`, `tests/lock-eyes/qml/tst_lock_eyes_hover.qml`, `tests/lock-eyes/review_minors_giant.test.mjs`, `tests/lock-eyes/scan_cooldown_giant.test.mjs`

## 1. Executive Summary

Second review, of the amended commit `027da759`. The first one requested changes: `scripts/uninstall.sh` left the 18
retired core modules behind on an upgraded host. That defect and the four minor findings are fixed, and one part of the
suggestion is declined for a stated reason. No blocking finding remains.

Checks run by the reviewer: `scripts/lock_eyes_tests.sh` (161 passed, 0 failed), `scripts/lock_eyes_hover_check.sh`
(7 passed, offscreen, Qt 6.11.1), `scripts/lock_eyes_qml_check.sh` (ready, offscreen), `scripts/candid_review.sh`
(passed), and the real `install.sh` and `uninstall.sh` in temporary staging directories. Not run: cargo (excluded for
this review), so the Rust contracts were read, not executed; the GNOME, KDE and lock-designs offscreen checks were not
run either.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

The patch removes 729 lines that hold an assertion or a test attribute, the same as in the first review. No new
`#[ignore]`, disabled `cfg`, `should_panic` or tolerance, and no inline `mod tests` change.

| Change | Justification |
|---|---|
| `mascot_*.test.mjs`, `giant_*.test.mjs`, `review_minors_giant.test.mjs`, `scan_cooldown_giant.test.mjs` and their helpers deleted | They cover the companion, stage, gesture queue, giant wall and paw, all removed |
| `face_signal.test.mjs`: two `LEF9` giant tests removed (17 to 15) | Giant only; the QML wiring tests of `LEF9` stay |
| `hover_passthrough.test.mjs`: `debugGiant` and `debugFall` dropped from the coverage list | Both entry points are gone; the other assertions are unchanged |
| `qml/tst_lock_eyes_hover.qml`: giant and companion cases replaced by 12 clicks plus a drag, and the cut corner | The band and outside-press cases stay |
| `lock_eyes_mascot_contract.rs`: core file list, keystroke backstop, probe entry points, probe script and `keepOut` snippet removed | Removed behaviour |
| `lock_eyes_mascot_contract.rs`: pointer fail-safe now names `Core.tapAccepts` and `root.ctrl`; the hook contract no longer asks for `step(0)` in `keystroke()` | Same strength for the fail-safe; the immediate step only served to close the wall |
| `fixed_bar.test.mjs`, `test_leb2_nothing_moves_the_bar`, `test_leb6_retired_core_files_are_removed` added | New contracts |

All other tests of the bar and of the eyes are byte-identical to `origin/main`. No test weakening found.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Old and new core side by side without a palette (two densities, reduced motion on and off, 16,000 steps): 6,412
  paints, zero difference in the recorded canvas calls. The `eyes` design of the other lockers looks the same. PASS
- Every export used by the GNOME `extension.js` and by `SoosLockDesigns/Eyes.qml` still exists; the three functions made
  private in `core/moods.mjs` have no other user. PASS
- `keepOut`, `lockerHooks` and the three hooks stay accepted. PASS

### PAM Concurrency & Deadlines

- `crates/pam` is untouched. PASS

### Panic Safety & Fail-Closed

- A throw in the core, painter or a pointer handler hides the canvas, stops the timers and gives presses back to the
  locker; `step()` runs two passes at most. PASS
- Presses outside the slanted outline reach the locker; no keyboard focus or key handler. PASS

### Test Integrity & Anti-Weakening

- Four wrong mappings in `inkOf` (bad, miss, ok and scan painted with another look) were tried on a copy: the new LEB3
  test fails on each. PASS

### Memory, Bounds & Secrets

- Poke, key and rejected-password counters are capped; no key value, network, file write or process in the module. PASS

### Supply Chain & Automation

- Upgrade: `install.sh` of `origin/main` (29 core files), then this branch's over it: the installed module is exactly the
  new file set. A second run changes nothing. PASS
- Rollback: the same upgrade made to fail after the eyes step (a symbolic link in place of the polkit directory): exit 1,
  and the tree is identical to the one before in names, types, modes, links and contents. The extracted block gave the
  same result for a failure and for an interrupt, with a retired name replaced by a symbolic link (saved and restored as
  a link) and by a directory (left alone), and with a file of the user (kept). PASS
- Uninstall after the upgrade, and directly over an `origin/main` install: `share/soos` is gone, no false warning. PASS
- `tracked_remove` saves and journals before it removes, so no interruption loses a file. The two retired lists are
  identical and equal the 18 core files deleted by the patch. PASS

### English-Only Policy

- PASS

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/lock_eyes_mascot_contract.rs:501`: LEB6 compares the text of the scripts. A
  staged upgrade in `lockscreen_installer_contract.rs`, which already runs both scripts, would test the behaviour.
- **[SUGGESTION]** `crates/settings/src/sections/lock_screen.rs:84`: the search words still say "mascot companion". Kept
  on purpose: the pinned catalogue is outside the test changes the owner authorized.

## 5. Final Verdict

**VERDICT: APPROVED**
