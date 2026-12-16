# Candid Review Report

- **Date**: 2026-12-16
- **Target Branch**: `feat/lock-eyes-mascot-complete`
- **Base (merge-base)**: `0c9446f5`
- **Reviewed-Diff-Fingerprint**: `13d4ab03adb53727a6d1ebe011f75b88baa7f6c8956607690fe3fd00999f230a`
- **Audited Files**: `AI/architect_spec_lock_eyes_mascot.md`, `AI/walkthroughs/426_lock_eyes_mascot_complete.md`, `Docs/LOCKSCREEN_WIDGET.md`, `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml`, `packaging/quickshell/SoosLockEyes/core/{constants,eyes,gesture,giant,index,mascot,mascot_eyes,mascot_texture,moods,stage,swipe,wall}.mjs`, `scripts/lock_eyes_mascot_qml_check.sh`, `scripts/uninstall.sh`, `tests/lock-eyes/{giant_brain,giant_entry,giant_exit,giant_static,giant_wall,mascot_games,scan_window}.test.mjs`, `tests/lock-eyes/giant_helpers.mjs`

## 1. Executive Summary

This diff ships PRs B3 and C of GitHub #840 together: the companion's pointer games, the notch paw, the
pull-down blind and the giant LED wall (`core/giant.mjs`, `core/wall.mjs`, `core/swipe.mjs`,
the stage wiring and the QML pooled-Image wall renderer), plus the 5.5 s scan-look window. Reviewed against
spec §0.2 M10 safeguards (a)–(f), M8, §3.5/§3.6 and Docs §14. No safeguard is broken: the module
gains no focus, key, Shortcut or text item; the hook bodies stay single `try` blocks; unlocking
removes the wall in the step that consumes it; every giant exception, watchdog trip or QML fault
hides the wall; giant mode needs `lockerHooks === true`, is entered only through the gesture core's
pull release, and is refused under reduced motion. Two MINOR findings and one SUGGESTION, none blocking.

Evidence, each run once: `nix develop --command scripts/lock_eyes_tests.sh`: 271 passed, 0 failed.
`cargo test --locked -p soos-invariants lock_eyes`: 25 passed, 0 failed.

## 2. Test Changes

`git diff --name-status origin/main..HEAD -- tests/` lists only `A` (added) entries: eight new
files under `tests/lock-eyes/`. No existing test file is modified or deleted. The frozen patch has
no removed assertion lines and no `.skip`, `.only` or `#[ignore]`. `tests/invariants/src/lib.rs` is
untouched: the LEY55 static checks are Node tests in `giant_static.test.mjs`, as spec revision 9
records. The new tests exercise real behaviour (24 simulated hours with no entry, each gate of
§7.1 refused, a key shrinking the wall in 400 ms, unlocking removing the wall in the same step, the
incremental wall matching a full classification), and a plausible wrong implementation would fail them.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Entry (M8, M10 (e)): `enterGiant` is reachable only from `consumeEvents` on a `pull` release
  with `dir > 0`. `giantAllowed` is checked at `pullStart` and again in `enterGiant`: not faulted,
  no reduced motion, mode notch, `lockerHooks === true`, band idle, asleep or on a stale scan, no alarm,
  no remote view, feed idle or on a stale scan, and 1 s since the last exit. While the companion is out,
  events go to the mascot, the stage sees none and `mode !== "notch"` refuses the pull. PASS.
- Exits (M10 (b)(c)(f)): `giantInputs` runs before the gesture queue. A key, a rejected password,
  a new non-idle feed state, the remote view turning on, or `lockerHooks` turning false calls
  `exitGiant(…, 400)`. `unlocking` calls `removeGiant` in the same step and drops the pull. The alarm is not an exit
  (owner ruling O3). A key during a pull turns the gesture into `refused`. PASS.
- The owner rulings are respected and not reported as findings: the edge-triggered feed exit, giant mode
  covering the field, the alarm not exiting giant mode, and smoothness over CPU (the FrameAnimation runs while the wall animates).
- Scenario tried: a key plus press, move and release queued in the same step. The key is consumed
  before the pull exists, so the release could still enter giant mode. In practice each pointer event
  runs its own step at once, and the 1 s `keyBackstop` faults the module anyway, so this is not a lockout. PASS.
