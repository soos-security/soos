# 508: The lock-screen eyes are a fixed bar

GitHub #1045, ADR 2026-12-28 "The Lock-Screen Eyes Are a Fixed Bar", matrix LEB1 to LEB6.

## What changed

- `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml`: only the bar is left, at one place.
- `core/`: 18 modules of the companion, the giant wall and the paw removed. New: `tap.mjs` (what a click is) and
  `palette.mjs` (the soos colours, the colours of the desktop, the contrast rule).
- `core/painter.mjs` takes its colours from the palette of the frame, and from the reference render without one.
- `scripts/lock_eyes_mascot_qml_check.sh` and `scripts/lock_eyes_paint_bench.sh` removed; `save.sh` and the list of
  `scripts/uninstall.sh` follow. `scripts/install.sh` removes the 18 retired files on an update (with the rollback of
  every other file), and `uninstall.sh` knows their names too.
- `Docs/LOCKSCREEN_WIDGET.md` section 14.

## Owner decisions (2026-12-28)

The bar keeps its eyes. They follow the pointer and react to clicks, without ever falling. The tests of the removed
behaviour may go, and nothing else: the tests of the bar and of the eyes are unchanged. The bar takes the new soos
design and can take the colours of the desktop.

## Tests

Removed, because the behaviour is gone: `mascot_*`, `giant_*`, `review_minors_giant`, `scan_cooldown_giant`, the two
giant tests of `face_signal.test.mjs`, the giant and companion cases of `tst_lock_eyes_hover.qml`, and in
`lock_eyes_mascot_contract.rs` the core file list, the keystroke backstop, the probe entry points, the probe script and
the `keepOut` snippet.

Adapted: the pointer fail-safe contract (`Core.tapAccepts`, the controller in place of the stage), the hook contract
(no immediate step on a key: it closed the wall), the coverage list of `hover_passthrough.test.mjs`.

Added: `fixed_bar.test.mjs`, `test_leb2_nothing_moves_the_bar`, and two offscreen cases: 12 clicks and a long drag
leave the bar where it is, and its cut corner belongs to the locker.

## Notes

- The mark `fallRequested` of the fifth click stays in the core: tests of the bar read it. Nothing acts on it.
- The painter's own colours are pinned by tests, and the `eyes` design of the other lockers uses them; the new colours
  are therefore a palette handed to the controller.
