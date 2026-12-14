# Walkthrough 423 — Lock-screen eyes, PR A: the opt-in band on quickshell

GitHub #840 (Linear SOOS-63). Branch `feat/lock-eyes-companion`. Spec
`AI/architect_spec_lock_eyes.md` revision 2 (plan APPROVED), red contract `d6809c87`, audit
`AI/auditor_constraints_lock_eyes_a.md` (CLEARED, constraints 1 to 35), ADR 2026-12-14 "Opt-In
Lock-Screen Eyes Companion", matrix LEY0 to LEY19. Follows walkthrough 422.

## 1. What the owner asked

A playful band of LED-dot eyes at the top of the lock screen, quickshell first, reacting to what
soos and the locker already show, never in the way of the password field, silent, and **off by
default**. Owner rulings of 2026-12-14: the only toggles are the `soos-gui` switch and the config
file (R1), the main monitor only (R2), no sunglasses egg (R3). PR A ships the band; the fallen
companion (PR B) and the giant egg (PR C) follow.

## 2. The setting (`soos-lock-eyes`, new crate)

- `lock-eyes.toml` (`enabled`, `density` 124, 160 or 200) under `$XDG_CONFIG_HOME/soos`; strict
  serde schema; every error is off.
- `read_setting`: `open(O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC | O_NOCTTY)` with no prior `stat`,
  `fstat` on the same descriptor (regular file, owner, `mode & 0o022 == 0`, at most 512 bytes),
  then `take(513)`. A FIFO is never read, a dangling link is `Insecure`.
- `SettingWatcher`: one `open` + `fstat` per poll, the rules re-checked every time (a `chmod g+w`
  turns the eyes off at the next poll), the content re-read only on a stamp change.
- `set_enabled`: root refused first, the configuration directory checked (never created), `soos`
  created 0700 non-recursively, `try_lock_file`, the density read under the lock, then
  `write_atomic` (0600). The lock, the parent check and the atomic write are the ones of
  `soos-companion-state` (single source).

## 3. The feed (`soos-lockstatus --watch --eyes`)

`watch_with_eyes` is additive: `WatchOptions` and `watch_with_options` are byte for byte as
before. The setting has its own 500 ms deadline; the next wake is the minimum of the deadlines
that exist (the daemon deadline exists only while the eyes are on, the alarm deadline only with
`--alarm`), so no absent deadline is read as 0 and no iteration spins. While the setting reads 0
the daemon is never polled: the line is the unavailable view with `"eyes":0`. `--eyes` outside
`--watch` is a usage error with the existing quiet rules.

## 4. The GUI switch

`lock_eyes_switch.rs`: the file next to `remote.toml`, probed with every feature refresh (never
per frame); `FeatureAction::SetLockEyes` writes it off the UI thread through `set_enabled` with
the `getrandom` seam. Fixed strings only; root refused. The row sits under the intruder alarm row
above the tab content (the features tour's `Feature` set is left alone). Without a `quickshell`
executable on `PATH` (a metadata scan per refresh, no program run) the row keeps its switch and
adds the note "quickshell was not found: the eyes only show on a quickshell lock screen."

## 5. The QML module and the shared core

- `packaging/quickshell/SoosLockEyes/`: `LockEyesFeed.qml` (one `Process` with the fixed argv,
  `SplitParser` into `Core.parseFeedLine`, restart back-off 1 to 30 s from `onExited`, reset by
  any valid line; a `soos-lockstatus` that cannot start is not retried, because quickshell's
  `Process` emits no exit then, so the eyes stay off for that lock),
  `LockEyesEyes.qml` (the controller, one `Canvas` `Cooperative`/`Image`, one passive
  `HoverHandler`, one `MouseArea` over the band, a frame `Timer` and a 1 s clock `Timer`, both
  stopped when not running and in deep sleep; `tick` and `paintBand` in `try/catch` → `faulted`;
  `Core.faulted` read after `tick` and after `reportFrameCost`, so the watchdog fault removes the
  band and stops every frame and repaint; the per-frame typed arrays are reused per controller).
- `core/*.mjs` (11 modules, about 1,700 lines with the QML): a port of the owner-approved
  reference (`EyeSim`, fx, outline, rasteriser) without DOM, `Path2D`, `Math.random`, `Date` or
  `performance`, in the dialect verified on Qt 6.11; no `while` loop; spring sub-steps at most 8
  from the clamped `dt`; the feed's UTF-8 length counted by hand before `JSON.parse`.
- The locker plugs it with two `Loader`s on constant `file:` URLs gated on `SOOS_LOCK_EYES`, the
  setting and `Quickshell.screens[0]`, and a `Binding` for the feed (Docs §14.3). No `qmldir`, no
  import of the module.
- Grep record of constraint 20 over the two QML files: `AnimatedImage`, `FontLoader`, `Text`,
  `http`, `Clipboard`, `PanelWindow`, `FloatingWindow`, `WlSessionLock`, `Qt.quit`, `Behavior`,
  `Animation`, `ShaderEffect`, `layer.enabled`, `focus`, `console.`: 0 each; `Image` 1 (the
  `Canvas.Image` render target only).

## 6. Owner-authorized migration of existing tests (2026-12-14)

Exactly three edits, as allowed by the owner and the audit: `soos-lock-eyes` added to the
`soos-lockstatus` dependency set of `test_lka12_dependency_allow_lists`; `crates/lock-eyes/Cargo.toml`
added to the dependents skip list of `test_spl13_companion_state_api_is_closed` (comment and
message updated); `lock-eyes` registered in `test_business_crates_forbid_unsafe_code`. No other
test changed. Recorded in the spec's Phase 4 revision log.

## 7. Packaging, CI, docs

`scripts/install.sh` (`tracked_install`, 0644 in 0755 directories, symbolic links refused),
`scripts/uninstall.sh` (files one by one, then `rmdir`), `scripts/setup.sh` (verification),
`nix/package.nix`, PKGBUILD, the RPM spec (`%files` owns the directory), Debian through
`install.sh`. No NixOS option. CI: the step "Lock-screen eyes core (node --test)" in the Lint job
runs `scripts/lock_eyes_tests.sh` (Node ≥ 20, `nullglob` list, empty list fails). `./save.sh` runs
it and `scripts/lock_eyes_qml_check.sh` when `node` / `quickshell` exist. Docs:
`Docs/LOCKSCREEN_WIDGET.md` §14 (and the §1, §6, §10 rows), `Docs/LOCK_EYES_CRATE.md`,
`Docs/GUI_APPLICATION.md`, the workspace trees, project facts, the ADR.

## 8. Evidence

- `cargo test -p soos-lock-eyes` 32 passed; `-p soos-lockstatus` all suites green (the eyes suites
  8 and 6); `-p soos-gui --test lock_eyes_switch_tests` 6 passed.
- Node suite: 115 of 115, `time scripts/lock_eyes_tests.sh` 13.9 s on the owner's host (≤ 45 s;
  CI budget 90 s).