- `GIANT_SCAN_REACT_MS` (4 s) and `T.scanLook` (5.5 s) disagree: see finding 1.

### PAM Concurrency & Deadlines
Nothing here is touched: no file under `crates/` changes, the module is outside the authentication path, and no hook is
awaited. PASS.

### Panic Safety & Fail-Closed
- `stageTick` wraps `giantInputs` and `giantStep` in `try`. A throw sets `stage.faulted` and
  removes the wall. The QML checks `stageFaulted` right after `stageTick` and calls `fault()`,
  which clears `wallOn`, `pawOn` and `wallSmooth`, so `wallScene` hides and the FrameAnimation stops.
- `wallScene.Component.onCompleted` and every pointer handler are guarded and fault on a throw.
- Hook bodies (`keystroke`, `passwordRejected`, `unlocking`) are unchanged single `try` blocks.
- Scenario tried: a throw in the watchdog block after the step, which sits outside the step's `try`.
  See finding 2. `wallOn` is cleared before `applyWall` there, and keys still reach the locker, so
  this is not a lockout.

### Test Integrity & Anti-Weakening
Only new files were added (section 2). PASS.

### Memory, Bounds & Secrets
- `latticeBounds` sizes the wall tables. Measured: 25,080 cells at 1080p and 35,164 at 4K and 8K
  (the pitch scales with the width), about 1.5 MB of typed arrays. Each pool has a fixed cap
  (`WALL_POOLS`), and the QML Images are created lazily up to that cap. Every loop has a numeric bound:
  `ptrHist` ≤ 32, pull history ≤ 64, search sequence ≤ 64, paw ≤ 1600 coordinates, ripples ≤ 600,
  arcs ≤ `MAX_ARC_POINTS`. A grep of the patch finds no audio, network, process or file write.
  `giant_static.test.mjs` also bans `Keys.`, `Shortcut`, `forceActiveFocus` and
  `focus: true`. No secret, frame or credential is handled. PASS.
- The FrameAnimation's `running` requires `!faulted` and `wallSmooth`. `wallSmooth` is false at rest (66 ms),
  while dozing (100 ms), in deep sleep (0, timer stopped) and when the watchdog caps the rate. PASS.

### Supply Chain & Automation
`scripts/lock_eyes_mascot_qml_check.sh` adds a giant step to its probe: it pulls the notch, waits for the dots, and
one `keystroke()` must shrink the wall within 500 ms. `scripts/uninstall.sh` changes one line. No new
dependency and no CI change. PASS.

### English-Only Policy
Code, comments, docs, walkthrough and commit messages are in English. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `packaging/quickshell/SoosLockEyes/core/stage.mjs:565`: `GIANT_SCAN_REACT_MS` is
   4000, while the band's scan look now lasts `T.scanLook` = 5500 (commit 55aaefcb). Between 4 s
   and 5.5 s after a scan starts, the pull is allowed while the notch still shows the scan look.
   `giantMood` maps that look to idle, so the giant never shows the 5.5 s look that
   `Docs/LOCKSCREEN_WIDGET.md:998` promises. This is not a safety issue: the feed edge shrinks the giant
   at every scan start. Align the constant with `T.scanLook`, or reword the doc.
2. **[MINOR]** `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml:447-450`:
   `Core.reportStageCost` and the second `root.applyWall` run outside the step's `try`. A throw
   there leaves `root.stepping` true and freezes the module. The wall is already hidden
   (`wallOn` is set first), and the `keyBackstop` faults a stuck giant, so this is not a lockout. Wrap
   the block in `try { … } catch (e) { root.fault(); }` and reset `stepping`.
3. **[SUGGESTION]** `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml:167-168`: `unlocking()`
   only calls `nudge()`. With the timer running, the wall goes at the next tick (≤ 100 ms) rather
   than at once, as `keystroke()` does with `step(0)` outside the notch. The unlock itself is
   never delayed. Mirroring `keystroke()` would remove the wall at once.

## 5. Final Verdict

**VERDICT: APPROVED**
