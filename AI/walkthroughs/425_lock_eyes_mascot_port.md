# Walkthrough 425 — Lock-screen mascot: the mockup ported as is, on a GPU dot renderer

GitHub #840 (Linear SOOS-63). Branch `feat/lock-eyes-mascot-port`, from `main` at `f20e2b0f`
(PR B1a, walkthrough 424). Spec `AI/architect_spec_lock_eyes_mascot.md` revision 7. Follows
walkthrough 424.

## 1. What the owner asked

"Just port the mockup onto the lock screen", same quality, copy-paste: the padlock companion of
the owner-approved mockup (`AI/reference/lock_eyes_mascot_v27.html`, class `Walker`, and
`mascot-forms-v14-padlock.html` for the Classic form) with its limbs, arm rule, poses, gait, the
whole behaviour library, props, particles, soos reactions, tilt, squash, spins, breathing, glances,
z's and stars, with its logic, constants, timings and weights unchanged. A first port
(`feat/lock-eyes-mascot-life`) rewrote the mockup into about 6,000 lines of sprite caches to make
the QML Canvas cheap; it looked wrong on the host (detached limbs, low eyes) and cost 18 to 99 %
of a core. It is not reused.

The constraint that decided the design: QML's Canvas rasterises on the CPU. On the host (scale
1.6), 1,300 moving dots with their glow at 30 fps cost 89 % of a core on a `Canvas.Image`, 90 % on
a `Canvas.FramebufferObject`, and 7.8 % as one QtQuick `Image` item per dot sharing one texture
(GPU batched; still dots cost nearly nothing).

## 2. The port (`core/mascot_walker.mjs`, `core/mascot_eyes.mjs`)

`mascot_walker.mjs` is a mechanical conversion of the reference's helpers (`GLYPHS` to `inPoly`)
and of the whole `Walker` class (about 1,900 lines). The converter only makes the edits the core's
static rules (`tests/lock-eyes/static.test.mjs`) require, listed in the file's header:
`Math.random()` becomes `RND()` (the companion's seeded stream), `performance.now()` the injected
step time, `new Path2D()` the recording `newPath()`, `ctx.fillText(` `ctx.glyph(`, `a ?? b`
`(a != null ? a : b)` with the same laziness, and the two object spreads `Object.assign`. Nothing
else changes; the lock screen's additions live in a subclass (§4).

`mascot_eyes.mjs` is the part of the mockup's `EyeSim` the companion uses while it is out: the
mood reactions, gaze, blinks, lids, the eye springs, `eyes()`, `classifyMapped()` and
`classifyEye()`, ported line by line. Left out: the band's own drawing and scan effects (the band
of PR A keeps them), the notch paw swipe and the giant wall (later PRs), the pokes (PR A) and the
sunglasses egg (owner ruling R3). The mockup's global `G` (reduced motion, the pretend time, the
wrong-password streak) is per instance, filled from the lock screen.

## 3. The renderer

- **Recording context** (`core/mascot_canvas.mjs`). The mockup's `render`, `drawBody`, `raster`
  and `drawExtras` run unchanged against it. It keeps the transform stack (save, restore,
  translate, rotate, scale, setTransform), `fillStyle`, `globalAlpha` and paths; every `fill` of
  arcs becomes a group of dot records (centre, radius, colour, alpha, transform), a polygon fill
  or stroke a polygon record (the body plate), `glyph` a text record. Bounded: 16,000 dots,
  512 groups, 8 polygons, 16 texts a frame.
- **Planner** (`core/mascot_plan.mjs`). It places the records in three frames: the back (the
  ground shadow and the limbs behind the body), the body (its plate and dots, rotated with it)
  and the front (limbs and props in front, particles, extras, the "z"). The back and front frames
  sit at the walker's grid origin (the `raster` call reports it), the shadow on the floor, and the
  body's dots in an offscreen picture of the body: a walking companion moves a few items, not its
  dots. Each fill goes to a pool: a direct pool (one opacity per dot) or, for a translucent fill
  whose circles overlap (every glow), a layer pool rendered offscreen at full opacity and
  composited with the fill's alpha, so the glows are lit once, as a canvas fill does. A dot that
  stays where it is keeps its item (a hash of positions on an eighth of a pixel), only changed
  properties are written, and a pool whose dots did not change is skipped.
