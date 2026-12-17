# Walkthrough 426 — Lock-screen mascot complete: pointer games, the notch paw and giant mode

GitHub #840 (Linear SOOS-63), PRs B3 and C as one PR. Branch `feat/lock-eyes-mascot-complete`,
rebased on `main` at `0c9446f5` (walkthrough 427, the companion drawn over everything, the
bounded scan look and display-rate motion). Spec `AI/architect_spec_lock_eyes_mascot.md`
revision 9. Follows walkthroughs 425 and 427.

## 1. What the owner asked

The rest of the mockup (`AI/reference/lock_eyes_mascot_v27.html`), ported the way PR #847 ported
the Walker, with the mockup's quality: the pointer games, the notch paw swipe and the giant LED
wall, with owner ruling M10 and its safeguards (a)–(f).

## 2. Pointer games (B3)

The Walker of `core/mascot_walker.mjs` already holds the mockup's whole `pointerPlay`
(`pointerSense`, catch with a dotted trophy, pet, tickle, flinch, inspect, peekaboo, cuddle). PR
#847's subclass turned it off; it is on again. One lock-screen rule is added in
`LockWalker.update`: a game never takes the companion off the free floor span it started from
(a stalk, a leap, a step while petted or an inspection stop at the edge of a keep-out floor;
the spot it inspects is clamped to that span). The real pointer is never touched; the trophy is
dots.

## 3. The notch paw (`core/swipe.mjs`)

The mockup's `updateSwipe` and `renderSwipe`, line by line, with `RND()` and the stage's time.
The band's eyes are PR A's controller, so the look at the paw is handed to it as its pointer
target, and the kick is PR A's `kick`. The paw's dots sit on the band's dot grid and are shown by
two pools of the wall renderer (dots and their glow, an offscreen layer in screen coordinates).
Notch only; never with reduced motion, the companion out, the wall shown or a pull held.

## 4. Giant mode (`core/giant.mjs`, `core/wall.mjs`, `core/stage.mjs`, `core/gesture.mjs`)

