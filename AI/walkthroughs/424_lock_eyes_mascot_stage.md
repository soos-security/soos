# Walkthrough 424 — Lock-screen mascot, PRs B0 and B1a: the padlock companion stage

GitHub #840 (Linear SOOS-63). Branch `feat/lock-eyes-mascot`, rebased on `main` with PR A
(`02fa63ef`, walkthrough 423). Spec `AI/architect_spec_lock_eyes_mascot.md` revision 4, plan
evaluation `5e0f2fad`, red contract `23703c61` with the LEY58 addendum `9932d4ab`
(`AI/tester_contract_lock_eyes_b1a.md`), audit `AI/auditor_constraints_lock_eyes_b1a.md`
(CLEARED, constraints 1 to 41, gate G1 satisfied by the addendum). Matrix LEY20–LEY22, LEY26,
LEY28–LEY33 and LEY58. Follows walkthrough 423.

## 1. What the owner asked

The band of PR A becomes a polymorphic mascot (rulings M1–M10, O1–O5 of 2026-12-14): the fifth
poke peels the notch off into the "Classic" padlock (no mouth, a plain white shackle), which lives
at the bottom of the screen, can be dragged, shaken, thrown and put back near the top, and keeps the
locker's field, status, clock and buttons clear. B0 ships the reference mockups; B1a ships the stage
without limbs (B1b adds them), with the paint discipline that PR A had to learn (§9.5).

## 2. B0: the trimmed reference mockups (constraint 37)

`AI/reference/lock_eyes_mascot_v27.html` and `AI/reference/mascot_forms_v14.html`, copied from the
maintainer's handoff folder with the header "Reference mockup for GitHub #840 — not shipped, not
loaded by any code; the spec wins on conflict". Removed: the font links (preconnect included), the
sunglasses expression with its button, help row, dot classes and `shadesGeom`, the window key
listener (Konami sequence and the `G` toggle; the help row no longer mentions `G`), the Tall, Chunky
and Slim candidates; the form study's shape case is now `loupe`. Both scripts still parse
(`node --check`), 241 KB and 47 KB. Docs only, not packaged or referenced.

## 3. The measurement spike first (§9.5, constraint 32)

`scripts/lock_eyes_paint_bench.sh` (first developer commit) runs one quickshell 0.3.1 / Qt 6.11
process per scenario, offscreen with the software scene graph, `QT_SCALE_FACTOR=2` on a
1280 × 800 window (2560 × 1600 device pixels), PR A's isolation (display variables removed,
`HOME` and XDG directories in a `mktemp -d`, 10 s cap), and samples the process CPU time from
`/proc/<pid>/stat`. Figures on this host (30 fps requested; the arc scenario only reached 13.6 fps):

| Scenario | CPU of one core | Derived |
|---|---|---|
| idle window | 0.2 % | — |
| 1,000 arcs per paint (400 × 400 canvas) | 91.5 % at 13.6 paints/s | `k_arc` ≈ 63 µs per arc (one 1,000-disc path) |
| 1,000 `drawImage` stamps of a `CanvasImageData` | 21.8 % | `k_stamp` ≈ 5.2 µs, under the 10 µs gate: no return to the architect |
| one 200 × 200 sprite blit under rotation | 12.2 % | ≈ 2.0 ms per blit |
| `clearRect` 200 × 200 (400 × 400 canvas) | 6.2 % | `k_px` + small upload ≈ 2.1 ms per paint |
| 1 × 1 paint, whole-surface canvas (4.1 MP) | 32.5 % | `k_up` ≈ 10.8 ms per paint (≈ 2.6 ns per device pixel) |
| the same on 2.1 MP | 23.0 % | ≈ 7.7 ms per paint |
| whole surface with `canvasSize` at half | 83.2 % | ≈ 27.7 ms: the software renderer scales the image, so the allowed mitigation is worse here |

`getImageData(0, 0, 20, 20)` returns 20 × 20 at scale 2, and `drawImage` of a `CanvasImageData`
works on this engine; the painter always passes the destination size, so it is right either way.