- **Items** (`LockEyesEyes.qml`). One `Image` per dot, created on first use and reused, of a disc
  texture generated once as a PNG `data:` URL (`core/mascot_texture.mjs`: nothing to install, no
  second Canvas), the plate a `Shape` (`PathMultiline`, curve renderer), the "z" a `Text`. The
  Canvas stays the band's (its invariants unchanged) and hides while the companion is out.
- **Faster rasterisers** (`core/mascot_fast.mjs`). The mockup's per-dot loops run about twenty
  times slower in the locker's JavaScript engine than in a browser: `raster` tests every cell of
  the limbs' box against every shape, `drawBody` classifies every body cell against both eyes and
  rebuilds the shackle through a `Map`. Their twins draw the same dots with less work: each convex
  shape scans its own rows, the body's cells are kept while the outline is the same and only the
  cells near the eyes are classified, the shackle's cells are marked on a grid and the body hides
  its own cells, and unchanged shapes and eyes reuse their last cells (keys rounded to a
  twentieth of a pixel, under a dot pitch). One difference that changes no pixel: every dim body
  dot is drawn, lit cells included, under the opaque lit dot. `T-PORT-FAST` compares both
  rasterisers on recorded frames.

## 4. Lock-screen plumbing and safety (`core/mascot.mjs`)

The QML takes the band's fall request (its fifth poke) before the stage of B1a can, so the stage
stays on the notch with its pokes, gestures and tests, and starts the companion instead. Each step
feeds it the band's mood (alarm, scan, wrong password or missed face, unlock) and streak, the
wall clock's minute and date eggs, the hover pointer and the pointer events on it (press grabs,
move drags, release throws or drops: the mockup's own `grab`, `pointer` and `release`), then runs
the mockup's update in sub-steps of at most 50 ms (as its frame loop clamps), renders and plans.
A subclass of `Walker` adds the rest, each line marked in the code:

- the grid origin reported to the renderer, and the faster rasterisers;
- the pointer games stay off (`pointerPlay` returns false: PR B3);
- keep-out: no dot, glyph or plate piece is drawn on a rectangle (the plate is cut around it); a
  walk never targets the far side of one; a companion standing on a blocked floor walks off it
  (runs when the free floor is far), or goes home when none is left; leaning on a field it cannot
  reach becomes standing; the clock it climbs onto keeps its feet above the clock's rectangle
  (the mockup stands on its top 12 %);
- fail-safe: an exception faults the companion and the QML removes the module for the lock; a
  non-finite walker faults it; every loop is bounded; five slow steps cap it at 15 fps, five more
  send it home.

Pacing: 30 fps while it moves, 20 fps in a resting behaviour with nothing flying (as the band
rests); while it is out the companion alone sets the timer.

## 5. Tests

The 202 existing Node tests and the 25 `lock_eyes` invariants are untouched and pass. Where a
contract pins what the companion no longer uses (the single Canvas, `paintStage`, the stage
painter's partial path, the stage's walker), the old module stays in place and is still what the
contract checks; the QML keeps those calls for the stage. `tests/lock-eyes/mascot_port.test.mjs`
adds 12 tests: the recording context (transform, alphas, colours, polygons, texts), the planner's
frames and untouched dots, the plate cut, the texture, the faster rasterisers against the
mockup's on 60 s of frames, the library (28+ behaviours, 10+ props, the soos reactions), the flight
home, determinism with a seed, 15,000 fuzzed steps without a throw or a fault, keep-out (no dot,
glyph or plate on a rectangle over three minutes, a blocked floor left within 3 s), the pool caps
at the three densities, and the arm rule and the floor-limb rule on sampled frames.
`scripts/lock_eyes_mascot_qml_check.sh` now waits for the companion's dots; `scripts/uninstall.sh`
lists the seven new core files (LEY32).