- **The port.** `GiantSim` extends the eye model (`MascotSim`, whose `update` and `eyes` regain
  the mockup's giant lines: critically damped springs, no stretch, no perspective) with the
  mockup's `pullAmount`, `startGiant`, `exitGiant`, `endGiant`, `giantGeom`, `giantState`,
  `giantWave`, `giantBrain`, `giantOverlay`; `wallView` returns what `renderGiant` draws. Edits,
  marked LOCK SCREEN: injected time and seeded randomness; the shrink length (400 ms on a key or
  an auth or feed event, started from the outline it has during the grow); the `clock` activity
  only with a clock rectangle; typing no longer looks at the field (it shrinks the wall); a
  300 s deep sleep that closes the eyes and stops the timer; the live lattice origin exactly half
  a pitch.
- **The pull** (`pullViewOf`, the mockup's `pullView`) is drawn with the band's own eyes (PR A's
  `eyeShapes` and `classifyDot`, which equal the mockup's `classifyMapped` at a uniform scale).
- **Gestures.** `gesture.mjs` turns a press on the notch dragged down past 6 px into a pull (only
  when every gate holds) and decides on release: past 35 % or a flick with 5 % of travel →
  `api.enterGiant(k)`, its only call site; else a 750 ms spring back. On the live wall a tap is a
  ripple and a glance (two within 400 ms and 12 px shrink it), a drag up pushes it (past 35 % or a
  flick: a 2 s shrink; short of it: it falls back in 320 ms). A tap on the notch is still decided
  on release (M9).
- **Exits and safeguards** (`giantInputs` in `stage.mjs`): a keystroke, a wrong password, a
  change of the feed into a state other than idle, the remote view turning on and `lockerHooks`
  turning false start the 400 ms shrink in the same step; a key or a wrong password during a pull
  springs it back and refuses its release; `unlocking()` removes the wall in the same step; the
  alarm keeps it (red, steady, darting eyes). An exception inside the giant faults the stage
  (`stageFaulted`), which the QML turns into its `fault()`: the wall and the module go for this
  lock. Watchdog: pitch × 1.5, then 15 fps, then removal; one 250 ms step removes it at once. The
  QML backstop (still giant 1 s after a key → `fault()`) is unchanged.
- **Persistent scanning** (coordinator, 2026-12-16; the host reports `scanning` for as long as the
  camera looks): taken literally, safeguard (f) and the entry gate would make giant mode
  impossible on the owner's host. The feed exit is therefore edge-triggered, and a scan older than
  `GIANT_SCAN_REACT_MS` (4 s) neither blocks the pull nor keeps the giant in its scan look.
  Approved by the owner on 2026-12-16.

- **Scan window** (owner ruling of 2026-12-16): the band's mood is "scan" only for
  `T.scanLook` = 5.5 s after each transition into `scanning` (`moods.mjs`, `scanStart`); after it
  the mood is computed as if idle. 5.5 s keeps PR A's T-MOODS and T-SCAN contracts, which pin the
  scan look for 4–5 s, unchanged. The companion's look up and the giant follow the band's mood.
  New test `scan_window.test.mjs`. No face-detected signal is added to the protocol.

## 5. The wall renderer (`core/wall.mjs`)

Spec §7.5 assumed a Canvas painter; the companion moved to pooled QtQuick `Image` items in PR #847,
and the wall uses them too. Every lattice dot has its own item at a fixed place in a lattice item
whose position and scale follow the lattice (`x = gx0 − (OFF + ½) p`, `scale = p / PITCH`): the
grow, the shrink and the pull move and scale one item. Per frame only changes are written:

- membership row by row as index ranges (a quad row is a closed form; the ends are checked with
  the mockup's own `inside` test); a pinned live wall writes no dim dot;
- lit and pink dots: only the eyes' rotated capsule boxes (and the icon or heart overlays) are
  classified, with the mockup's `classifyMapped` and `giantOverlay`, and only class changes are
  written; every dim dot stays drawn under them (an opaque lit dot of the same size hides it);
- ripples: only the dots of each ring band (two closed-form ranges per row);
- the knocking fist (a hand item that moves), its rings and its fog (a radial texture generated
  as a PNG, `fogTexture`);
- the halo is one item per lit dot at the fill's opacity. An offscreen layer inside the scaled
  lattice item was misplaced (offscreen captures showed the halo block above the eyes), so it is
  direct: where two halos overlap, between two lit dots, the glow is a little brighter than the
  mockup's single fill;
- per-dot tables are sized by `latticeBounds` (the grow and the shrink start with a lattice whose
  origin is far off screen), so no dot is ever dropped (checked at four resolutions);
- the dim is a `Rectangle`, the outline a `Shape` built from the mockup's `arcTo` path.

Pacing: the wall is stepped on the display rate (walkthrough 427's `FrameAnimation`) while it
animates (`Core.wallSmooth`: the pull, its spring back, the grow and the shrink, a live pointer,
ripples, an activity, the paw); 66 ms at rest, 100 ms dozing, no timer in deep sleep.

## 6. Tests

The existing suite is untouched and passes (Node 215 + the 7 of `mascot_feel.test.mjs` after the
rebase; invariants `lock_eyes` 25/25). New files only:

| File | Contracts |
|---|---|
| `giant_entry.test.mjs` | T-GIANT-ENTRY (35 %, flick, spring back, every gate, re-entry after 1 s, persistent scan, never from the companion, 24 simulated hours of other input, the single `enterGiant` call site) and T-PULL-POKE (taps poke in their release step with the pull on, five taps fall, two taps per step, 7 px down is a pull, presses outside reach the locker) |
| `giant_exit.test.mjs` | T-GIANT-EXIT (first key same step 400 ms, 30 random bursts, key during the grow and during a pull, push up and fall back, double tap incl. across a step, slow taps, wrong password, each feed state, remote view, `lockerHooks` false, unlocking in every phase, 10 min of alarm then a key, persistent scan) |
| `giant_wall.test.mjs` | T-WALL (pitch and cap at four resolutions, pinned lattice, quad rows), T-WALL-INCR (the item model equals a full classification on random scripts; resting and morph write bounds), T-GIANT-FAULT (exception, watchdog ladder, 300 ms step), T-PACE-GIANT, determinism, a 10,000-step fuzz under the pool caps |
| `giant_brain.test.mjs` | T-GIANT-BRAIN (rest share, cooldowns, rare repeats, heart and clock gates, pointer reactions), T-FLASH-GIANT bounds (ripples on dim dots only, one per 450 ms, ≤ 4 alive, monotonic ramps, steady red) |
| `mascot_games.test.mjs` | T-POINTER, T-GAMES (each game on a scripted path, cooldowns, annoyed gates, trophy as dots, no cursor API), keep-out during games, T-SWIPE |
| `giant_static.test.mjs` | LEY32/LEY55 statics: core files and uninstaller, no key path, void single-`try` hooks, probe-gated `debugGiant`, the wall hides the band and faults remove it, Docs §14 |

`scripts/lock_eyes_mascot_qml_check.sh` now pulls the wall through `debugGiant()` with
`lockerHooks: true`, waits for its dots, checks that one `keystroke()` shrinks it within 500 ms,
then runs the fall as before. `scripts/uninstall.sh` lists the three new core files.

Not done from spec §11: the full WCAG rasteriser run of T-FLASH-GIANT on every frame (the item
renderer has no Canvas frame to rasterise; the bounds that make the metric pass are tested
instead) and the Rust `lock_eyes_mascot_contract` additions (lib.rs untouched).

## 7. Offscreen measurements and captures

Offscreen only (`QT_QPA_PLATFORM=offscreen`, software scene graph, `QT_SCALE_FACTOR=1.6`,
1600 × 1000, no window on the desktop). The core plus the item updates, per step:

| Mode | ms per step | steps per second | JS estimate (% of a core) |
|---|---|---|---|
| pull | 1.6–1.9 | 60 (vsync) | ≈ 10–11 (transient) |
| grow (2.4 s) | 2.5–6.3 | 60 | ≈ 15–38 (transient, first entry creates the items) |
| shrink | 5.4–5.9 | 60 | ≈ 35 (0.4–2 s) |
| live, pointer or ripple | 2.4–3.2 | 60 | ≈ 15–19 |
| live, activity (search, knock 4.5 ms) | 1.2–4.5 | 60 | ≈ 7–27 |
| live, resting | 1.4–1.5 | 15 | ≈ 2 |
| dozing | 1.8 | 10 | ≈ 2 |
| deep sleep | — | 0 | 0 |

The scene graph's own cost (GPU batching of ~7,000 static items, writes only on change) is not
in these figures; the host check E-LEY10 (owner) gives the real numbers. Captures (scratchpad,
not committed): the pull, the grow, the live wall, a ripple, the alarm, the shrink, the knock with
its ring, the padlock icons, the heart, the doze.

## 8. Deviations from the mockup

- The `G` key and the Giant button are gone (no key is read); typing shrinks the giant.
- Exits and gates of owner ruling M10 (§4); the alarm keeps the wall; deep sleep after 300 s.
- The feed exit is edge-triggered and a persistent scan is a 4 s reaction (open question).
- The `clock` activity needs a clock rectangle; a zero-weight activity never plays.
- The halo is direct (overlapping halos slightly brighter, §5).
- A key during the grow shrinks from the current outline (the mockup restarts from the full wall).
- The fist's fog is a generated radial texture at 5 % (the mockup's canvas gradient).
- The live lattice origin is exactly half a pitch (no lerp rounding).
- Pointer games never leave the free floor span they started from (keep-out).
- The paw's look is handed to the band as a pointer target (the band is PR A's controller).

## 9. Open questions (owner)

1. Resolved (owner, 2026-12-16): safeguard (f) is edge-triggered as built: only a new
   transition into a non-idle state, or the remote view turning on, shrinks the wall.
2. Vsync stepping of the giant's idle activities (search, slow blink, roll…): keep (smooth, about
   7 % of JS) or step them at 33 ms?

## 10. Stage I3 of the owner's `mono-lock` (applied in c41d7e5)

Applied by the coordinator in `/etc/nixos` commit `c41d7e5` (the agent's run found the work tree
not clean, `M flake.lock`, and left it untouched): in the mono-lock section of
`/etc/nixos/home.nix`, next to the existing `keepOut` Bindings,

```diff
+                Binding {
+                    target: soosEyesLoader.item
+                    when: soosEyesLoader.item !== null
+                    property: "lockerHooks"
+                    value: true
+                }
```

and the same in the preview window with `soosEyesPreviewLoader`. The owner rebuilds.
Rollback: `sudo nixos-rebuild switch --rollback` (previous generation), source
`git -C /etc/nixos revert --no-edit c41d7e5`; with a dead locker on a locked session, switch to a
TTY and run `loginctl unlock-session`.

## 11. Hover pass-through fix (owner report, 2026-12-16)

Report: the locker's dot field that follows the pointer stopped following while the companion
module was loaded; only a click showed the dots, and they did not follow. Reproduced offscreen
with `qmltestrunner` (`tests/lock-eyes/qml/tst_lock_eyes_hover.qml`): a hover-enabled
`MouseArea` under the module got zero `positionChanged` and `containsMouse` false in band,
giant and companion modes. A control scene isolated the cause: Qt 6.11 delivers hover along one
parent chain, so any `HoverHandler` on an item above the locker (even with `blocking: false`)
hides hover from the locker; the module's `MouseArea` (`hoverEnabled: false`) was not the cause.

Fix: the module's `HoverHandler` is parented to `root.Window.contentItem` (the common
ancestor), `blocking: false`, its point mapped back with `root.mapFromItem`, a new
`pointerInside` restricted to the module's rectangle, and `Component.onDestruction` puts it
back under the module. Tests: `tests/lock-eyes/hover_passthrough.test.mjs` (static) and
`scripts/lock_eyes_hover_check.sh` (offscreen, fails on the old module, passes now).

Review MINORs in the same PR: `GIANT_SCAN_REACT_MS` is `T.scanLook`; the giant watchdog calls of
`step()` run inside its try; `unlocking()` steps at once outside the notch like `keystroke()`
(`tests/lock-eyes/review_minors_giant.test.mjs`).

## 12. Scan look cooldown (owner report, 2026-12-17)

After rebuilding #849 the owner saw the scan look replay in a loop: the host restarts its face
scan in cycles, and each restart was a new transition into `scanning`. `moods.mjs` now grants a
scan look only once its cooldown is over: `T.scanCooldown` (12 s) from the start of the previous
look, doubled at each look granted while cycling, up to `T.scanCooldownMax` (5 min), and reset
after `T.scanCooldownReset` (60 s) out of `scanning`. The 12 s first cooldown keeps the existing
`scan_window` contract (a new transition 14.5 s after a look looks again). The giant's feed edge
(safeguard (f)) ignores a scan restart inside the cooldown, decided in the same step from the
band's `scanQuietUntil`, so LEY48 still shrinks the wall in the same step on a real new scan.
New test: `tests/lock-eyes/scan_cooldown.test.mjs` (a scan restarting every 6 s for 10 minutes
looks at most 9 times; the first scan after a quiet minute looks at once).