- Invariants: `lock_eyes` 13, `lka12` 9, `spl13` 2, `maintainer_hygiene` 15, the business-crate
  list: all passing.
- Offscreen probe (`QT_QPA_PLATFORM=offscreen`, private XDG directories, fake feed, never the live
  session) on the owner's quickshell 0.3.1 / Qt 6.11.1: ready. A copy with an object spread in the
  core made the `Loader` report an error and the probe fail, so it catches the banned dialect.
- QV4 cost (offscreen, density 124, an 845 × 111 band): step + frame 0.66 ms awake idle and
  0.90 ms in a scan, `paintBand` JS 0.53 to 0.60 ms, software rasterisation excluded. This is not
  E-LEY3.

## 9. Owed

- E-LEY0 broken-module check, E-LEY1 look, E-LEY2 focus after pokes, **E-LEY3 quickshell CPU (the
  merge gate of PR A)**, E-LEY4 the switch on an open preview: owner host checks (LEY17 to LEY19).
  None plays a sound.

## 10. Candid review fixes (c6ea62cf, CHANGES_REQUESTED)

New tests first (`tests/lock-eyes/review_fixes.test.mjs`, `crates/gui/tests/lock_eyes_row_tests.rs`;
no existing test edited), then: (1) `Core.faulted(ctrl)` read by `LockEyesEyes.qml` after `tick`
and after `reportFrameCost`, calling `root.fault()`; (2) `cls`, `glow` (one set with and one
without the effect layer) and the painter's `bucket` allocated once per controller; (3) §14.5
and this walkthrough state that a `soos-lockstatus` that cannot start is not retried; (5)
`Core.validFeedLine` and the back-off reset on any valid line; (6) the GUI row's quickshell note.
Node suite 120 of 120 after the fixes.

## 11. E-LEY3 failed, then incremental painting

The owner's host check (a mono-lock preview copy with the §14 `Loader`s, density 124, Hyprland,
quickshell 0.3.1 / Qt 6.11, HiDPI) measured quickshell at about 5.5 % of one core with the eyes off
and 35 % to 84 % with them on, asleep minutes included (budget: +3 % awake, +1 % asleep).

Measured offscreen (isolated XDG directories, a fake feed, a 1250 × 1500 window at scale 2,
`/proc/<pid>/stat` over 20 s, three runs each; the probe never touches the session):

- Cause: every step repainted the whole band. Without `requestPaint` the steps cost 0.9 to 1.7 %;
  with paints the cost was 67 % asleep (10 fps) and 100 % awake. Removing the dim-dot fill alone
  dropped it from 44 % to 7 % at scale 1: rasterising about 1,300 antialiased dot arcs per paint
  in software dominates. The canvas is band-sized, not surface-sized.
- Fix (`core/painter.mjs`, `LockEyesEyes.qml`): `Core.planPaint` compares the frame with what the
  canvas shows: no change, no paint (the locker's window draws nothing); otherwise
  `Core.paintPartial` clears and repaints only a box around the changed dots (grown so no halo is
  cut, edges on the device pixel grid inside the gap between dot columns and rows, checked inside
  the module) and the boxes of the sleeping "z", which now hops every 500 ms; the look changing
  (mood colours, effect glow, size) paints the whole band. In idle and sleep a change of at most
  8 dots waits up to 500 ms and paints are at least 100 ms apart; the last frame before deep sleep
  is never held back. `frame()` classifies only the dots near an eye (bounded exactly by
  `classifyEye`). Pixel comparison of the accumulated partial paints against one full paint of
  the same frame: identical at scale 1, at most 2/255 on the band's fractional bottom row at
  scales 1.5 and 2.
- Offscreen result, eyes off 0.0 %: before 100.7 % awake and 66.9 % asleep; after 4.9 % awake
  (4.3 to 5.5) and 1.1 % asleep (1.0 to 1.1). The offscreen backend renders in software, so these
  are not the host's figures; E-LEY3 is re-measured on the host before the merge.
- Tests: `tests/lock-eyes/paint_plan.test.mjs` (no paint for an unchanged frame, paint caps,
  strips inside the module, on the pixel grid, never cutting a dot, one arc per dot, the bounded
  classification equal to `classifyDot`, the QML wiring). No existing test changed; the frame
  intervals pinned by T-PACE are unchanged. Node suite 125 of 125.