## 6. Host measurement

`scripts/lock_eyes_paint_bench.sh --window` now drives the ported companion: eyes off, band,
resting (standing), walking, the throw loop (airborne) and a free run, with a field keep-out
rectangle, and floats, pins and centres its window on Hyprland (frames are not delivered to a
tiled test window). Measured unlocked (`LockedHint=no`) at scale 1.6:

| Mode | Run 2 (all modes, 30 s each) | Later single-mode runs |
|---|---|---|
| eyes off | 0.0 % | — |
| band only | 4.6 % | — |
| resting | 30.5 % (a keep-out escape kept it walking) | 17.4 % (standing, 20 fps) |
| walking | 39.2 % | 30.4–34.7 % |
| airborne | 43.4 % (in flight 42.4 %) | — |
| free run | 30.6 % | — |

An item-update-free variant measured 22.5 % walking: the JavaScript dominates. The later
optimisations (cached limb and eye cells, single-pass planning, the floor-anchored shadow, the
companion alone pacing the timer) were measured offscreen only, in quickshell's engine: the
core's own time per frame went from about 72 ms (first port, before the faster rasterisers) to
3.5 ms resting and 4.7 ms in a free run. The final host run was stopped at the coordinator's
request (the owner was working; no window may open on the desktop): the final host check is
pending and will be done by the coordinator.

The JavaScript dominates: with the item updates switched off, walking still cost about 22 % in
an early run; the mockup's full simulation and drawing per frame is the price of the port.

Coordinator's host check of `46531398`/`f403834d` (unlocked, 40 s a mode): eyes off 0.3 %, band
3.6 %, resting 18.4 %, walking 25.4 %, airborne 32.3 %, free run 25.9 %. Owner ruling of
2026-12-16: ship this quality; walking, airborne and free run become the budgets (≤ 27 %, ≤ 34 %,
≤ 28 %); resting is cut to about 5 % with no visible change (§8).

Captures: only offscreen ones (`grabToImage` at `QT_SCALE_FACTOR=1.6`, software scene graph):
standing, jumping jacks and the grow sequence cut by a field keep-out rectangle; limbs attached,
eyes in place, no residue. Host `grim` captures are pending with the host check.

## 7. Deviations from the mockup

- Drawing backend only: dots as GPU items, glows composited per fill, the plate a `Shape`; dots
  of unchanged shapes and eyes reused under a twentieth of a pixel of movement; an opacity step
  under 1/512 not written.
- Lock-screen safety: keep-out rendering and floor rules (§4); the climbed clock's platform at its
  top edge; leaning only on a reachable field; a far keep-out escape runs.
- Out of scope: pointer games (B3), the paw swipe and the giant wall (C).
- Pacing: 20 fps in resting behaviours.

## 8. Resting: draw only visible changes

At rest (standing, a dozing or sulking sit, asleep on its side, nothing flying) the mockup's
simulation still runs every 50 ms step with its own timings; `mascotTick` draws a step only when
the fast part of what it shows changed (gaze and its target, blink, lids, the eye shape
parameters, mood, expression, behaviour; rounded to 0.01), and otherwise every 200 ms for the
slow drifts (breathing moves the body at most 1.6 px a second, so a 200 ms step is under half a
device pixel; the limbs' settling springs). Looking around (a continuous sweep), a swinging sit
and the doze z's keep every step drawn. `T-PORT-REST` checks it: more than 100 skipped steps in
20 s of standing, 5 to 12 drawn frames a second, no gap over 200 ms, every blink step drawn, the
step rate unchanged. Offscreen in quickshell's engine (forced stand, 20 s): 3.74 ms a step and
20 drawn frames a second before, 1.68 ms a step and about 6.2 drawn frames a second after; the
item updates and the scene graph shrink in the same proportion. Host check pending
(coordinator).

The bench's `--window` placement moves only the bench window, by its address
(`movewindowpixel … ,address:`), never the focused window.