**Q6 (whole-surface companion canvas), re-asked with these figures.** `k_up` × the companion paint
rates exceeds every §9.4 companion budget on this setup: 2 paints/s resting ≈ 2.2 % (budget 1.5 %),
15 fps ≈ 16 % (budget 5 %), 30 fps airborne ≈ 32 % (budget 15 %), from the upload alone. The
red contract's two whole-surface assertions are kept (owner default), no test is edited, and the
reduced `canvasSize` mitigation was measured and rejected (worse offscreen). The real locker uses
the GL scene graph, where the cost is a texture upload instead; E-LEY6 decides.

## 4. B1a: the stage (core)

New modules (2,234 lines, more than the ≈ 1,000 target because the paint discipline lives here too):

- `core/gesture.mjs`: the bounded queue (32; a move replaces a trailing move; overflow drops the
  oldest move, then the oldest press–release pair, never a lone press or release; `dropped`
  saturates; only press, release and cancel ask for a step) and the gesture machine decided on
  release (a tap on the notch pokes in its release step; travel over 6 px is a cancelled tap; a press
  during a gesture cancels it; cancel drops a held walker with zero velocity). The event clock uses
  only the events' own `t`: deltas clamped to [1, 1000] ms; a non-finite `t` is previous + 1, and a
  non-increasing `t` lands 1 ms after the previous event and becomes the new reference (a drag
  delivered in one late step keeps its speed).
- `core/shape.mjs`: `{cx, y0, wt, wb, h, rt, rb}`, `lerpShape` clamped to the §4.1 bounds for any
  `t`, analytic `insideShape` (trapezoid plus rounded corners).
- `core/padlock.mjs`: `PAD`, `PAD_W`, `COMPANION_SCALE`, the three shackle springs (4 sub-steps,
  reduced = a steady pose).
