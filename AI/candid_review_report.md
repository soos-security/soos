# Candid Review Report

- **Date**: 2026-12-16
- **Target Branch**: `feat/lock-eyes-mascot-complete`
- **Base (merge-base)**: `0c9446f5`
- **Reviewed-Diff-Fingerprint**: `27c11356a8efe58580be56b5a708e45f1228ba9ccee5324f7426a69259e80133`
- **Audited Files**: `AI/architect_spec_lock_eyes_mascot.md`, `AI/walkthroughs/426_lock_eyes_mascot_complete.md`, `Docs/LOCKSCREEN_WIDGET.md`, `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml`, `packaging/quickshell/SoosLockEyes/core/{constants,eyes,gesture,giant,index,mascot,mascot_eyes,mascot_texture,moods,stage,swipe,wall}.mjs`, `scripts/lock_eyes_hover_check.sh`, `scripts/lock_eyes_mascot_qml_check.sh`, `scripts/uninstall.sh`, `tests/lock-eyes/{giant_brain,giant_entry,giant_exit,giant_static,giant_wall,hover_passthrough,mascot_games,review_minors_giant,scan_window}.test.mjs`, `tests/lock-eyes/giant_helpers.mjs`, `tests/lock-eyes/qml/tst_lock_eyes_hover.qml`

## 1. Executive Summary

This diff ships PRs B3 and C of GitHub #840: the companion's pointer games, the notch paw, the
pull-down blind, the giant LED wall and the 5.5 s scan-look window. The previous review of this
branch (fingerprint `13d4ab03…`, up to `c9a0f01e`) approved them with two MINOR findings and one
SUGGESTION. This review covers the whole `origin/main..HEAD` diff and looks closely at the new delta
`c9a0f01e..HEAD`:

- `b2c332c7`: the module's only `HoverHandler` is now parented to `root.Window.contentItem`,
  with `blocking: false`, `acceptedButtons: Qt.NoButton` and `enabled: !root.faulted`. Its point
  is mapped back into the module, and a new `pointerInside` property limits the games to the module
  rectangle. `Component.onDestruction` moves the handler back under the module. The commit also adds
  an offscreen `qmltestrunner` reproduction.
- `20521bd9`: this commit closes all three earlier items. `GIANT_SCAN_REACT_MS` is now `T.scanLook`,
  the giant watchdog block runs inside the step's `try`, and `unlocking()` calls `step(0)` outside
  the notch, as `keystroke()` does.

No CRITICAL or MAJOR finding. One SUGGESTION.

Evidence, each run once:
- `nix develop --command scripts/lock_eyes_tests.sh`: 279 passed, 0 failed.
- `CARGO_TARGET_DIR=… cargo test --locked -p soos-invariants lock_eyes`: 25 passed, 0 failed.
- `scripts/lock_eyes_hover_check.sh` with the store's Qt 6.11.1 `qmltestrunner`, on the offscreen
  platform with the display variables unset and no desktop window: `Totals: 7 passed, 0 failed`
  (`failOnWarning(/.*/)` is active).

## 2. Test Changes

`git diff --name-status origin/main..HEAD -- tests/` lists only `A` (added) entries: eleven new
files under `tests/lock-eyes/`, three of them from the delta (`hover_passthrough.test.mjs`,
`review_minors_giant.test.mjs`, `qml/tst_lock_eyes_hover.qml`). No existing test file is modified
or deleted. The mechanical greps of the frozen patch find no removed assertion and no `#[ignore]`,
`should_panic`, tolerance or epsilon escape hatch. `tests/invariants/` is untouched.

The new tests can fail. The QML test asserts that the underlay `MouseArea` gets `positionChanged`
and keeps `containsMouse` at each point in band, giant and companion modes. The walkthrough records
that the old module fails this test. The test also checks that presses and drags outside the shapes
reach the underlay and that hover still works after `Loader.source = ""`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Hover pass-through. The handler now sits on the content item, the common ancestor of the locker
  and the module. Because it is an ancestor, it is in every hover chain and never sits above the
  locker's items, so it cannot shadow them. It is passive and non-blocking, and it accepts no button.
  PASS, and the offscreen test reproduces it.