- `core/pointer.mjs`: the velocity estimator (≤ 32 samples, ≤ 1.5 s); throws use the last 100 ms.
- `core/walker.mjs`: wobble (620 ms) → fall (gravity 3.2 H, `pk` and the scale over 500 ms, the
  shackle after `pk` 0.55, wall bounces, airborne ≤ 6 s) → impact → stunned → ground (limbless:
  every landing is an impact in B1a); held (approach k 22, also by the events' clock), shake
  (dizzy + 0.2, annoyed + 0.05 per reversal), throw (clamps 4 W, 8 U, 14 rad/s), tap → `poked`,
  release above 34 % → fly home (pack, crouch, jump, spread into the notch; `pk` monotonic, the
  back-out overshoot on the scale only).
- `core/brain.mjs`: mood, the weighted pick with the history penalty, stand / walk (hop, no legs) /
  sit / look / home (weight 0 before 40 s on the floor, then 0.07 + 0.004 (s − 40)), and the free
  floor spans outside the keep-out rectangles. A walker standing in a rectangle walks off it once a
  poke or the landing grumble is over (well inside the 3 s grace); with no free span, or none reached
  within 10 s, it flies home (constraint 24's fallback).
- `core/stage.mjs`: `createStage` (own rng `seed ^ 0x9e3779b9`), `stageTick` (the fall request,
  then the events in order, then ≤ 4 sub-steps of 25 ms; returns the band's input with `pokes`),
  keep-out validation (first 4, copied, invalid dropped, kinds, central default), geometry, hit test,
  pacing (33 / 50 ms; ≥ 66 ms once capped), the stage watchdog (5 slow → 15 fps, 5 more → home at
  once), `inspectStage`; `takeFallRequest` replaces the stub in `index.mjs`.
- `core/stagepaint.mjs`: `paintStage` (full arcs; ends with a `clearRect` of every keep-out
  rectangle) and the LEY58 discipline below.

## 5. Paint discipline (R1–R7) and the deviations it needs

- **Exact sprites.** The walker is drawn at whole surface pixels and at quarter turns
  (`setTransform` entries 0 and ±1). A sprite captured with `getImageData` (after an arc render, or
  from the canvas when the last pose is intact and clear of keep-out rectangles) and blitted with
  `drawImage` under the quarter turn between two poses lands every pixel centre on a sprite pixel
  centre, so the partial path equals `paintStage` exactly (R7), also airborne (R4). The physics keep
  a continuous rotation (landing classes, spin); **only the drawn rotation is quantised**, so the
  wobble and the drag tilt are not drawn. This is a visual deviation from the mockup's smooth spin
  for the owner's E-LEY5 look check.
- **Morphs as silhouettes.** While the outline morphs (the fall's notch → padlock, the shackle
  growing, the flight home) the body is drawn without its dim dots: the outline, the lit eyes
  without halos and a solid white shackle, at most 15 fps. The dots return when the form settles.
- **Plans.** `planStage` returns null for an unchanged frame; a full plan only on a fresh canvas
  (mode switch, `invalidateStagePaint`) or a look change (alarm red); else the old and new walker
  boxes on the `pixel` grid (merged when they overlap), or up to two boxes around changed eye dots of
  a static walker, grown until no drawn dot crosses an edge and kept inside the body. Calm states
  (stand, sit, look) paint ≥ 100 ms apart and hold ≤ 8-dot changes up to 500 ms; the other floor
  states paint at most 15 times a second (added after the stage measurement, §7); airborne states
  and a drag follow the step rate. Every box ends with a `clearRect` of the keep-out parts it
  touches.

## 6. QML (`LockEyesEyes.qml`)

One `Canvas`, one `MouseArea`, one `HoverHandler` (PR A items unchanged); PR A's `onClicked` is
gone. `onPressed` starts with `mouse.accepted = false`, maps to surface coordinates and accepts only
`Core.stageAccepts(...) === true`; the four handlers enqueue `{type, x, y, t: Date.now()}` and step
only when `pushPointerEvent` asks. The Canvas and `MouseArea` rectangles come from
`stageCanvasRect` / `stageHitRect`, applied from `step()`, which is not re-entrant (one extra step
at most). `step()` keeps PR A's `Core.tick` → `Core.faulted` → `Core.frame` order (the band frame is
built only while the band shows), plans the stage, and requests a paint only for a plan. `onPaint`
paints the band in "notch" mode as PR A; in "companion" mode `paintStage` or `paintStagePartial`,
`stageDone`, the band's own cost to `reportFrameCost`, `faulted`, the stage cost to
`reportStageCost`, `stagePaints`, and a `Qt.callLater(root.step, 0)` when the stage watchdog
changed the mode inside the paint. Hooks are single `try` blocks; `keystroke()` restarts the
one-shot `keyBackstop` Timer (1 s, giant only) and steps when the stage is out. `fault()` drops
the stage (sprites included) and stops the backstop. `debugFall()` is gated on `probe === true` and
only enqueues five taps. New properties: `keepOut`, `lockerHooks` (no effect in B1a), `probe`.

## 7. Evidence

- `time scripts/lock_eyes_tests.sh`: 196 tests, 196 pass (71 of them the mascot suites), **14.3 s** wall
  (user 52 s) on this host, under the 45 s budget.
- `CARGO_TARGET_DIR=…/soos/target nix develop --command cargo test --locked -p soos-invariants
  lock_eyes`: 24 passed (13 `lock_eyes_contract`, 11 `lock_eyes_mascot_contract`).
- `scripts/lock_eyes_qml_check.sh` (PR A): ready. `scripts/lock_eyes_mascot_qml_check.sh` (new,
  run by `./save.sh`): ready on quickshell 0.3.1 / Qt 6.11 after the fall, 31 stage paints, the
  Canvas around the companion (since §10; at first the whole surface), the walker on the floor, not faulted.
- Node bench (informative, constraint 2): `stageTick` mean 2.4 µs, worst 0.60 ms over a 2 min
  companion run at 2560 × 1600; `stageFrame` worst 4.4 ms (a grid rebuild at a form change);
  `planStage` + `stageDone` worst 0.44 ms.
- Offscreen stage CPU, `scripts/lock_eyes_paint_bench.sh --stage` (scale 2, software scene graph,
  over eyes off 0.0–0.1 %), two runs:

| Mode | Measured | Stage paints/s | §9.4 budget |
|---|---|---|---|
| notch (band only) | 5.8–6.6 % | 0 | PR A (host +0.6 %) |
| companion resting | 3.3–4.5 % | 1.5 | ≤ 1.5 % |
| companion active | 12.6–16.3 % (20 % before the 15 fps floor cap) | 7.7 | ≤ 5 % |
| companion airborne | 38–41 % | 20 | ≤ 15 % transient |

  Every companion mode is over budget offscreen; the per-paint cost (≈ 11–20 ms of whole-surface
  image work in the software renderer) dominates, not the arcs. This is the Q6 question with
  figures; E-LEY6 on the GL host is pending.
- Greps (constraints 33, 34): no `Process`, `Image`, `Text`, `FontLoader`, URL, `Clipboard`,
  file API, `Loader`, `Behavior`, animation, `ShaderEffect`, `layer.enabled`, sound or `console`
  token in the module and the new core modules; no `Qt.Key_`, `Keys.` or `focus:`; no `...`,
  `flat(`, `fromEntries`, `replaceAll` or `??` in the new modules; the probe scripts contain no
  `Process`, `paplay`, `pw-play`, `loginctl`, `hyprctl`, `swaymsg` or `WAYLAND_DISPLAY=`.

## 8. Not done here (owner-gated or later PRs)

- Stage I2 of §16 (the owner's `mono-lock` keep-out wiring) is **not applied**: `/etc/nixos` has
  uncommitted owner changes, and the stage is a separate, owner-gated step (constraint 38). No
  `mono-lock` diff exists for this walkthrough.
- E-LEY5 (look and feel, including the quarter-turn rotation and the morph silhouettes) and E-LEY6
  (budgets) on the owner's host; the PR A follow-ups the owner waived (asleep visible run, E-LEY2,
  E-LEY0 live).
- B1b (limbs, landings with limbs, sit and look poses), B2, B3, C. The shackle unlock springs exist
  and are tested, but the walker uses them only from B2 (joy reactions).

## 9. Recovery (constraint 40; agents never run these)

If a broken locker scene ever leaves a locked session with a **dead** locker: switch to a text
console, run `sudo nixos-rebuild switch --rollback` (previous generation), then restart the locker
service from that console as the owner (`systemctl --user -M <owner>@ restart mono-lock`; the
previous scene relocks from its state file, which `allow_session_lock_restore` permits), and unlock
with the password. `loginctl unlock-session` only helps while the locker still runs.

## 10. Q6 ruling: the companion Canvas follows the companion (2026-12-15)

Host window bench (`scripts/lock_eyes_paint_bench.sh --window`, run by the owner on Hyprland,
eDP-1 2560 × 1600 at scale 1.6, over eyes off at 0.2 %): band 2.7 %, resting 1.6 %, walking
11.2 %, airborne 17.7 % (in flight 17.6 %). **Owner ruling of 2026-12-15**: only the two
whole-surface assertions may change, so that the companion Canvas covers the companion's area and
follows it (migration recorded in `AI/tester_contract_lock_eyes_b1a.md`, spec revision 5).

- `stageCanvasRect` in "companion" mode: a square around the walker's drawn box plus 24 px on
  each side, its side on a 32 px step, clamped to the surface; it moves only when the box leaves it
  (4 px inside) and shrinks only below 3/4 of its side. A change marks the canvas content as moved.
- `planStage` after a move: one or two boxes (the last walker box and the whole new rectangle),
  never held back; the partial path blits the cached sprite (capture from the canvas is refused
  after a move). A resize still goes through `repaintAll()` (a full paint).
- `paintStage` and `paintStagePartial` take the Canvas origin (optional, 0 in the Node tests):
  every `setTransform` subtracts it and `getImageData` reads Canvas pixels; the QML passes
  `canvasX`, `canvasY`. Keep-out and box clears stay in surface coordinates through that
  transform. The `MouseArea` and its hit test are unchanged.
- Check: a Node emulation of the moving Canvas (moves keep the pixels, resizes start blank)
  painted 634 frames of a fall and a throw loop with 185 moves and equals a full paint in Canvas
  coordinates every time. Node suite 196/196; both probes ready (the mascot probe now checks a
  Canvas smaller than the surface around the walker).
- Offscreen re-measure, `--stage` (scale 2, software scene graph): resting 2.4 % (was 3.3–4.5),
  active 5.1 % (was 12.6–16.3), airborne 21.7 % (was 38–41); `--window` self-check offscreen at
  scale 1: band 3.2 %, resting 1.0 %, active 3.3 %, airborne 4.4 %. E-LEY6 on the host is next.

## 11. Candid review 797e27d6 (CHANGES_REQUESTED) and the host E-LEY6 figures

Host window bench (owner's Hyprland, eDP-1 2560 × 1600 at scale 1.6, `--window`, eyes off 0.2 %),
after §10:

| Mode | Over eyes off | §9.4 budget |
|---|---|---|
| band only | +2.6 % | PR A |
| companion resting | +1.0 % | 1.5 % |
| companion walking | +5.7 % (before the fix below) | 5 % (merge gate) |
| companion airborne | +9.9 % | 15 % transient |

- **Walking (MAJOR):** `ACTIVE_PAINT_MS` 66 → 80 ms. With 33 ms steps a walker now repaints every
  third step (about 10 per second) instead of every second step (15 per second), a third fewer
  uploads while walking. Offscreen `--stage` at scale 2, two runs: active 3.9 % and 7.2 % (noisy,
  it also holds the landing and drag samples; 6.9–7.2 stage paints/s), resting 1.5–1.8 %, airborne
  20.2–20.7 %. The owner reruns `--window` on the host.
- **Why the bench band is +2.6 % and PR A's preview +0.6 %:** the bench scene. Loading PR A's own
  `LockEyesEyes.qml` (main `02fa63ef`) in the same bench offscreen gives a band of 2.7–3.9 % (eyes
  off 0.4–0.6 %), the same order as this branch's 3.9–4.7 % (eyes off 0.0–0.1 %); turning the
  bench's 10 Hz state log off changed nothing (4.0–4.6 % against 4.1–4.4 %). In the bench the band
  is rebuilt when the eyes turn on and measured from then on, awake at 20 fps for the whole
  window after a full first paint; the preview figure was a settled band. The branch's own step
  (the stage tick and the rectangles) may add up to about 1 % offscreen, within the run-to-run
  noise.
- Dead `"chunky"` branches removed from `AI/reference/mascot_forms_v14.html` (it still parses).
- New test `tests/lock-eyes/mascot_canvas.test.mjs` (`LEY30 T-CANVAS`) pins the §2.3 follow rule;
  the tester contract records it and that the Q6 edits landed in `a66e9a88` (owner, 2026-12-15).
- Node suite 197/197; `soos-invariants lock_eyes` 24/24 on a fresh test binary.

## 12. Host E-LEY6 on a fully visible window, two host bugs, owner rulings (2026-12-16)

Runs 1–5 were invalid (window hidden, off-screen, or the session locked). The first fully visible
run (floating, pinned, moved by the monitor's layout offset 684,438) measured over eyes off 0.1 %:
band +2.9 %, resting +1.1 %, walking +7.2 % (budget 5 %), airborne +10.5 %.

- **Walking:** the 352 px square Canvas uploads its whole image on every walking paint. The margin
  went from 48 to 24 px (a 288 px square, 67 % of the area). A rectangle per side was tried first:
  walking +5.0 %, but every throw and every quarter-turn spin resized the Canvas (92 resizes a
  minute in the Node throw loop, 0 with a square), and a resize reallocates the image: airborne
  doubled to +20–24 %. The square keeps 0 resizes.
- **Host bug 1, cut padlock (seen by the owner):** Qt's `getImageData` reads the Canvas image in
  device pixels. At scale 1.6 a logical capture box held only the top-left 1/1.6 of the padlock, and
  every blit of that cached sprite showed a cut companion. Reproduced in an offscreen Qt scene at
  `QT_SCALE_FACTOR=1.6`. `capture` now reads the box scaled to whole device pixels.
- **Host bug 2, blurred dots:** drawing that device-pixel data into a logical destination box made
  Qt shrink and re-enlarge it, so every dot became a ring. `blit` now draws the data at its natural
  size under the pose scaled by 1 / ratio, which maps it one to one onto device pixels (checked in
  the same Qt scene, quarter turns included). New test `tests/lock-eyes/mascot_hidpi.test.mjs`
  (scales 1, 1.25, 1.6, 2) fails on the old code and passes now; the Node rasters run at scale 1,
  which is why the suite missed both.
- **Host bug 3, ghost eyes (seen by the owner: four eyes and a cut shackle):** the shortcut
  that captures "the sprite still on the canvas at its last pose" ran after the Canvas had moved,
  when its old pixels had moved with it, and cached a shifted mix that every later blit showed.
  A plan after a move is marked `moved` and never reads the canvas before repainting it.
- **Host bug 4, slivers and faint lines:** at scale 1.6 a Canvas on a whole logical pixel sits on
  a fractional device pixel (713 × 1.6 = 1140.8), so clears and blits landed mid-pixel and old
  edges survived as antialiased slivers; and the lit dots' halo (1.9 dot radii) reached past the
  walker's box, so old halos were never cleared. The Canvas origin and the walker's pose are
  snapped to the device grid, the Canvas side step is the smallest multiple of 32 px that is
  whole in device pixels (160 at 1.6, 32 at 1, 1.25, 1.5 and 2), and the clear and capture boxes
  grow by the halo plus one pixel.
- **Host bug 5, clipped companion in flight:** with `Canvas.Cooperative` Qt applies a new item
  position at once but shows the new image a frame later, so a Canvas moved every frame showed
  the companion clipped and offset. The Canvas item now sits at `shownX`/`shownY`, the origin of
  the last paint, applied from `onPainted`.
- Bugs 3–5 were found with rapid on-screen captures of the window bench (the offscreen software
  renderer is synchronous and showed none of them), and checked fixed the same way; a Node replay
  on a retained raster that moves with the Canvas shows zero leftover pixels against a fresh paint
  over 6,400 walking and throw frames. `mascot_hidpi.test.mjs` pins the device-pixel reads, the
  1:1 blits, the device grid and the no-read-after-move rule.
- **Owner rulings of 2026-12-16:** the floor states paint at the 30 fps step rate (smooth walk)
  and the active budget becomes +15 %; ship this base now, limbs and the library follow.

Final host run (same placement, final code):

| Mode | Over eyes off | §9.4 budget |
|---|---|---|
| band only | +3.2 % | PR A |
| companion resting | +0.9 % | 1.5 % |
| companion walking (30 fps) | +10.9 % | 15 % (owner ruling) |
| companion airborne | +10.0 % | 15 % transient |

Integration stage I1 + I2 into the owner's `mono-lock` (`/etc/nixos/home.nix`, spec §16): the
owner's uncommitted changes were first committed locally as `5b94bc3` (owner's choice), then the
stage as `6a3e21f`: part A (feed Loader, `soosEyes`, `soosEyesItem`), the three guarded hooks as the
first statements of `key`, `fail` and `succeed`, part B (eyes Loader, feed, keep-out and
`soosEyesItem` Bindings) on the lock surface (main screen only) and in the preview window
(`soosEyesPreviewLoader`, `soosPreviewFace`), and `soosKeepOutRects()` / `soosKeepOut` in `Face`
(field, clock, centre column, bottom row). Module path `${pkgs.soos}/share/soos/quickshell/SoosLockEyes`.
`nix-instantiate --parse` passes; the extracted scene, probed offscreen with `MONO_LOCK_PREVIEW=1`
and a temporary HOME whose feed reports `eyes:124`, stays alive 10 s with no QML error, like the
unmodified scene. The preview's `Process` items run nothing that locks, unlocks or plays sound.
Rollback: `sudo nixos-rebuild switch --rollback`; source: `git -C /etc/nixos revert 6a3e21f`; a
dead locker on a locked session: a TTY, then `loginctl unlock-session`.