- `pointerInside` maps the handler's point into the module and checks the rectangle
  `[0,width)×[0,height)`. It feeds the stage (`pointerInside: root.pointerInside`) and guards
  `onPointChanged`, so the games only see points inside the module. Mapping is skipped when the
  handler is under `root` (no window yet). PASS.
- Reparenting. While the item has no window, the binding falls back to `root`. A Loader unload
  first clears the item's parent item, so the window becomes null and the binding moves the handler
  back. `Component.onDestruction` then sets the parent explicitly, which also breaks the binding.
  `onDestruction` runs while the context is invalidated, before `~QQuickItem` runs, so `root` is
  still a valid item at that point. After the move back, the handler is a QObject child of the
  module again and is deleted with it. If the whole window goes away, the content item deletes the
  handler as one of its children. Lock/unlock cycles each create a fresh module and handler. No
  dangling handler remains: the QML unload test passes under `failOnWarning`. PASS.
- Watchdog `try` move (`step()`). `stepCost`, `reportMascotCost`, `reportStageCost` and the
  giant-exit `applyWall` are now inside the `try`. If one of them throws, the module faults and the
  loop breaks, and `stepping` is reset after the loop. This closes the earlier MINOR 2. PASS.
- `unlocking()` → `step(0)`. The `stepping` guard turns a re-entrant call into `stepAgain`, and
  the loop is bounded to two passes. The call stays inside the hook's single `try`, so the wall goes
  in that same step. This closes the earlier SUGGESTION 3. PASS.
- `GIANT_SCAN_REACT_MS = T.scanLook` makes the giant and the band use the same 5.5 s window, which
  closes the earlier MINOR 1. The scan-window tests pass. PASS.
- The approved B3/C logic is unchanged outside these hunks. The earlier Logic analysis still holds:
  entry only through the pull release and `giantAllowed`, and exits on a key, a rejected password,
  a feed edge, the remote view, `lockerHooks` turning false, or unlocking.

### PAM Concurrency & Deadlines
No file under `crates/` changes, and the module is outside the authentication path. PASS.

### Panic Safety & Fail-Closed
- LEY15 (focus and keys). A pointer handler never takes keyboard focus. The diff adds no `Keys.`,
  `Shortcut`, `focus`, `forceActiveFocus` or text item. The static `giant_static` and
  `hover_passthrough` tests and the `lock_eyes` invariants pass. PASS.
- Nothing throws into the locker. `onPointChanged` maps and assigns inside `try` and faults on a
  throw. Its pre-check only reads a bool property. The `pointerInside` binding has no side effects;
  at worst a binding warning, never an exception into the locker's handlers. When the module faults,
  the handler is disabled (`enabled: !root.faulted`), but it stays parented until destruction.
  Disabled, it can neither block nor deliver. PASS.

### Test Integrity & Anti-Weakening
Only added files (section 2). PASS.

### Memory, Bounds & Secrets
The delta adds one handler per module instance, no new allocation path, and no network, sound,
process or file write. `lock_eyes_hover_check.sh` writes only into a `mktemp -d` directory that its
EXIT trap removes. It runs with a 60 s `timeout`, offscreen, with `WAYLAND_DISPLAY`, `DISPLAY`,
`HYPRLAND_INSTANCE_SIGNATURE` and `SWAYSOCK` unset, and with a private `HOME` and XDG runtime
directory. PASS.

### Supply Chain & Automation
The new script uses only `qmltestrunner` taken from the environment. Without it, it warns and exits
0, so it does not run in CI. No dependency or workflow changes. PASS.

### English-Only Policy
Code, comments, docs (§14.10), walkthrough §11 and commit messages are in English. A grep of the
delta finds no French characters. PASS.

## 4. Detailed Findings & Action Items

1. **[SUGGESTION]** `tests/lock-eyes/qml/tst_lock_eyes_hover.qml`: the Loader fills the window,
   so the `pointerInside === false` branch (pointer outside a smaller module) is covered only
   statically (`hover_passthrough.test.mjs`). In a future test, load the module into a smaller
   rectangle and assert that `pointerInside` is false and `pointer` stays frozen outside it.

The three earlier items (MINOR 1, MINOR 2, SUGGESTION 3) are resolved by `20521bd9`.

## 5. Final Verdict

**VERDICT: APPROVED**
