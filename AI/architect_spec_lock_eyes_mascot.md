## Architect Spec — Lock-Screen Mascot: Fallen Companion and Giant Mode (GitHub #840, Linear SOOS-63), revision 4

> **Superseded** by ADR 2026-12-28 "The Lock-Screen Eyes Are a Fixed Bar" (GitHub #1045): the companion, the giant
> mode and the paw are removed. Kept as history; the hook and pointer fail-safe rules of sections 3.2 and 3.6 stay.

Branch `feat/lock-eyes-mascot`, based on `feat/lock-eyes-companion` (PR A, PR #842, not merged yet:
it waits on the owner host checks E-LEY0 to E-LEY4). Phase 1 output for the plan-evaluator,
tester, auditor and developer agents of the PRs after PR A. English only. Revision 3 (§15)
resolves every finding of `AI/plan_evaluator_report.md` (2026-12-14, 1 BLOCKING, 3 MAJOR,
16 MINOR); the body below is already revised. Revision 4 (§9.5, §15) folds in the paint-cost
lessons of PR A (merged as `02fa63ef`; fix `0d1d1697`): no-op paints, dirty boxes, coalescing,
and budgets derived from the measured cost model.

This spec **supersedes §6 (PR B outline) and §7 (PR C outline)** of
`AI/architect_spec_lock_eyes.md` (PR A spec, revision 2). Everything else of that spec, the PR A
code and its tests stay in force and unchanged: this spec only adds.

Inputs read: the PR A spec and its Phase 4 log, `AI/auditor_constraints_lock_eyes_a.md`,
`Docs/LOCKSCREEN_WIDGET.md` §14, ADR 2026-12-14 "Opt-In Lock-Screen Eyes Companion"
(`AI/DECISIONS.md`), matrix rows LEY0–LEY19, the PR A implementation
(`packaging/quickshell/SoosLockEyes/{LockEyesEyes,LockEyesFeed}.qml`, `core/*.mjs`), its Node
suite (`tests/lock-eyes/*.mjs`), `tests/invariants/src/lock_eyes_contract.rs`,
`scripts/lock_eyes_{tests,qml_check}.sh`, and the two owner-approved mockups (§0.3). The owner's
`mono-lock` locker (`/etc/nixos/home.nix`) was **read only** to learn its input and focus model
(§0.4); nothing of the owner's session or configuration was touched.

---

## 0. Owner decisions and facts

### 0.1 Owner rulings of 2026-12-14 (binding; supersede PR A spec §6 and §7)

| # | Ruling | Where honoured |
|---|---|---|
| M1 | The mascot is **polymorphic**: the **notch** (the lock-screen band of PR A), the **padlock** (its form whenever it moves on screen) and the **LED wall** (giant) | §2, §4, §7 |
| M2 | The padlock is the **"Classic"** form: square-ish body, plain white shackle with no shading, **no mouth** (eyes only) | §4.1 |
| M3 | **Unlock gesture**: the shackle springs up, makes a half turn around its left leg and ends flat | §4.2 |
| M4 | **The fallen companion is the padlock mascot**: the notch peels off, shrinks into the padlock, grows its shackle while falling, lands, then grows dotted IK arms and legs. **Climbing back**: it packs its limbs and shackle, crouches, jumps and spreads into the notch | §4.3, §4.7 |
| M5 | **Morphs interpolate shape parameters, never polygon points** | §4.1, LEY21 |
| M6 | **One arm rule**: arms attach to the body's side edges; everyday poses keep the hand outside the body with the elbow out; only true front gestures (clap, crossed arms, book, guitar, mug, facepalm, boxing, juggling, …) go over the body, switching layer only once the hand crosses the edge. **Legs are always behind.** Grounded poses never look like a spider: sitting = legs toward the viewer; fallen = on its side; at most two limbs on the floor | §4.5, LEY24 |
| M7 | **Behaviour library**: the large mood-driven, non-repetitive library of the mockup (sit, props, dizzy when shaken, varied throw landings, …). **Pointer games**: catch the cursor with a dotted trophy, pet, tickle, flinch, point/inspect, peekaboo, cuddle, notch paw swipe. **It rests most of the time** | §5, §6 |
| M8 | **Giant mode** is a full mode of its own that **never ends by itself**; entered only by **pulling the notch down like a blind** (rubber band; threshold about 35 % of the screen height or a flick, otherwise it springs back); left by **pushing the wall up** or a **double-click on the wall**; **only from the notch**, never from the companion on the floor; the LED wall is **pinned** and only the eyes and dots move; its own resting-heavy library (search, doze, cursor follow, cross-eyed, wink, ripples from clicks, …); **no auto-entry** | §7 |
| M9 | **Pokes on the notch react instantly.** The mockup v26 bug (the pull's pointer capture swallowed the poke) is fixed in v27 and is encoded as a test | §3.3, LEY47 |
| M10 | **Giant mode takes the whole screen and covers the password field; this is accepted.** Giant is not limited to an area and is not drawn under the auth UI. Mandatory safeguards (a)–(f) so the user can never be locked out — see §0.2 | §7.6 |
| — | Earlier rulings still in force: opt-in, off by default, GUI switch + config file only (R1); main monitor only (R2); no sunglasses (R3); never steal focus or keys from the password field; photosensitivity (WCAG 2.3.1 + the band-local rule, at most 3 flashes/s); reduced motion; frame pacing and CPU budget like PR A (owner CPU check on quickshell); nothing audible | §8, §9 |

### 0.2 Owner ruling M10 (2026-12-14): giant covers the field — resolved safeguards

Recorded as a **resolved owner decision**, not an open question. Each safeguard maps to a
mechanism and a test:

| # | Safeguard (owner) | Mechanism | Verified by |
|---|---|---|---|
| (a) | Keyboard focus never leaves the password field; typing reaches it while giant covers it | the module still has **no** focus, `Keys`, text item or `Shortcut` (PR A §5.7, unchanged); its single `MouseArea` never takes focus (a `MouseArea` press does not move keyboard focus in Qt Quick); the locker keeps owning keys | `test_ley15_qml_never_takes_focus_or_keys` (PR A, unchanged); new `test_ley55_*`; host check E-LEY9 |
| (b) | The first key press while giant is shown starts the shrink back to the notch (any key, Escape included), and that key still goes to the password field | the locker calls the content-free `keystroke()` hook on **every** key press, as the first statement of its key handler inside its own `try { … } catch (e) {}` (§3.6), so a throwing hook can never drop the key; the hook body is a single `try` block that only sets a bounded flag and, when the stage is not `"notch"`, runs `step(0)` (which catches), so the core starts the 400 ms shrink at once (§7.4). The module never sees or consumes the key, so the key reaches the locker's field unchanged. Giant mode can only be entered when the locker has declared the hooks (`lockerHooks: true`, §3.5): a locker that does not wire `keystroke()` never gets giant mode | Node `T-GIANT-EXIT`; `test_ley55_snippet_declares_hooks`; E-LEY9 |
| (c) | Unlock (password or face) is never delayed or blocked by giant mode | the module is not in the authentication path (PAM, the soos daemon and logind's `Unlock` are untouched); no hook is awaited; every locker-side hook call is wrapped in `try { … } catch (e) {}` and every hook body is a single `try` block that never throws (§3.6), so `succeed()` always runs to its end; `unlocking()` **removes the wall in the same step** (no animation) and a feed state other than idle starts the shrink | Node `T-GIANT-EXIT`; static `test_ley55_hooks_never_throw` and `test_ley55_locker_hook_calls_guarded`; E-LEY9 (an injected throwing hook still unlocks, on a broken preview copy) |
| (d) | Any exception, watchdog fault or feed loss removes the giant wall at once, as PR A's stop-on-fault | exception in step or paint → `faulted` (PR A path: canvas hidden, timers stopped, for the rest of the lock); giant watchdog → wall removed in the same frame (§9.3); feed loss → `eyes = 0` → the locker's part-B `Loader` deactivates and destroys the item | Node `T-GIANT-FAULT`; PR A LEY13/LEY15 unchanged; E-LEY9 |
| (e) | Giant mode never starts by itself | the only caller of `enterGiant` is the gesture core on a completed pull from the notch; no timer, brain pick, feed state, clock egg or key enters it | Node `T-GIANT-ENTRY` (24 simulated hours without pointer: never) and a static check |
| (f) | If the lock screen shows an auth error or prompt, it still renders above the wall, **or giant shrinks first** | **Chosen: giant shrinks first.** Triggers: `keystroke()` (owner ruling O3: typing on the keyboard deactivates giant), `passwordRejected()`, `unlocking()` (removal), a **new** transition into a feed state other than `idle` (`scanning`, `not_recognized`, `awaiting_intent`; owner rulings of 2026-12-16 and 2026-12-17: a long-running scan, and a host scan restart inside the scan-look cooldown `T.scanCooldown`, are not new), `remote_view` turning true. **Not the intruder alarm** (owner ruling O3): the giant reacts (red eyes, panic darting) and stays until a key press or an exit gesture. Also, the part-B `Loader` keeps its default `z`, so a locker overlay with a higher `z` (the §12 alarm vignette uses `z: 1000`) stays above the wall anyway | Node `T-GIANT-EXIT`; Docs §14 snippet; E-LEY9 |

Why "shrink first" for (f): "render above the wall" depends on each locker's z-order, and in the
owner's `mono-lock` the field, the status text and the clock are drawn **inside the same `Face`
item** as the background, under the last child where the eyes are loaded (§0.4); the module
cannot lift them above itself, and no test in this repository could prove it for every locker.
The intruder alarm is the one exception the owner chose (O3): the alarm vignette is a locker
overlay with `z: 1000`, so it stays above the wall, and any key press removes the wall.
Shrinking is decided inside the core from signals the module already receives, so it works for
every locker that wires the hooks, and it is testable in Node. The remote-view line is included
because it is a privacy notice the lock screen must keep visible.

### 0.3 Design sources (the mockups)

| File | Version | Content |
|---|---|---|
| `lock-eyes-v27-padlock.html` | v27, 3,151 lines | the lock screen: band, fallen padlock companion (`Walker`), giant mode (`startGiant`, `giantState`, `giantBrain`, `renderGiant`), pull gesture (`bindPointer`, `pullAmount`, `releasePull`, `pullView`), notch swipe (`updateSwipe`, `renderSwipe`) |
| `mascot-forms-v14-padlock.html` | v14, 548 lines | form study: the four padlock candidates (Classic chosen), parametric morphs (`shapeOf`, `padP`, `bandP`, `wallP`), the shackle unlock, the arm rule (`buildLimbs`) |

Durable copies: the maintainer's handoff folder (`handoffs/soos/mockups/`, outside the
repository). The session scratchpad copies are temporary. References below name **functions**,
not line numbers.

**Decision: commit a trimmed reference copy in its own docs-only PR B0, before B1a** (kept out of
B1's reviewed diff, plan-evaluator finding 14). Future agents (cloud sessions, CI-side
reviewers, the developer of PR C months later) cannot read the maintainer's home folder, and the
behaviour library, the IK, the pull and the giant brain are specified by that code far more
precisely than prose. PR B1's first commit adds `AI/reference/lock_eyes_mascot_v27.html` and
`AI/reference/mascot_forms_v14.html` with: the sunglasses expression, Konami listener and `G`
key removed (R3; keys are never read on a lock screen); the external font `<link>`s removed; the
three non-Classic padlock candidates removed from the form study; a header comment "Reference
mockup for GitHub #840 — not shipped, not loaded by any code; the spec wins on conflict". It is
not packaged, not imported, and not scanned by the module invariants (they read
`packaging/quickshell/SoosLockEyes/` only). Cost: about 280 KB of text in `AI/`, once. This
spec commit does not add it, to keep the spec diff reviewable. The trim also rewords the
magnifier so that no file says "lens" (§10 traps).

### 0.4 Facts established by reading the code (and the owner's locker, read only)

- F1. PR A's `LockEyesEyes.qml` is the last child of the main monitor's `WlSessionLockSurface`
  (part-B `Loader`, `anchors.fill: parent`), so everything it draws is **above** the locker's
  own items, except items with a higher `z` (the §12 vignette, `z: 1000`).
- F2. The owner's `mono-lock` `Face` item fills the surface, holds the keyboard focus
  (`focus: true`, `forceActiveFocus()`, `Keys.onPressed: root.key(event)`) and has a
  **full-surface `MouseArea`** (`hoverEnabled: true`, `onPressed: face.forceActiveFocus()`).
  Consequences: (1) a layer placed *under* the locker's content would never receive a press (the
  `Face` `MouseArea` accepts them all), so the mascot's input must live in the top layer (part B);
  (2) the field is drawn by `Face` itself, not by a `TextInput`, and keys reach it through
  `Face`'s focus; a press accepted by the mascot does not move that focus (Qt Quick `MouseArea`
  never takes keyboard focus), it only means `Face`'s `onPressed` does not run for that press.
- F3. PR A's tests pin, among others: exactly the two QML files `LockEyesEyes.qml` and
  `LockEyesFeed.qml`; exactly one `MouseArea` (`Qt.LeftButton`, `preventStealing: false`,
  `hoverEnabled: false`); exactly one `HoverHandler` (`Qt.NoButton`); exactly one `Canvas`
  (`Canvas.Cooperative`, `Canvas.Image`, `onPaint` calls `paintBand` in `try/catch`); no
  `TapHandler`, `DragHandler`, `PointHandler`, `WheelHandler`, `PinchHandler`,
  `MultiPointTouchArea`, `Flickable`, `Loader`, focus or `Keys`; exactly two `Loader`s in the §14
  snippet (feed and eyes) with a `Binding` for `feed`; T-STATIC's banned list on every
  `core/*.mjs` (it accepts additional modules: `files.length >= REQUIRED.length`); T-POKE: the 5th
  poke gives `expr === "squeeze"` and `fallRequested === true` in `Core.inspect`. **The design
  below keeps every one of these true; no PR A test is edited** (§10).
- F4. `fallRequested` is set by `core/moods.mjs` on the 5th poke (never in reduced motion) and
  never cleared; nothing consumes it yet.
- F5. Qt Quick facts the design relies on (quickshell 0.3.1 / Qt 6.11.1): a `MouseArea` that
  sets `mouse.accepted = false` in `onPressed` lets the press propagate to the items beneath and
  receives nothing more for that press; once a press is accepted, the `MouseArea` gets
  `positionChanged` and `released` even outside its own rectangle (the implicit press grab, not
  `grabMouse`), and `canceled` when another item steals the grab (`preventStealing: false`);
  a `Canvas` keeps its pixels between paints with `Canvas.Image`; `Context2D.clearRect` is in
  PR A's painter whitelist; `HoverHandler.hovered` turns false when the pointer leaves the item.
  The offscreen probe of each PR re-verifies the ones it uses (§11.3).
- F6. The mockup's walker canvas lies over the whole screen with `pointer-events: none`; its giant
  dims the screen with `rgba(0,0,0,0.9)`; its `G` key toggles giant mode; its "typing makes the
  giant look at the field". On a lock screen: no key is read (the `G` toggle is dropped), and
  typing shrinks the giant (M10 (b)).
- F7. Last walkthrough on the base branch: **423** (PR A).

---

## 1. Pull requests (each shippable and reviewable on its own)

| PR | Title (≤ 72 chars) | Content | Matrix |
|---|---|---|---|
| **B0** | `chore(lockscreen): add the trimmed mascot reference mockups` | docs only: `AI/reference/*.html` (§0.3) and their invariant, kept out of B1's reviewed diff | LEY32 (mockup part) |
| **B1a** | `feat(lockscreen): the padlock companion stage and gestures` | the stage (one canvas that switches band ↔ full surface), the pointer-event queue and gesture core (tap, drag, cancel), the pointer velocity estimator (`core/pointer.mjs` base), the QML input fail-safe, hook hardening, keep-out rectangles, the padlock form and shape-parameter morphs, the shackle, poke 5 → peel off / fall / land (limbless padlock), drop and climb home, a **minimal** brain (stand, hop-walk without legs, home), bounds, pacing, watchdog routing | LEY20, LEY21, LEY22 (shackle), LEY26, LEY28–LEY32 |
| **B1b** | `feat(lockscreen): IK limbs and the arm rule of the padlock companion` | grow phases, IK legs and arms, the arm rule, grounded poses, gait, drag / shake / throw / landings with limbs, sit and look | LEY22 (landing, grow), LEY23–LEY25, LEY27, LEY33 |
| **B2** | `feat(lockscreen): the padlock companion behaviour library` | the full mood-driven library (rest, fidgets, moves, tricks, the 15 props, throw reactions), soos-state reactions, the locker-rectangle extras (climb the clock, lean beside the field) | LEY34–LEY41 |
| **B3** | `feat(lockscreen): pointer games of the padlock companion` | pointer sense, catch with a dotted trophy, pet, tickle, flinch, point / inspect, peekaboo, cuddle, the notch paw swipe | LEY42–LEY45 |
| **C** | `feat(lockscreen): giant LED wall mode of the lock-screen mascot` | the pull-down blind, the pinned LED wall, its brain and library, every exit and safeguard of M10, the incremental wall painter, the poke-not-swallowed regression | LEY46–LEY56 |

Order: B0 → B1a → B1b → B2 → B3 → C. C depends on B1a only (stage, event queue, gesture core
and the pointer velocity estimator of `core/pointer.mjs`, which B1a creates and B3 extends with
the games); B2 and B3 may swap. "B1" below means B1a + B1b. Each
PR: its own Phase 2 contract file `AI/tester_contract_lock_eyes_<pr>.md`, its own auditor
constraints `AI/auditor_constraints_lock_eyes_<pr>.md`, a walkthrough (next free number at
merge), Docs §14 refreshed (new subsections 14.7 onward), matrix rows set to Passing or Pending.
Every PR is merged only after PR A.

Size targets (new `core/*.mjs` lines, tests excluded): B1a ≈ 1,000, B1b ≈ 900, B2 ≈ 1,600 (the library is
long but flat), B3 ≈ 700, C ≈ 1,300. If B2 passes 2,000 lines, split the props into B2b.

---

## 2. Architecture (all PRs)

### 2.1 Layers and files

Nothing new on the locker side except two optional `Binding`s (§3.5). No new QML file, no new
`Loader`, no second `Canvas`, `MouseArea` or `HoverHandler` (F3).

```
LockEyesEyes.qml  (unchanged role: controller + the only Canvas + the only MouseArea + HoverHandler)
  ├─ band controller   core/index.mjs createController   (PR A, unchanged)
  └─ stage controller  core/stage.mjs createStage        (new, owns mode: notch | companion | giant)
        ├─ core/gesture.mjs   pointer state machine (tap, drag, pull, double tap, cancel)
        ├─ core/shape.mjs     parametric outline (trapezoid params, lerp, analytic inside test)
        ├─ core/padlock.mjs   Classic constants, shackle springs (lift, half turn, rattle)
        ├─ core/ik.mjs        two-bone IK, spring limb targets with speed cap
        ├─ core/limbs.mjs     legs, the arm rule, grounded poses, layers
        ├─ core/walker.mjs    physical states (wobble … fly), drag / throw / land
        ├─ core/brain.mjs     mood (energy, annoyance, dizziness), weighted pick with history
        ├─ core/library.mjs   behaviours (B1: 5, B2: full); core/props.mjs, core/glyphs.mjs (B2)
        ├─ core/pointer.mjs   pointer sense and games (B3), core/swipe.mjs (B3)
        ├─ core/giant.mjs     giant geometry, phases, exits; core/giantbrain.mjs (C)
        └─ core/stagepaint.mjs paintStage (companion, pull, swipe), paintWall (incremental, C)
```

Every new module obeys PR A §5.1 unchanged (T-STATIC runs on all `core/*.mjs`): no
`Math.random`, `Date`, `performance`, timers, `Path2D`, DOM, I/O, `console`, `eval`; ES2016 plus
the verified Qt 6.11 features; no `async`, object spread or `??` (the mockup uses `??`, object
spread in `begin(type, now, extra = {})` with `...extra`, and `Path2D` everywhere: none may be
ported literally); time is the injected `nowMs`, randomness the stage's own `createRng(seed ^
0x9e3779b9)` stream (so the band's frame hashes of PR A's T-RNG are unchanged).

### 2.2 The stage controller

```js
// core/stage.mjs (pure; no I/O)
export function createStage({ seed, reduced, density, bandW, bandH, surfaceW, surfaceH })
export function stageTick(stage, band, nowMs, input)   // band = PR A controller; input below
export function stageFrame(stage, nowMs)               // pure snapshot for the painter
export function stageMode(stage)                       // "notch" | "companion" | "giant"
export function stageCanvasRect(stage)                 // {x, y, w, h}: band rect in "notch", else the surface
export function stageHitRect(stage)                    // MouseArea rect (§3.2)
export function stageAccepts(stage, x, y)              // press hit test (§3.2)
export function stageInterval(stage, nowMs)            // 33 | 50 | 66 | 100 | 0 (§9.2)
export function reportStageCost(stage, costMs)         // stage watchdog (§9.3)
export function bandVisible(stage)                     // false while the notch is the walker or the wall
```

`input` adds to PR A's tick input: `pointer` (as PR A), `pointerInside` (bool, from
`HoverHandler.hovered`), `events` (the pointer-event queue of §3.3a, consumed **in arrival
order** in one step), `keepOut` (§3.4), `lockerHooks` (bool, §3.5). PR A's
`pokes` input is **produced by the stage** (a tap on the band) and passed to the band's `tick`
in the same step.

Additive band export (no PR A behaviour change): `takeFallRequest(ctrl) -> bool` returns
`fallRequested` and clears it. T-POKE still reads `true` right after the 5th poke because the
stage consumes it in the following `stageTick`, after `Core.inspect` would run in the test.

### 2.3 The single Canvas switches geometry

- `"notch"` mode: the Canvas is exactly PR A's band rectangle and `onPaint` calls exactly PR A's
  `Core.paintBand(ctx, frame)`. PR A's cost, pacing and tests are untouched in this mode.
- `"companion"` / `"giant"` mode, and while a pull or a paw swipe is shown: the Canvas geometry is
  the whole surface (`stageCanvasRect`); `onPaint` calls `Core.paintStage(ctx, stageFrame)`, which
  draws the notch (via `paintBand` under a `setTransform` translation, when visible), the walker,
  particles and decor, or the wall.
- **Smallest covering rectangle** (revision 4): the Canvas covers only the active form —
  `"notch"`: the band; a pull: the band ∪ the blind's bounding box, height quantised to 1/8 of
  the surface (≤ 8 resizes per pull); a paw swipe: the band ∪ the paw's maximum-reach box (fixed
  per swipe); `"companion"`: a square around the walker's drawn box plus a 24 px margin, on a
  32 px step, or the smallest multiple of 32 px that is whole in device pixels (160 at scale
  1.6), with its origin on the device-pixel grid (revision 6: 48 px before; a rectangle was tried
  and resized the Canvas on every throw and spin), clamped to the surface, moved only when the walker leaves it (owner ruling on Q6 of
  2026-12-15, revision 5; a move repaints the whole new rectangle with blits); `"giant"`: the whole surface, with the canvas resolution capped
  (§9.5 W3). `paintStage`/`paintStagePartial` keep surface coordinates; the QML translates by
  `-rect.x, -rect.y`.
- The switch happens at most twice per transition (enter, leave), never per frame. Returning to
  `"notch"` shrinks the Canvas back, releasing its image (memory bound §9.4).
- **Cost routing** (finding 7): in `"notch"` mode `onPaint` reports step + paint to
  `Core.reportFrameCost` exactly as PR A. In the stage modes it reports only the band's own step
  cost (and the band sub-paint time returned by `paintStage`, 0 while the band is hidden) to
  `Core.reportFrameCost`, then reads `Core.faulted(ctrl)` (the order `review_fixes` pins), and
  reports the stage step + stage paint to `Core.reportStageCost`, so PR A's band watchdog never
  fires on wall or walker cost and the ladder of §9.3 runs first.
- `onPaint` keeps the `try { … } catch (e) { root.fault() }` of PR A around both calls; LEY15's
  Canvas assertions (`Canvas.Cooperative`, `Canvas.Image`, `paintBand` + `catch` in the block)
  keep holding.

Why one Canvas and not a second full-surface one: a second `Canvas` (or a new QML file holding
it) breaks `test_ley15_qml_input_items_are_bounded` (`canvases.len() == 1`) and `module_qml()`
(exactly two files), which are immutable contracts; the single resizable canvas costs nothing in
the default notch state. If host check E-LEY6 shows that resizing is too costly, the fallback is
a second `Canvas` and needs an owner-authorized test migration, asked only after measuring (ruling O4, §13).

---

## 3. Pointer input without focus, grabs or key handling

### 3.1 Items (unchanged count)

Exactly PR A's items: one `HoverHandler` (passive, `Qt.NoButton`) on the root item that fills
the surface, and one `MouseArea` (`acceptedButtons: Qt.LeftButton`, `preventStealing: false`,
`hoverEnabled: false`, no `onWheel`, `propagateComposedEvents` default). New in the
`MouseArea`: handlers `onPressed`, `onPositionChanged`, `onReleased`, `onCanceled` only, and
`enabled: band.visible && !root.faulted && root.stage !== null`. **No
`onClicked`, `onDoubleClicked`, `onPressAndHold`** (static test LEY29): every gesture is resolved
in `core/gesture.mjs`, which is what fixes the v26 bug class by construction (§3.3).

### 3.2 Geometry and pass-through

- The `MouseArea` rectangle is `stageHitRect(stage)`: the band's bounding box in `"notch"` mode
  (as PR A); the union of the band box and the walker's hit box (mockup `Walker.hit`: ±0.7 body
  width, from 0.75 body width above the body to two thigh lengths below it), clamped to the
  surface, in `"companion"` mode; the whole surface in `"giant"` mode and during a pull.
- `onPressed` (pinned, finding 4): the **first** statement is `mouse.accepted = false`; then,
  inside `try { … } catch (e) { mouse.accepted = false; root.fault() }`, the press is mapped,
  `Core.stageAccepts(stage, x, y) === true` decides acceptance, and an accepted press is
  enqueued (§3.3a). A throw therefore never leaves a press swallowed or grabbed.
  `onPositionChanged`, `onReleased` and `onCanceled` only enqueue (inside `try`, a throw →
  `fault()`); `onReleased` then calls `root.step(0)` so a tap reacts at once (M9).
- `fault()` also sets `root.stage = null` (no wall or walker geometry survives a fault; the
  `MouseArea` disables through its `enabled` binding); `rebuild()` (density, width, height,
  active) recreates the stage in `"notch"` mode.
- Accepted presses: `stageAccepts` accepts only a press on the
  notch outline (`insideModule`, as PR A), on the walker's hit box, or anywhere on the wall in
  giant mode. **Any other press is rejected and reaches the locker unchanged** (F5).
- An accepted press only grants the implicit press grab of that press. Nothing calls
  `grabMouse`, `forceActiveFocus` or sets `focus`; keyboard focus stays where the locker put it
  (F2). `preventStealing: false`: a locker gesture may still steal the grab; the core then gets
  `cancel` (§3.3).
- Coordinates are converted to surface coordinates (`mapToItem(root, …)`) before they reach the
  core; non-finite values are dropped (PR A rule).

### 3.3 Gesture state machine (`core/gesture.mjs`)

Constants (one source, `core/constants.mjs`, values from mockup v27): `PULL_TAP_PX = 6`,
`PULL_GO = 0.35` (of the surface height), `PULL_FLICK = 2.2` (surface heights per second,
measured over the last 120 ms), `PULL_RUBBER = 0.9` (rubber band `s = d·R/(d+R)`,
`R = 0.9 · surfaceH`), `PULL_FLICK_MIN = 0.05` (a flick also needs a travel of at least 5 % of
the surface height, finding 17), `DOUBLE_TAP_MS = 400`, `DOUBLE_TAP_PX = 12`,
`HOLD_TAP_MS = 220`.

#### 3.3a Pointer-event queue (finding 2)

- The QML appends `{type, x, y, t}` (`type` ∈ press, move, release, cancel; `t` = `Date.now()`
  at arrival, read in QML, finding 18) to a bounded FIFO `pendingEvents`, **capacity 32**.
  Overflow drops the oldest `move` first; if the queue holds no `move`, the oldest complete
  press–release pair is dropped and `droppedEvents` (saturating) is incremented; a lone `press`
  or `release` is never dropped. Eight pending events trigger an immediate `step(0)`, and every
  `release` and `cancel` does too, so the cap is never reached at human rates.
- `input()` hands the whole queue to the core and clears it; the core consumes the events in
  arrival order within one step. Time deltas between events come from `t`, never from the
  nominal `elapsedMs` (speeds of flick, throw, shake and pointer games stay right when the GUI
  thread lags): a non-increasing `t` becomes `previous + 1` ms and every delta is clamped to
  `[1, 1000]` ms; non-finite coordinates drop the event.
- `HoverHandler` positions keep PR A's single latest `pointer` plus the bounded velocity
  history of `core/pointer.mjs` (≤ 32 samples, ≤ 1.5 s, stamped with the same `Date.now()`).

| Press on | Release with travel ≤ `PULL_TAP_PX` | Travel > `PULL_TAP_PX` |
|---|---|---|
| notch (`"notch"` mode) | **tap → one poke, delivered in the same step as the release** | B1: nothing (the press is a cancelled tap); C: downward → **pull** (§7.1), upward → nothing |
| walker | tap within 220 ms and ≤ 6 px → `poked` (squash, frown) | **drag** (held, shake, throw on release) |
| wall (`"giant"`) | tap → ripple from the point; second tap within 400 ms and 12 px → **exit** (§7.4) | upward → **push up** (§7.4); downward → nothing |
| anything else | rejected in `onPressed` (§3.2) | — |

- The decision for a press on the notch is taken **on release, by the core**, never by a click
  handler: the pull's grab can therefore never swallow a poke (v26 bug, M9). Regression tests:
  LEY29 (B1) and LEY47 (C, with the pull enabled).
- `cancel` (grab stolen, item destroyed, surface lost): a pull springs back, a drag drops the
  walker where it is (`fall` with zero velocity), a pending tap is dropped (no poke).
- At most one gesture at a time; a press that arrives while one is active (impossible with one
  mouse; possible after a lost release) first ends the active gesture as a `cancel`, then starts
  (single pointer; `MultiPointTouchArea` stays banned).
- A release and the next press in the same step are processed in arrival order, so two taps
  within one frame interval are two pokes, and a release + press pair inside one step still
  forms a double tap.

### 3.4 Keep-out rectangles (companion only; giant covers by M10)

- Locker-supplied, optional: `keepOut`, an array of at most **4** rectangles `{x, y, w, h}` in
  surface coordinates (the field, the status line, the clock, anything else that must stay
  readable), passed by a `Binding` (§3.5). Entries with a non-finite, negative or zero size are
  dropped; more than 4 → the first 4. Named rectangles `fieldRect` and `clockRect` (B2 extras)
  are two of these, flagged by an optional `kind` of `"field"` or `"clock"`; any other `kind`
  (including `""` or missing) is a plain keep-out rectangle.
- Default when none is valid: one rectangle covering the central `0.5 W × 0.5 H` of the surface
  (`x = 0.25 W`, `y = 0.25 H`), a conservative guess for a centred field and clock.
- Guarantees in `"companion"` mode: (1) **behaviour**: ground targets, walks, sits, props and
  pointer games never place the walker's bounding box (limbs, props, trophy and particles
  included) inside a keep-out rectangle grown by 1 dot pitch; (2) **paint**: after every stage
  frame, `paintStage` clears every keep-out rectangle with `clearRect` (the locker's pixels show
  through), so even a thrown walker flying across the field never hides it for a frame.
- Giant mode ignores keep-out (M10: covering is accepted); its safeguards are §0.2.
- Owner ruling O2 (2026-12-14): the companion keeps the field, status and clock clear (only the
  giant may cover), and the central 50 % × 50 % default applies when the locker gives no rectangles.

### 3.5 Locker-side additions to the §14 snippet (optional `Binding`s)

```qml
// Optional: rectangles the companion keeps clear (surface coordinates, at most 4).
Binding {
    target: soosEyesLoader.item
    when: soosEyesLoader.item !== null
    property: "keepOut"
    value: [ { x: field.x, y: field.y, w: field.width, h: field.height, kind: "field" } ]
}
// Required for giant mode: this locker calls keystroke() on every key press (Escape included,
// before its own handling), passwordRejected() and unlocking(). Without it giant mode is off.
Binding {
    target: soosEyesLoader.item
    when: soosEyesLoader.item !== null
    property: "lockerHooks"
    value: true
}
```

The two `Loader`s of PR A stay exactly as they are (LEY15 keeps passing). `lockerHooks` is a
declaration by the locker's author, not a runtime proof; the doc states that a locker declaring it
without wiring `keystroke()` breaks safeguard (b), and the owner's `mono-lock` wiring is host
check E-LEY9. `keystroke()` keeps PR A's signature: no argument, no key value, no length.
If `lockerHooks` turns false while the giant is shown, the giant shrinks at once (finding 6).

No new ```qml fence of Docs §14 may contain a `Loader` (the §14 test counts every fence, §10).

### 3.6 Hooks never throw, on either side (finding 1, BLOCKING)

- **Module side**: `passwordRejected()`, `unlocking()` and `keystroke()` in `LockEyesEyes.qml`
  are each one `try { … } catch (e) {}` block that only sets bounded flags (PR A's
  `pendingRejected`, `pendingUnlock`, `pendingStrokes`) and calls `root.nudge()` or
  `root.step(0)`, both of which catch internally. No hook returns a value; none awaits.
- **Locker side**: every call is the **first statement** of its caller, in its own guard:
  ```js
  try { if (soosEyesLoader.item) soosEyesLoader.item.passwordRejected(); } catch (e) {}
  ```
  so a stale or half-destroyed item, or anything thrown, is swallowed and the locker's own logic
  (the unlock in `succeed()`, the key in `key(event)`) always runs. Bindings whose `value`
  calls a function (the `keepOut` rectangles) compute it in a function with its own
  `try/catch` returning `[]`; constant Bindings (`lockerHooks: true`) cannot throw.
- Static tests (new contract module): `test_ley55_hooks_never_throw` (each hook body in
  `LockEyesEyes.qml` is a single `try` block; `keystroke()` contains `step(0)`);
  `test_ley55_locker_hook_calls_guarded` (every hook call in Docs §14 and in the walkthroughs'
  mono-lock diffs sits inside `try`). B1a's auditor constraints supersede PR A constraint 25's
  unguarded `if (item) item.hook()` pattern and constraint 19 ("the `MouseArea` covers the
  module's bounding box only"), finding 13.

---

## 4. PR B1 — the padlock companion core

### 4.1 The padlock form and shape parameters (M1, M2, M5)

Constants (`core/padlock.mjs`, from the mockup's `PAD` and `PAD_W`):

| Name | Value | Meaning (units of the body width) |
|---|---|---|
| `PAD.ratio` | 1.0 | body height / width (square-ish) |
| `PAD.sw` | 0.66 | shackle outer width |
| `PAD.th` | 0.13 | shackle tube thickness (at least 1.5 dot pitches) |
| `PAD.leg` | 0.22 | shackle straight leg length |
| `PAD.rad` | 0.12 | body corner radius |
| `PAD_W` | 1.1 | body width in units of `U = 0.3 × bandW` at companion scale |
| `COMPANION_SCALE` | 0.58 | the walker's scale against the band |

- Every outline is one parameter set `{cx, y0, wt, wb, h, rt, rb}` (top width, bottom width,
  height, top and bottom corner radii) — mockup `shapeOf`, `bodyDims`, `padP`, `bandP`,
  `wallP`. A morph is `lerpShape(P, Q, t)` on these numbers; the inside test is analytic
  (`insideShape(x, y, P)`), never a polygon. **No polygon resampling exists in the core**
  (static: no `resample(` and no point-array lerp).
- Bounds per frame: `wt, wb, h ≥ 1 px`; `rt, rb ∈ [0, 0.48 × shortest adjacent edge]`; every
  value finite, else the previous frame's set is kept.
- The face: the two capsule eyes of PR A's model mapped onto the body (mockup `eyeMap`,
  `classifyMapped`): eye height `max(0.31 × body height, 9 dot pitches)`, centres at
  `±0.2 × body width`, `0.46 × body height` from the top. **No mouth, no keyhole** (static and
  T-PAD: the stage classifier has no mouth class).
- Dots: the body is rasterised on its own grid of pitch `bandStep × scale` (mockup `drawBody`),
  rotated with the body; colours are PR A's (`#111113` body, dim `rgba(255,255,255,0.09)`, lit
  `#ffffff`, alarm red `#ff5c5c`, heart `#ff5b88`).

### 4.2 The shackle (M2, M3)

- Plain white tube on the body's dot grid: **one colour** (`#ffffff` core dots, one 0.12-alpha
  halo), no back, edge or shade colours (T-PAD counts fill styles). The body hides the parts
  inside it.
- Growth `shk ∈ [0, 1]` (0 = folded into the body, 1 = full height).
- Unlock (on joy: `ok`/`unlocking()`, cheer, happy hop, dance, high five, trophy; mockup
  `drawBody`): three damped springs integrated in 4 sub-steps per frame — `lift` (k 190,
  damping 14) to `liftMax = 0.45 × leg + 0.12 × body width`; `rot` (k 55, damping 15) to **π
  around the vertical axis of the left leg**, started only once `lift > 0.85 × liftMax`;
  `rattle` (k 520, damping 10) kicked on landings and hops. Relock: `rot` returns to 0 first,
  then `lift` drops (`lift` target stays `liftMax` while `rot > 0.12`). Projection: a point at
  `X` on the tube is drawn at `lx + (X − lx) cos(rot)`, depth `(X − lx) sin(rot)` decides which
  dot wins. "Ends flat" = the settled state `rot = π`, `lift = liftMax` (the arch seen edge-on
  past the left leg, M3).
- Reduced motion: lift and turn are replaced by a steady open pose shown for the joy moment.

### 4.3 Peel off, fall, land, grow (M4)

The fifth poke on the notch (PR A sets `fallRequested`; the stage takes it, §2.2) switches the
stage to `"companion"` and runs the mockup's `Walker` states, with the constants of
`Walker.update`, `geo` and `land`:

| State | What | Ends |
|---|---|---|
| `wobble` | the notch shakes in place (rot ±0.16, 620 ms), eyes squeezed | → `fall` with `vy = −2.6 U`, random `vx`, spin 6–9 rad/s |
| `fall` | gravity `3.2 × surfaceH` /s²; scale → 0.58; **notch → padlock**: `pk` 0→1 over 500 ms, then the **shackle grows** (`shk` 0→1 over 550 ms, starting at `pk` 0.55); side walls bounce (×−0.45) | floor contact |
| `impact` / `stunned` | dizzy eyes, damped rock, 650 ms + 1,500 ms | → `grow` |
| `grow` | 5 phases (480 / 1,250 / 1,650 / 2,500 / 3,150 ms): shiver and sparks where the legs come out; **legs from under the body** push it up; balance; **arms pop out of the side edges** one after the other; ta-da hop | → `ground`, first behaviour `grumpy` (3 stomps) |

Landing classification (`land`): limbs not grown → `impact`; `|rot| < 0.45` and not hard
(`vy ≤ 9 U/s`) → `landFeet`; `|rot| < 1.3` → `landSit` (annoyance +0.15); else `crash` on its
side (annoyance +0.25). Floor: `0.975 × surfaceH` (the screen bottom).

### 4.4 Limbs (dotted, IK)

- Two-bone IK (`ik(ax, ay, tx, ty, l1, l2, bend)`, mockup), reach clamped to `l1 + l2 − 1e-3`
  and at least `|l1 − l2| + 1e-3`; every output finite (non-finite target → previous target).
- Each limb target goes through a damped spring in the body frame (`limbTarget`), with a speed
  cap of `6 U × scale` per second so a new pose is reached without a snap.
- Legs: hips at `±0.2 × body width` under the body; walking gait with planted feet (stance
  phase moves the foot backwards exactly as the body advances); ankles a shoe height above the
  floor; shoes are dotted ellipses clipped at the floor.
- Dots: capsules, circles and ellipses rasterised on the stage pitch (mockup `raster`), one lit
  colour plus a halo; a limb's dot set is computed only inside its bounding box.

### 4.5 The arm rule (M6; one rule, nothing else switches layers)

```js
// core/limbs.mjs
export const FRONT_GESTURES = ["clap", "cross", "book", "guitar", "mug", "broom", "brush",
  "facepalm", "boxing", "juggle", "floss", "cuddle", "trophy" /* B2/B3 extend, never shrink */];
```

1. Shoulders are on the **side edges** of the body, `0.36 × body height` above its bottom edge
   (below the eyes; mockup `render`, `shoulders`).
2. A pose whose behaviour is **not** in `FRONT_GESTURES` keeps the hand outside the body by at
   least `out = 3.4 × limb width` (`|hand.x − cx| ≥ halfWidth + out` in the body frame) and the
   elbow at or beyond the shoulder (`side × (elbow.x − cx) ≥ side × (shoulder.x − cx) − 1 px`).
   The core clamps the target, then checks the IK result.
3. A front gesture may bring the hand over the body; its arm is drawn in the **front layer only
   from the frame its hand is inside the body's edge** (`|hand.x − cx| < halfWidth` in the body
   frame), else in the back layer. No other condition changes an arm's layer.
4. **Legs are always in the back layer**, except the seated pose of rule 5.
5. Grounded poses: **sitting** — the bottom of the body on the floor, the two short legs come
   toward the viewer (front layer, foreshortened, soles facing the viewer, knees together),
   hands on the lap or knees, never on the floor; **lying** (fallen, play dead, asleep) — the body
   on its side, the lower leg stretched along the floor, the upper one bent on top, the lower arm
   along the floor past the head, the upper one draped across the front. **At most two limb
   endpoints within one dot pitch of the floor** in every grounded frame (no spider).

### 4.6 Drag, shake, throw (B1)

From the mockup's `grab`, `held`, `release`: grab only in `ground`, `landFeet`, `landSit`,
`crash` (and `held`); the body follows the pointer (approach k 22); shake = sign changes of a
horizontal drag speed above `2.5 W`/s → dizziness +0.2, annoyance +0.05 each; release: tap
(< 220 ms, < 6 px) → `poked`; above `0.34 × surfaceH` → `fly` home (§4.7); else throw with
`vx ≤ 4 W`/s, `vy ≤ 8 U`/s, spin `≤ 14` rad/s, fast throws +0.12 annoyance, then `fall` and the
landing reactions (B1: `getup`, `stand`; B2 adds the full reaction set). Dizziness > 0.5 at
landing → `stagger` then sit.

### 4.7 Home: climb back into the notch (M4)

`fly` (mockup): pack limbs and shackle (450 ms; `grow`, `armGrow`, `shk` → 0), crouch (200 ms,
squash 0.18), jump to the top (520 ms, x → centre), **spread into the notch** (560 ms:
`pk` 1 → 0 and scale → 1 with a back-out overshoot of 1.4 on the parameters). Then the stage
returns to `"notch"` and the band reappears with a small upward kick. Triggers: drop near the
top; the brain's `home` (weight 0 before 40 s on the floor, then `0.07 + 0.004 × (s − 40)`);
stage watchdog (§9.3, instant). Reduced motion is read once per lock (PR A's `readonly`
property from `SOOS_REDUCE_MOTION`), so it cannot switch on mid-lock: in reduced motion the
stage is **never entered** (no fall, no swipe, no giant) and stays `"notch"` (finding 11).

### 4.8 Minimal brain of B1

`core/brain.mjs`: mood `energy` (0.8 at start, +0.01/s standing), `annoy` (0.6 at start, decay
0.025/s), `dizzy` (decay 0.16/s, 0.05/s held); `pick(options, history)` with the history penalty
×0.08 on the last 2 (PR A `rng.pick`). B1 library: `stand` (2.5–7 s), `walk` (to a random
target at least 12 % of the width away, keep-out respected), `sit` (6–14 s, dozes when energy
< 0.4 or 25 %), `look`, `home`. Eyes follow a pointer seen within 1.2 s while standing, sitting
or looking.

---

## 5. PR B2 — the behaviour library

- The mockup's library (`nextBehaviour`, `react`, `triggers`, the `brain` switch), each behaviour
  a function of `(walker, at, dt, rng)` with a duration bound ≤ 15 s (props: the `PROPS` ranges,
  3.2–9.5 s):
  - **rest**: stand, sit (swing feet, doze), sleepLie (hands behind the head), meditate, yawn,
    sigh, rock;
  - **fidgets**: scratch the side of its head, clap, cross arms, look at its hand, kick a pebble,
    tap a foot, look around, sneeze (2–3 inhales then a burst), hiccup, stretch, think (bubble
    "?" or "!");
  - **moves**: walk, tiptoe, run, moonwalk, airplane, stagger (dizzy), peek from a screen edge,
    slide, skate (kick-push, ollie), curious, flee;
  - **tricks**: wave, jump, dance, spin (2–3 turns, then dizzy), cartwheel, backflip, juggle
    three dots (sometimes drops one, then shrugs), boxing, jacks, robot, floss, music
    (headphones);
  - **props** (pulled from behind its back with a pop, then tucked away): umbrella in rain
    stopped by the canopy, book read sitting, steaming mug, balloon (may slip away), flag,
    magnifier, paper plane, guitar with notes, broom sweeping its own dust, sign (`HI`, `HI!`,
    `?`, `ZZZ`, `LOL`, `YO`, `:)` as dot glyphs), bubble wand, watering can growing a flower
    (stays, then wilts), fishing rod (dot fish bites and flops away), ice cream (scoop may fall:
    splat, sigh), paintbrush painting a heart;
  - **throw reactions**: crash → getup grumbling, brushing off or laughing, or play dead and
    spring up; sit landing → sulk, "oof" and stay, laugh, brush; feet → grumpy, brush, shrug,
    sulk, happy hop, stare, sigh (never the same reaction 3 times in a row);
  - **soos reactions** (interrupt calm activities): `scanning` → lookUp at its empty notch;
    `ok`/`unlocking()` → cheer with a **shackle unlock**, run home; `bad` (`passwordRejected()`)
    → facepalm (60 %) or grumpy stomp; `alarm` → panic run, arms up, then a sigh when it ends;
    each new minute (the PR A wall clock) → point at the clock when calm.
- Weights: the mockup's `nextBehaviour` table, unchanged in spirit; the developer may tune them
  only to meet LEY36 (rest share), recorded in the walkthrough.
- **Locker-rectangle extras** (need a `keepOut` entry of `kind` `"clock"` / `"field"`; weight 0
  otherwise): `climb` onto the top edge of the clock rectangle and sit there swinging its legs
  (`platform` = clock top; the walker stands **on** the rectangle's top edge, outside it);
  `lean` **beside** the field rectangle, bored. Both keep the keep-out guarantees of §3.4.
- Bounds: particles ≤ 64, decor ≤ 16 (flowers, splats, painted hearts), signs ≤ 4 glyphs,
  reaction history ≤ 4, prop history ≤ 4 (penalty on the last 3).

---

## 6. PR B3 — pointer games

- `pointerSense` (mockup): a bounded pointer history (≤ 32 samples and ≤ 1.5 s) from the
  `HoverHandler`; speed, back-and-forth reversals, amplitude, rest time, `overHead`, `overBody`,
  `approach`. `pointerInside` false (the `HoverHandler` left) = pointer out of the screen.
- Games (mockup `pointerPlay`), picked by the same brain, each with its own cooldown, any two at
  least 2.5 s apart, the last two rarely repeated (×0.35 acceptance), gated by mood:

| Game | Trigger | What | Cooldown |
|---|---|---|---|
| catch | pointer resting low (below 55 % height) or near, one roll per resting pointer, chance `0.3 + 0.35 × energy` | notice, crouch and wiggle, stalk, leap; caught → holds up a **dotted copy of the arrow** (the trophy) with a shackle pop; dodged → looks around, grumbles; too high → a few jumps, then a shrug | 14 s |
| pet | slow strokes over its head (≥ 1 reversal) | leans in, happy eyes, then follows a little | 8 s |
| tickle | fast wiggles over its body (≥ 3 reversals) | squirms, giggles, pushes the pointer away; annoyed (> 0.8) → stomp instead | 9 s |
| flinch | pointer rushing at it (> 1.6 W/s, approaching) | ducks, covers its eyes; twice within 20 s → suspicious stare | 4 s |
| point / inspect | pointer resting far (> 2.5 s) | looks, points, sometimes walks over to inspect the spot (keep-out respected) | 16 s |
| peekaboo | pointer leaves the screen while it was attentive | searches with a hand shading its eyes; waves when it comes back | 9 s |
| cuddle | pointer resting on it 1.8–5 s, annoyance < 0.7 | hugs it and dozes; any move wakes it | 25 s |
| notch paw swipe | `"notch"` mode, pointer resting 0.7–6 s just below the band (0.2–2.6 band heights below, within ±0.3 band width of the centre), one roll per resting pointer, 55 % | a dotted paw with toe beans reaches down and swats (1 s) | 12 s |

- The real pointer is never moved, hidden or reshaped: no `cursorShape`, no `QCursor`, no
  synthesized events; the trophy is dots only (static test).
- Reduced motion: never entered (the companion does not exist without the fall, and the paw
  swipe is off), finding 11.

---

## 7. PR C — giant mode

### 7.1 Entry: the pull-down blind (M8, M10 (e))

- Only from `"notch"` mode, only by the gesture core: press on the notch outline, drag down by
  more than `PULL_TAP_PX`. The notch's bottom edge follows the rubber-banded pull `s`; the eyes
  grow with it (mockup `pullView`: zoom `max(0.85, 1 + (Z − 1) × k × 0.55)`, `k = s / surfaceH`).
- Release: `d > 0.35 × surfaceH` **or** a downward flick (speed over the last 120 ms above
  `2.2 × surfaceH`/s **and** travel `d ≥ 0.05 × surfaceH`, finding 17) →
  `enterGiant(k)` (the grow transition starts part way, at `1500 × min(0.6, 0.55 k)` ms); else a
  spring back to the notch (750 ms, damped wobble `s0 e^(−t/140) cos(t/75)`).
- A `keystroke()` during a pull aborts it: spring back, and the release is refused (finding 5).
- Refused (the pull springs back, a tap still pokes) unless **all** hold: `lockerHooks` true;
  band mood `idle` or `sleep`; feed `state` idle, `alarm` false, `remote_view` false; not
  `faulted`; not reduced motion (owner ruling O1: giant is off in reduced motion); at least `GIANT_REENTRY_MS = 1000` since
  the last exit (photosensitivity, §8).
- Never from the companion on the floor (M8): the walker's hit box takes the press first, and
  `enterGiant` checks `stageMode === "notch"`.
- No other path: no brain weight, no timer, no clock egg, no key, no feed state (static: one
  call site of `enterGiant`, in `gesture.mjs`).

### 7.2 The wall (pinned)

- Geometry (mockup `giantGeom`): `Z = min(0.46 sH / (0.54 bandH), 0.5 sW / (1.6 bandH))`; eyes at
  `sW/2 ± 0.62 bandH Z`, `y = 0.5 sH − 0.04 bandH Z`.
- Pitch `max(6, sW / 112)`, raised so the wall has **at most 12,000 dots**; the grid origin is
  fixed once the outline fills the screen: **the wall never moves, only the eyes and dot states
  change** (M8).
- Grow (1,500 ms) and shrink (2,000 ms after a push up, 400 ms after a key or an auth event):
  the outline morphs from the notch's trapezoid parameters to the screen rectangle (§4.1 rule:
  parameters, never points); the pitch interpolates from the band step to the wall pitch over
  the first 70 %.
- Dim: the area outside the outline is not painted; inside, the wall background is `#111113`
  over a black dim ramping 0 → 0.9 with the grow (one monotonic ramp, §8).
- Whole surface, **including the password field** (M10): no keep-out in giant mode.

### 7.3 The giant brain (`core/giantbrain.mjs`, mockup `giantBrain`)

Priority: locker/feed events (§7.4 exits) > a click glance (900 ms) > a live pointer
(seen within 4 s) > the library.

- **Pointer** (speeds from `core/pointer.mjs`, created in B1a, finding 20): follows it with the huge eyes; flinch (lids 0.92 for 700 ms, cooldown 5 s) when it
  rushes (> 2.2 sW/s) at an eye; surprised widen 1.3 (> 1.4 sW/s, cooldown 3 s); **cross-eyed**
  when it rests between the eyes for 350 ms; squint near an eye; "caught it" widen after 220 ms.
- **Library** (`[min ms, max ms, cooldown ms, weight]`, a `rest` of 4–9 s between any two
  activities, no activity among the last 2, weight 0 while cooling down):
  `search` [7000, 11000, 15000, 1.3] (fresh random look sequence each time),
  `slowBlink` [2600, 2600, 8000, 0.9], `doze` [16000, 24000, 30000, 0.2 + 3 × drowsy] (lids
  0.97, slow breathing of the dim dots), `wink` [900, 900, 10000, 0.6], `roll`
  [1800, 1800, 20000, 0.5], `yawn` [2000, 2000, 25000, 0.15 + 1.2 × drowsy] (one soft
  ripple), `clock` [2000, 2400, 15000, 0.5] (needs a `kind: "clock"` rectangle, else weight
  0), `knock` [1700, 1700, 40000, 0.35] (a dotted fist knocks three times with small ripples
  around the fist), `icon` [2600, 2600, 60000, 0.15] (the eyes become two padlocks, top-down
  wipe), `heart` [2800, 2800, 40000, 0.5 on 14 February only]. `drowsy` grows by 1/45 per
  second without input, resets on input.
- **Clicks**: a tap on the wall sends a ring of brighter **dim dots only** from the point (1.6 s
  life, at most one new ring every 450 ms, at most 4 rings alive) and a glance there.
- Mood `ok`/`unlocking()` is not shown as a giant reaction (the wall is removed, §7.4).
- **Alarm** (owner ruling O3): while `alarm` is true the library pauses and the eyes turn red
  (`#ff5c5c`, steady, never flashing), pupils 0.6, darting saccades every 220–600 ms with a
  small jitter (PR A's alarm look scaled to the wall); no ripples, no knock. It ends with the
  alarm (back to `rest`) and never ends the giant by itself.
- Deep sleep: 300 s without input or feed change → the eyes close (`doze` held), the frame timer
  stops (interval 0) until the next input or feed change, as PR A.

### 7.4 Exits (M8, M10)

| Event | Exit | Timing |
|---|---|---|
| push up: press anywhere on the wall, drag up past `0.35 × surfaceH` or flick up | shrink; short of it the wall falls back (320 ms) | 2,000 ms, started part way |
| double tap on the wall (two taps ≤ 400 ms, ≤ 12 px) | shrink (the first tap already sent its ripple; taps are never delayed) | 2,000 ms |
| **`keystroke()`** (any key, Escape included) | **fast shrink starts in the same step** | 400 ms |
| `passwordRejected()`, feed `state` ≠ idle, `remote_view` true | fast shrink starts in the same step (safeguard (f)) | 400 ms |
| `alarm` true | **no exit** (owner ruling O3): red eyes and panic darting (`alarm` activity of §7.3); the wall stays until a key press or an exit gesture | — |
| **`unlocking()`** | **wall removed in the same step**, no animation | 0 |
| exception, stage watchdog, `faulted`, feed `eyes = 0`, Loader inactive | **wall removed at once** (safeguard (d)) | 0 |
| reduced motion | every shrink is instant | 0 |

A `keystroke()` during the grow reverses into the fast shrink from the current outline
(finding 5). **QML backstop** (finding 6): if `Core.stageMode` still reports `"giant"` and not
shrinking 1 s (QML `Date.now()`) after a `keystroke()`, the QML runs `fault()` (wall gone).

During any shrink the wall stops taking presses except to let them pass (`stageAccepts` false
once the outline no longer covers the point). After a shrink the stage is `"notch"`.

### 7.5 The wall painter: cached static field, stamped dots, class diff (revision 4)

The PR A measurement (§9.5) rules out any full software repaint of the wall: about 7,000 dots
with halos at ≈ 38 µs each (device scale 2) is ≈ 270 ms per paint. Decision:

- **Static field, cached once.** The pinned grid makes every dim dot identical. On entry to the
  live phase the painter renders **one tile** of `8 × 8` dim dots with arcs (64 arcs, ≈ 2.5 ms),
  captures it with `getImageData` into a `CanvasImageData`, and fills the wall by blitting the
  tile with `drawImage` (≈ 110 blits at 1080p, ≈ 140 at 2560 × 1600). It is redone only after a
  Canvas resize or a pitch change of the degrade ladder (§9.3), never per frame.
- **Stamped dots.** One stamp per dot look (dim, lit, alarm lit, heart, ripple levels 1–3, each
  with its halo, on the wall background) is rendered once with arcs into a `CanvasImageData`
  (≤ 8 stamps). A dot that changes class is repainted by one `drawImage` of its stamp over its
  cell (the stamp's opaque background replaces the `clearRect`); no arc is drawn per frame.
- **Class diff.** The core keeps the previous class and level per wall dot (`Uint8Array`s sized at
  entry, reused) and emits only the changed dots. An eye gliding by one pitch changes ≈ 150 dots
  per eye (its rim), not its ≈ 560; a blink ≈ 400 dots over 190 ms. Unchanged frames paint
  nothing (R1 of §9.5) and are not even requested.
- **No whole-wall brightness animation.** The `doze` breathing of the mockup moves into the eyes'
  halo stamps only (two stamp levels); the dim field never changes while live. Ripples only
  restamp the dots of the ring band (≤ 4 rings, ≈ 300 dots each frame of a ring).
- **Grow and shrink** (outline and pitch moving): full frames, at most
  `WALL_MORPH_MAX_DOTS = 2,500` dots (pitch raised to fit) drawn with stamps, at 20 fps, for
  ≤ 1.5 s (≤ 400 ms on a key). The dim ramp is one `fillRect` per frame.
- **Resolution cap** (W3): the wall canvas has at most `WALL_MAX_CANVAS_PX = 2,100,000` pixels;
  on larger or HiDPI outputs `canvasSize` is reduced and scaled up (dot pitch ≥ 17 logical px,
  so the dots stay round). This bounds the per-paint texture upload.
- **Expected cost** (to be confirmed by the measurement spike of §9.5 and host check E-LEY10):
  live pointer, eyes moving: ≤ 300 changed dots × stamp (≈ 3–5 µs expected) ≈ 1.5 ms per frame +
  upload; at 30 fps ≈ +5–8 %; rest (eyes still most of the time, blinks and saccades coalesced as
  PR A): ≤ +1.5 %; doze and deep sleep: ≈ 0.
- Contract (LEY52): after any sequence of frames, the pixels of the incremental path equal a full
  repaint of the last frame (pixel-compared by the Node rasteriser, tolerance 2/255 as PR A's
  `paint_plan` check).
- Rejected alternatives: one arc per changed dot (≈ 300 × 38 µs = 11 ms per frame, +35 % at
  30 fps); a second Canvas or a QML `Image` layer for the static field (breaks PR A's item
  contract, owner ruling O4); a `ShaderEffect` (banned by PR A constraint 22).

### 7.6 Safeguards summary

§0.2 (a)–(f), §7.1 gating and §7.4 exits are the complete list. None needs the module to read a
key, take focus or sit in the authentication path.

---

## 8. Photosensitivity (all PRs; PR A §5.9 metric reused)

- The `tests/lock-eyes/flash_metric.mjs` oracle (WCAG 2.3.1 general and red flash, 10° window,
  25 % area; band-local rule ≤ 3 per second) runs on stage frames composited on a
  1920 × 1080 surface.
- Companion: walker frames are small (≪ 25 % of a window); shackle and joy effects never
  alternate brightness faster than 3 per second.
- Giant: the dim ramps are one monotonic transition each way (grow ≥ 1.5 s; the fast 400 ms
  shrink is a single transition, not a pair); `GIANT_REENTRY_MS = 1000` limits enter/exit pairs
  to fewer than 1 per second; ripples brighten dim dots only, ≤ 1 new ring per 450 ms; doze
  breathing period ≈ 10 s; blinks ≤ 2 per second; the alarm red is steady and never flashes
  (owner ruling O3 keeps the giant up during an alarm, so T-FLASH-GIANT covers the alarm look).
  T-FLASH-GIANT checks the module's frames only: the locker's §12 vignette strobe (owner-approved,
  60 ms steps) plays over the 0.9-dark wall with more contrast; that composite is an E-LEY9
  observation (finding 16).
- A pinned wall in giant deep sleep can stay static for hours: a burn-in risk on OLED outputs,
  normally ended by DPMS; documented in Docs §14.10.
- User-driven pull storms (short pulls that spring back, no re-entry limit) darken at most 35 %
  of the screen with a ≈ 470 ms wobble: covered by T-FLASH-GIANT.
- Reduced motion: no fall, no leaps, no ripples, no shake, no knock, no paw swipe, slow eyes,
  instant shrinks; **no giant** (owner ruling O1).

## 9. Cost, bounds and degrade paths

### 9.1 Bounds

| Item | Bound |
|---|---|
| `dt` | `[0, 0.05]` s (walker `[0, 0.04]`), non-finite → 0 |
| pointer history | ≤ 32 samples, ≤ 1.5 s |
| gesture events per step | ≤ 1 press, 1 move, 1 release, 1 cancel |
| keep-out rects | ≤ 4 |
| particles / decor / zz / balls | ≤ 64 / ≤ 16 / ≤ 6 / ≤ 3 |
| behaviour duration | ≤ 15 s (props per `PROPS`), history ≤ 4 |
| walker | fully inside the surface (clamped); airborne ≤ 6 s then forced landing |
| wall dots | ≤ 12,000; morph frames ≤ 4,000; changed dots per incremental frame ≤ 3,000 |
| ripples (giant) | ≤ 4 alive |
| loops | every loop bounded by a constant or one of the caps above; no recursion (PR A constraint 26) |

### 9.2 Pacing (frame interval of the stage; the Canvas timer uses the minimum of the **non-zero** band and stage intervals, 0 only when both are 0)

| Mode / state | Interval |
|---|---|
| notch | PR A (33 / 50 / 100 / 0) |
| companion: falling, held, flying, landing, active behaviour, pointer game | 33 ms |
| companion: resting behaviour (stand, sit, rock, meditate) | 50 ms |
| companion: sleepLie, doze | 100 ms |
| giant: grow / shrink | 50 ms (20 fps) |
| giant: pointer live, activity | 33 ms |
| giant: rest | 66 ms (15 fps) |
| giant: doze | 100 ms (full repaint ≤ every 200 ms) |
| giant: deep sleep | 0 (no timer) |

### 9.3 Watchdogs (on top of PR A's)

- Companion: 5 consecutive stage frames over 50 ms → 15 fps cap and particle cap 32; 5 more →
  **home at once** (stage back to `"notch"`, no animation); an exception → PR A `faulted`.
- Giant: 5 frames over 50 ms → pitch × 1.5 (fewer dots, full repaint); 5 more → 15 fps cap;
  5 more, or **one frame over 250 ms** → **wall removed at once** (safeguard (d)); an exception →
  PR A `faulted` (the whole module goes for this lock).

### 9.4 Budgets (owner host checks on quickshell, the merge gate of each PR, like E-LEY3)

Derived from the measured cost model of §9.5 (device scale 2, the owner's 2560 × 1600 HiDPI
output; quickshell CPU over eyes off, one core; the compositor's CPU recorded alongside):

| Mode | Budget | Paint budget it implies (1 % ≈ 260 arc-dots/s, §9.5) |
|---|---|---|
| notch (PR A, measured) | awake +0.6 % (budget +3 %), asleep pending | — |
| companion resting (stand, sit, look) | ≤ +1.5 % | ≤ 400 arc-dots/s; body moves only in whole-dot steps ≤ 2 Hz |
| companion active (walk, behaviours, games) | ≤ +15 % (owner ruling 2026-12-16: smooth 30 fps walk; was +5 %) | body as a cached sprite blit (§9.5 S1); 30 fps |
| companion airborne (fall, throw, fly; ≤ 6 s) | ≤ +15 % transient | sprite blits only, 30 fps |
| companion asleep | ≤ +0.5 % | coalesced like the band |
| pull, paw swipe (≤ 1 s) | ≤ +20 % transient | — |
| giant grow / shrink (≤ 1.5 s) | ≤ +30 % transient | ≤ 2,500 stamped dots per frame, 20 fps |
| giant live with pointer | ≤ +8 % | ≤ 300 stamped dots per frame |
| giant rest / doze / deep sleep | ≤ +1.5 % / ≤ +0.5 % / 0 | coalesced; no whole-wall change |
| stage-mode memory | RSS ≤ +40 MB (companion), ≤ +48 MB (giant, canvas ≤ 2.1 MP); back within +8 MB of the notch value 10 s after returning | — |

| Check | Scope |
|---|---|
| E-LEY6 (B1a, B1b) | companion modes above, 5 min each, with a visible preview window and on the lock |
| E-LEY7 (B2) | the same budgets over a 10 min free run of the library |
| E-LEY8 (B3) | the same budgets during 5 min of pointer games |
| E-LEY10 (C) | giant modes above; first the measurement spike of §9.5 on the offscreen probe at scale 2 |

A miss: lower the rate, coarsen the coalescing, raise the wall pitch or lower the canvas
resolution, then re-measure. The Node bench stays informative only.

### 9.5 Paint discipline and the measured cost model (revision 4; PR A fix `0d1d1697`)

**What PR A measured.** E-LEY3 failed first (+30 to +78 % of one core on the owner's host): every
step software-rasterised the whole band, ≈ 1,300 antialiased dot arcs with halos. Offscreen at
scale 2, before the fix 100.7 % awake (20 fps) and 66.9 % asleep (10 fps); after it (no-op paints,
pixel-aligned dirty boxes `paintPartial`, coalescing ≤ 500 ms with paints ≥ 100 ms apart) 4.9 %
and 1.1 %; on the host awake +0.6 %. Steps cost about 1 µs (band `tick`).

**Cost model** used for every budget: `paint ≈ k_arc × arc-dots × scale² + k_stamp × stamps +
k_px × cleared px + k_up × canvas px + fixed`, with `k_arc ≈ 38 µs` per dot with its halo at
scale 2 (1,300 dots × 20 fps = 100.7 %), so **1 % of a core ≈ 260 arc-dots per second**; `k_stamp`,
`k_px` and `k_up` are measured by the spike below. Steps are negligible; dots per paint dominate.

**Rules for every stage painter (B1a onwards; static and Node tests, LEY58):**

- **R1 no-op**: `Core.planStage(stage, frame, nowMs, pixel)` compares the frame with what the
  canvas shows; nothing changed → `null`: no paint, no `requestPaint`.
- **R2 dirty boxes**: otherwise `Core.paintStagePartial(ctx, frame, plan)` clears and repaints
  only pixel-aligned boxes around what changed (previous and new bounding boxes of the walker,
  shackle, limbs, particles, decor, trophy, paw; grown so no halo is cut; at most 8 boxes, merged
  when they overlap, else one union box); a full `paintStage` only on a geometry switch or a
  change of look (alarm colour, density). Keep-out rectangles are subtracted from every box and
  cleared where a box touches them, so the §3.4 guarantee holds for partial paints too.
- **R3 coalescing**: calm states (resting, asleep, giant rest) hold small changes (≤ 8 dots) up
  to 500 ms and paint at least 100 ms apart, as PR A; the last frame before deep sleep is never
  held back. Simulation intervals (§9.2) are unchanged.
- **R4 sprites (S1)**: rigid content is rendered once with arcs into a `CanvasImageData` and
  blitted with `drawImage` under the walker's transform: the padlock body with its dim dots and
  its **current eyes** (re-rendered only when the eye classes change, coalesced by R3), the
  folded shackle; the wall tile and dot stamps (§7.5). A falling, thrown or walking body is a
  moving blit, never a re-rasterisation.
- **R5 no idle motion that changes pixels**: resting breathing, squash and noise move the body
  only in whole-dot steps at ≤ 2 Hz; sub-pixel drift is not drawn.
- **R6 dot rates**: limbs and other dotted, non-rigid content are repainted at ≤ 15 fps while
  walking and ≤ 30 fps only in airborne transients; each mode's arc-dot rate stays within §9.4.
- **R7 equivalence**: partial and sprite paths produce the same pixels as `paintStage` (full
  arcs) within 2/255, checked by the Node rasteriser after random scripts (new tests, LEY58).

**Measurement spike** (first commit of B1a's developer phase, then C): extend the offscreen probe
to a bench mode (scale 2, `QT_QPA_PLATFORM=offscreen`, the PR A isolation rules, no live
session) that reports quickshell CPU for: 1,000 arcs, 1,000 stamp blits of a dot, one 200 × 200
sprite blit under rotation, a full-surface upload at 2560 × 1600 and at 2.1 MP. Its figures fill
`k_stamp`, `k_px`, `k_up` in the walkthrough; if `drawImage` of a `CanvasImageData` is missing or
slower than 10 µs per stamp on Qt 6.11, stop and return to the architect (the fallback is
`fillRect` squares for limbs and wall dots, an owner look question).

**Painter API additions** (`core/stagepaint.mjs`, surface coordinates): `planStage`,
`paintStagePartial`, `stageDone`, `createStagePaintState`; the Context2D subset of the stage
painters is PR A's whitelist plus `drawImage`, `getImageData` and `createImageData` (new static
test). `paintStage` stays the full arc painter used by geometry switches and by the B1a tests.

**Open host follow-ups the owner waived for PR A** (to be run with the B1a host checks, by the
owner, never by agents): the asleep run with a visible window (E-LEY3 asleep), E-LEY2 (the field
keeps the focus after pokes), and E-LEY0 on the live locker (a broken module behind the
`Loader`s leaves `mono-lock` working).

---

## 10. PR A tests and invariants: unchanged

No existing test, invariant or allow-list is edited by B1, B2, B3 or C:

| PR A contract | Why it still holds |
|---|---|
| `module_qml()` two files | no new QML file (§2.1) |
| one `MouseArea` with its three properties | same item, new handlers only (§3.1) |
| one `HoverHandler` `Qt.NoButton` | unchanged |
| one `Canvas`, Cooperative, Image, `paintBand` + `catch` | same item (§2.3) |
| banned handlers, `Loader`, focus, `Keys`, network, sound | none added |
| §14 snippet: two `Loader`s, feed `Binding` | unchanged; two extra `Binding`s are allowed by the test (§3.5) |
| T-STATIC | applies to the new modules too; `REQUIRED` is a lower bound |
| T-POKE, T-RM, T-RNG, T-BOUNDS, T-PACE, T-FLASH, T-PAINT | the band controller is unchanged; the stage uses its own rng stream; `takeFallRequest` runs after the test's `inspect` |
| `review_fixes.test.mjs` (`step` reads `Core.faulted`) | `step` keeps those reads; the stage step is added after them |

Traps (finding 10), so that no developer is tempted to edit a PR A test:
- `test_ley15_plugging_snippet_uses_loaders` counts `Loader {` blocks across **every** ```qml
  fence of Docs §14, the new §14.7–§14.10 included: no new fence contains a `Loader` (the preview
  copy of §16 is described in prose or in a ```js fence), and §14 never contains the phrase
  "copied into".
- T-STATIC's R3 regex `/shades|sunglass|konami|\bGLINT\b|\bLENS\b/i` reads raw text, comments
  included: the B2 magnifier is a "magnifier" or "loupe" in every module file, and no module file
  says "shades"; the Rust R3 test scans the whole module directory for `shades`.

New checks go into **new files only**: `tests/lock-eyes/mascot_*.test.mjs`,
`tests/lock-eyes/giant_*.test.mjs`, and a new invariants module
`tests/invariants/src/lock_eyes_mascot_contract.rs` (registered by one `mod` line in
`tests/invariants/src/lib.rs`, an addition, not a test edit). If a developer finds an existing
test failing, the production code is fixed; if impossible, stop and escalate to the owner.
The only foreseen exception is conditional (ruling O4): a second `Canvas` after a failed E-LEY6, which goes back to the owner first.

---

## 11. Test plan

### 11.1 Node contract suite (new files, `node --test`, no dependencies; run by `scripts/lock_eyes_tests.sh` unchanged)

Shared helpers go in a new `tests/lock-eyes/mascot_helpers.mjs` (PR A's `helpers.mjs` is not
edited): `makeStage`, `driveStage(stage, band, from, to, stepMs, inputFn, onFrame)`,
`pressAt/moveTo/releaseAt` event builders, `limbFacts(frame)`, `wallMap(frame)`.

| Test | PR | Asserts |
|---|---|---|
| T-FALL (LEY20) | B1 | 5 pokes within 4 s → `inspect` shows squeeze + `fallRequested` (PR A), then the next stage step is `"companion"`/`wobble`, band hidden; reduced → never; 4 pokes → never |
| T-SHAPE (LEY21) | B1 | every frame's outline is a valid parameter set (§4.1 bounds); morph notch → padlock and padlock → notch are monotonic in `pk`; no `resample(`/point lerp in the core (static); Classic constants exact |
| T-PAD (LEY21) | B1 | no mouth or keyhole class; shackle drawn with one lit fill style (+1 halo); shackle `shk` grows during `fall` only after `pk > 0.55` |
| T-SHACKLE (LEY22) | B1 | unlock: `rot` stays 0 until `lift > 0.85 liftMax`, settles at π ± 0.05 and `liftMax` ± 2 % within 1.2 s ("flat"); relock: `lift` stays up while `rot > 0.12`; reduced: no springs |
| T-LAND (LEY22) | B1 | landing class by rotation and speed (feet / sit / crash / impact); grow phases in order; legs appear before arms; arms emerge from the side edges |
| T-IK (LEY23) | B1 | reach clamp; joint continuity frame to frame (≤ speed cap); no NaN under storms; planted foot slip ≤ 0.1 dot per step while walking |
| T-ARMS (LEY24) | B1 (B2/B3 re-run on their behaviours) | over 10 simulated minutes and every scripted behaviour: rule 2 (hand outside by `out`, elbow out) for every non-front behaviour; rule 3 layer switch exactly at the edge crossing, never otherwise; legs back except seated; ≤ 2 limb endpoints on the floor in every grounded frame; seated legs in front; lying on a side |
| T-DRAG (LEY25) | B1 | tap on walker → `poked`, no throw; shake → dizziness rises; throw clamps; edge bounces keep it inside; dizzy landing → stagger |
| T-HOME (LEY26) | B1a | drop above 34 % → `fly` → notch, band visible, stage `"notch"`, Canvas rect back to the band; `home` weight 0 before 40 s; watchdog → notch in the same step |
| T-KEEPOUT (LEY28) | B1, B2, B3 | random keep-out sets (0–4 rects, invalid ones dropped, default when none): no ground-state walker bbox (limbs, props, trophy, particles) intersects a grown rect over 10 simulated minutes; `paintStage` ends with a `clearRect` of each rect on a recording context |
| T-GESTURE (LEY29) | B1a | press + release on the band with travel ≤ 6 px → exactly one poke in the release step (also at 0, 3 and 6 px); **two complete taps inside one step → two pokes; 30 taps at 8 Hz with 100 ms steps → 30 pokes**; a press outside every hit region → `stageAccepts` false; `cancel` drops a pending tap; queue overflow drops moves first, never a lone press or release; event times from `t` (a lagging step does not change a computed speed) |
| T-STAGE (LEY30) | B1 | Canvas rect switches only on mode changes; bounds of §9.1 under 10 min storms incl. NaN/Infinity events; pacing of §9.2; watchdog → 15 fps → home |
| T-FLASH-STAGE (LEY31) | B1, B2, B3, C | the PR A metric on **every** stage frame (at the stage's own frame times) inside the checked windows, rasterised by a new fast rasteriser in `mascot_helpers.mjs` on a downscaled 480 × 270 surface with windows scaled to it (`flash_metric.mjs` is reused read-only) |
| T-RM-STAGE (LEY31) | B1a | reduced: the stage is never entered over 30 simulated minutes of pokes, pulls and resting pointers (stays `"notch"`, no swipe, no giant) |
| T-PLAN-STAGE (LEY58) | B1a (extended per PR) | R1: an unchanged stage frame plans `null`; R2: boxes pixel-aligned, ≤ 8, never inside a keep-out rect; R3: coalescing in calm states, never before deep sleep; R5: no pixel change at rest between whole-dot steps; R7: partial + sprite paths equal `paintStage` within 2/255 after random scripts (Node rasteriser); per-mode arc-dot counters within §9.4 over scripted runs |
| T-LIB (LEY34) | B2 | every library entry exists, ends within its bound, never throws on random input |
| T-REPEAT (LEY35) | B2 | 10,000 picks per seed: no behaviour 3 times in a row; props penalised over the last 3; no throw reaction 3 times in a row |
| T-REST (LEY36) | B2 | 30 simulated minutes without pointer: time spent in `REST_CLASS` ≥ 55 % (M7 "rests most of the time"); `REST_CLASS` (one constant) = stand, sit (doze included), sleepLie, meditate, yawn, sigh, rock, look, lookHand, think |
| T-MOOD (LEY37) | B2 | decays and gates (annoyed: no dance, more taps) |
| T-PROPS (LEY38) | B2 | the 15 props, glyph signs from the 3×5 table only (no `fillText`), particle and decor caps |
| T-SOOS (LEY39) | B2 | scanning → lookUp, ok/unlocking → cheer with a shackle unlock then home, bad → facepalm or grumpy, alarm → panic then sigh, minute → pointClock when calm |
| T-EXTRAS (LEY40) | B2 | climb and lean only with a clock / field rect, and never inside it |
| T-POINTER (LEY42) | B3 | history caps; sense values on scripted paths |
| T-GAMES (LEY43) | B3 | each game on its scripted trigger; cooldowns; ≥ 2.5 s apart; annoyed gates; trophy is dots, no cursor change (static: no `cursorShape`) |
| T-SWIPE (LEY44) | B3 | one roll per resting pointer, 12 s cooldown, only in `"notch"` mode, never reduced |
| T-GIANT-ENTRY (LEY46) | C | pull past 35 % or flick → giant; short pull → spring back and **no** giant; refused for each gate of §7.1; never from the companion; 24 simulated hours of random non-pull input (feeds, keystrokes, clocks, taps; 250 ms steps, no rasterising) → never giant; an 8 px, 3 ms jitter on a poke → poke, not giant (flick minimum travel) |
| T-PULL-POKE (LEY47) | C | **v26 regression**: with the pull enabled, press on the band + release with travel ≤ 6 px → poke registered in the release step, not swallowed; 5 such taps within 4 s → fall; two taps inside one step → two pokes; travel 7 px down then release short → no poke, spring back |
| T-GIANT-EXIT (LEY48) | C | push up past threshold → shrink, short → falls back; double tap ≤ 400 ms → shrink (also when the first release and the second press share one step), slower → two ripples; keystroke during the grow → fast shrink from the current outline; keystroke during a pull → spring back, release refused; `lockerHooks` false while giant → shrink; **first `keystroke()` → phase `out` in that same step, 400 ms, and 30 random keystroke bursts each exit**; `passwordRejected`, each non-idle feed state, remote_view → shrink in the same step; **`alarm` true → no shrink for 10 simulated minutes, red steady eyes, then the first `keystroke()` shrinks it**; `unlocking()` → no wall in that step |
| T-GIANT-FAULT (LEY49) | C | an exception thrown by an injected painter → `faulted`, no wall; slow-frame storms → pitch, fps, then wall removed at once; one 300 ms frame → removed; feed `eyes: 0` → nothing drawn |
| T-WALL (LEY50) | C | pitch and dot cap at 1280×720, 1920×1080, 3840×2160; grid origin constant across live frames; outline morph by parameters |
| T-GIANT-BRAIN (LEY51) | C | library table, cooldowns, no activity among the last 2, rest share ≥ 50 % over 30 min without pointer, `heart` only on 14 February, `clock` only with a clock rect; pointer reactions on scripted paths; ripples ≤ 1 per 450 ms, dim dots only |
| T-WALL-INCR (LEY52) | C | the pixels after N incremental frames (tile blit + stamps + class diff) equal a full arc repaint of frame N within 2/255 (random scripts); the static field is blitted once per live phase; no arc per frame in the live phase; changed-dot and morph caps; canvas ≤ 2.1 MP |
| T-FLASH-GIANT (LEY53) | C | the WCAG metric on every frame (downscaled rasteriser of T-FLASH-STAGE) over enter, live, every activity, the alarm look, ripples, exits, a pull/exit/pull storm at the re-entry limit, and a storm of short pulls with spring-back |
| T-PACE-GIANT (LEY54) | C | intervals of §9.2; deep sleep stops the timer; a keystroke in deep sleep still exits at once |

Runtime: the whole suite (PR A + new) ≤ 90 s on the CI runner and ≤ 45 s on the owner's host
(flash windows are short scripted runs rasterised on every frame at 480 × 270; long runs never
rasterise);
long runs step the simulation without rasterising, as PR A.

### 11.2 Rust static invariants (`tests/invariants/src/lock_eyes_mascot_contract.rs`, new)

- `test_ley32_mascot_pointer_failsafe` — `onPressed` starts with `mouse.accepted = false` and
  calls `stageAccepts` inside `try`; the `MouseArea` `enabled` binding contains `!root.faulted`;
  `fault()` sets `stage = null`; `onPositionChanged`/`onReleased`/`onCanceled` are `try` blocks.
- `test_ley32_mascot_qml_items_unchanged` — still one `MouseArea`/`HoverHandler`/`Canvas`; the
  `MouseArea` has no `onClicked`, `onDoubleClicked`, `onPressAndHold`, `onWheel`; its
  `onPressed` sets `mouse.accepted` from `stageAccepts`; no `grabMouse`, `cursorShape`,
  `QCursor`.
- `test_ley32_mascot_core_files_present` — the new modules of §2.1 per PR.
- `test_ley55_giant_has_no_key_path` — no `Keys`, no key name or code (`Qt.Key_`, `"g"` toggle)
  in the module; `enterGiant` called only from `core/gesture.mjs`.
- `test_ley55_snippet_declares_hooks` — Docs §14 documents the `lockerHooks` and `keepOut`
  `Binding`s and states that `keystroke()` must be called on every key press including Escape.
- `test_ley55_hooks_are_void` — `passwordRejected`, `unlocking`, `keystroke` take no argument and
  return nothing (PR A constraint 18, extended to giant).
- `test_ley55_hooks_never_throw`, `test_ley55_locker_hook_calls_guarded` — §3.6.
- `test_ley55_probe_entry_points_gated` — `debugFall()`/`debugGiant()` return at once unless
  `probe === true`, only enqueue synthesized events, and no Docs §14 fence sets `probe`.
- `test_ley32_reference_mockups_trimmed` (B0) — `AI/reference/*.html` contain no `Konami`,
  `sunglass`, `shades`, `fonts.googleapis` and carry the "not shipped" header.

Rust code: none in the product (no setting change: `enabled` and `density` stay the only keys,
owner ruling R1); `soos-lockstatus` unchanged.

### 11.3 Offscreen QML probe

`scripts/lock_eyes_qml_check.sh` stays as it is (PR A contract). Each PR adds a **new** script
`scripts/lock_eyes_mascot_qml_check.sh` with the same isolation rules (offscreen, unset display
variables, temporary XDG directories, 10 s cap, fake feed, no `Process`, no sound) whose probe
`shell.qml` calls the item's test entry points (`debugFall()` in B1a, `debugGiant()` in C, both
compiled in but refused unless a probe-only property `probe: true` is set by the probe's
`Binding`; lockers never set it). Both only **enqueue synthesized pointer events** through the
queue of §3.3a (five taps on the band; a press, a 40 % downward move and a release with
`lockerHooks` true), so `enterGiant` keeps its single call site in the gesture core
(finding 12) and passes only when: the Canvas resized to the surface and painted (`stagePaints >
0`), a full fall-to-ground run reached `"companion"` without `faulted`, and (C) the wall painted
and a `keystroke()` call shrank it within 500 ms. It also re-checks F5 facts it relies on
(`mouse.accepted = false` path compiled; `Canvas.Image` content kept between paints by reading a
pixel with `getImageData` after an incremental frame). Run by `./save.sh` when `quickshell` is
present; recorded as E-LEY0 per PR.

### 11.4 Host checks (owner; recorded Pending in the matrix; never touched by agents; nothing audible)

- E-LEY5 (B1): look and feel on `mono-lock` (fall, morphs, padlock form, arm rule, drag, throw,
  home); the field keeps focus and typing works during and after dragging.
- E-LEY6 (B1), E-LEY7 (B2), E-LEY8 (B3): budgets of §9.4.
- E-LEY9 (C), additions of revision 3: the double-tap exit and the push-up exit; five fast
  pokes on the notch on the real pointer stack all count (M9); click-to-focus recovery while the
  giant takes clicks (mono-lock's `Face` focus timer); an injected throwing hook on a broken
  **preview copy** still unlocks the preview and types; the §12 strobe over the wall observed.
- E-LEY9 (C): with the owner's locker wired (`keystroke()` on every key incl. Escape,
  `passwordRejected()`, `unlocking()`, `lockerHooks: true`): pull into giant; type the password
  blind and press Enter → the first key starts the shrink, the password is accepted, the unlock is
  not delayed; Escape alone shrinks it; a face unlock while giant is shown is not delayed; a
  wrong password shrinks it before the error shows; with the §12.3 dry alarm the wall stays,
  turns red and leaves on the first key press; `rm lock-eyes.toml` while giant → wall gone
  within 1 s.
- E-LEY10 (C): budgets of §9.4.

---

## 12. Matrix rows (continue the `LEY` prefix)

| Row | Criterion | PR |
|---|---|---|
| LEY20 | Fall trigger: 5th poke → stage takes `fallRequested`; wobble → fall; band hidden while fallen; never in reduced motion | B1 |
| LEY21 | Padlock "Classic" form: constants, no mouth, plain one-colour shackle; outlines are parameter sets and morphs interpolate parameters only | B1 |
| LEY22 | Shackle growth and unlock gesture (spring up, half turn around the left leg, ends flat; relock in reverse); landing classification; grow phases (legs from under the body, arms from the side edges) | B1 |
| LEY23 | IK limbs: reach, continuity, speed cap, planted feet | B1 |
| LEY24 | The arm rule, legs behind, grounded poses without spider (≤ 2 limbs on the floor, sitting legs toward the viewer, lying on its side) | B1 (re-run B2, B3) |
| LEY25 | Drag, shake (dizzy), throw, edge bounces, landings and reactions | B1 |
| LEY26 | Home: put back near the top or by the brain; pack limbs and shackle, crouch, jump, spread into the notch; instant home on reduced motion or watchdog | B1 |
| LEY27 | Minimal brain: mood, weighted pick with history, eye follow | B1 |
| LEY28 | Keep-out rectangles: behaviour never enters them; every stage frame clears them; default rect | B1 (re-run B2, B3) |
| LEY29 | Gesture core and input: one `MouseArea`, geometry per mode, presses outside hit regions rejected to the locker, no click handlers, tap on the band pokes in the release step, cancel | B1 |
| LEY30 | Stage: single Canvas geometry switch, bounds, pacing, watchdog | B1 |
| LEY31 | Photosensitivity and reduced motion of stage frames | B1 (re-run B2, B3, C) |
| LEY32 | Static QML/JS invariants of the mascot (new contract module: pointer fail-safe, hooks never throw, probe gating); PR A contracts untouched; trimmed reference mockups (B0) | B0, B1a (extended per PR) |
| LEY33 | Host checks E-LEY5, E-LEY6 (pending owner) | B1 |
| LEY34 | Behaviour library complete and bounded | B2 |
| LEY35 | Non-repetition (behaviours, props, reactions) | B2 |
| LEY36 | Rests most of the time (≥ 55 % of time in `REST_CLASS`: stand, sit, sleepLie, meditate, yawn, sigh, rock, look, lookHand, think) | B2 |
| LEY37 | Mood dynamics and gates | B2 |
| LEY38 | Props, glyph signs, particle and decor caps | B2 |
| LEY39 | soos-state reactions (scan, ok with shackle unlock, bad, alarm, minute) | B2 |
| LEY40 | Locker-rectangle extras (climb the clock, lean beside the field) | B2 |
| LEY41 | Host check E-LEY7 | B2 |
| LEY42 | Pointer sense, bounded history, pointer out of the screen | B3 |
| LEY43 | Pointer games (catch with dotted trophy, pet, tickle, flinch, inspect, peekaboo, cuddle): triggers, cooldowns, mood gates, real cursor untouched | B3 |
| LEY44 | Notch paw swipe | B3 |
| LEY45 | Host check E-LEY8 | B3 |
| LEY46 | Giant entry only by the pull from the notch (rubber band, 35 % or flick, spring back), all gates, never automatic, never from the companion | C |
| LEY47 | Pokes on the notch are never swallowed by the pull (v26 regression) | C |
| LEY48 | Giant exits: push up, double tap, first keystroke (same step), auth/feed events shrink first (not the alarm: it stays and reacts, ruling O3), unlock removes at once | C |
| LEY49 | Giant fault safety: exception, watchdog, feed loss remove the wall at once | C |
| LEY50 | Pinned LED wall: pitch, dot cap, fixed grid, parameter morph | C |
| LEY51 | Giant brain and library: rest share, cooldowns, non-repetition, pointer reactions, ripples | C |
| LEY52 | Wall painter: static field cached once, stamped dots, class diff; equals a full repaint | C |
| LEY53 | Giant photosensitivity (WCAG general and red, ramps, re-entry limit) | C |
| LEY54 | Giant pacing and deep sleep | C |
| LEY55 | No key path into giant; hooks content-free and void; snippet declares the hooks | C |
| LEY56 | Host checks E-LEY9 (typing and unlock while giant, alarm keeps it until a key), E-LEY10 (budgets) | C |
| LEY58 | Stage paint discipline (no-op, dirty boxes, coalescing, sprites, no idle pixel motion, dot rates) and equivalence with the full painter | B1a (extended per PR) |
| LEY57 | Owner's `mono-lock` integration (§16) applied by an agent to the mono-lock section of `/etc/nixos/home.nix` per stage I1–I3; NixOS rebuild by the owner (pending) | A/B1/C |

## 13. Owner rulings on the questions of revision 1 (2026-12-14, binding; resolved)

| # | Question | Ruling |
|---|---|---|
| O1 | Giant mode in reduced motion | **Off**, as ADR 2026-12-14 item (4) says (§7.1 gate, §8) |
| O2 | Companion keep-out | **Yes**: the companion keeps the field, status and clock clear; the central 50 % × 50 % default applies when the locker gives no rectangles (§3.4) |
| O3 | Shrink on intruder alarm | **No.** "Typing on the keyboard deactivates giant": any key press is the way out (safeguard (b)). The alarm does not shrink the giant; it reacts (red, panic darting) and stays until a key press or an exit gesture. The other shrink-first triggers stay (wrong password, scan, prompt, remote-view notice) (§0.2 (f), §7.3, §7.4) |
| O4 | Second `Canvas` | Not asked: one Canvas; a second one only after E-LEY6 measures a problem, and any PR A test edit then goes back to the owner first (§2.3, §10) |
| O5 | Owner's locker integration | **Authorized**: agents may edit the **mono-lock section** of the owner's `home.nix` for this feature only, to wire the module, the hooks and the `Binding`s (§16). The owner rebuilds NixOS; agents never run `nixos-rebuild`, never restart `mono-lock.service` and never lock the session |

Owner question of revision 4, answered on 2026-12-15 (revision 5):

| # | Question | Default until answered |
|---|---|---|
| Q6 | The B1a red contract (`23703c61`) pins the companion Canvas to the **whole surface**: `mascot_stage.test.mjs` "LEY20 T-FALL … the Canvas covers the surface" and "LEY30 T-STAGE: the Canvas geometry changes only with the mode" (`companion: the whole surface`, `switches === 2`). Revision 4 prefers the smallest rectangle covering the active form, because the whole-surface texture upload (≈ 16 MB per paint at 2560 × 1600) may dominate once the dots are sprites. May the tester migrate these two assertions to "the Canvas covers the walker's bounding box (floor strip ∪ flight box, quantised)" if E-LEY6 or the §9.5 spike shows the upload over budget? | Keep the whole surface (tests unchanged); dirty boxes and sprites limit the raster work; ask again with the measured figures |

**Ruling on Q6 (owner, 2026-12-15)**, after the host window bench on the owner's Hyprland (2560 × 1600, scale 1.6; over eyes off: band 2.7 %, resting 1.6 %, walking 11.2 %, airborne 17.7 %): the two whole-surface assertions may change, and only them, so that the companion Canvas covers only the companion's area (the smallest rectangle around the active form, its shackle, limbs and shadow, plus a margin) and follows it as it moves.

No other test of `23703c61` conflicts with revision 4: the full painter `paintStage` keeps its
behaviour (every call draws; the keep-out, palette and flash tests use it), and the new partial
and sprite paths are additive, with their own tests (LEY58). `mascot_static.test.mjs` only needs
`Core.paintStage(` to appear in `onPaint`, which the full-repaint branch keeps.

## 14. Documentation and ADR

- `Docs/LOCKSCREEN_WIDGET.md` §14: new subsections per PR — 14.7 "The padlock companion" (B1),
  14.8 "Its library" (B2), 14.9 "Pointer games" (B3), 14.10 "Giant mode and its safeguards"
  (C), with the §3.5 `Binding`s, the hook requirements, the keep-out rules, reduced motion,
  photosensitivity and costs; §14.4 and §14.6 refreshed.
- `AI/BACKLOG.md` section "Lock-Screen Eyes Companion (GitHub #840)": B1a rewrites the stale
  ranges "LEY20–LEY39 (PR B), LEY40–LEY49 (PR C)" to this spec's PRs (B0, B1a, B1b, B2, B3, C)
  and rows LEY20–LEY57 (finding 13).
- ADR draft for `AI/DECISIONS.md` (added by PR B1, amended by C):

**[2026-12-14] Lock-Screen Mascot: Padlock Companion and Giant Mode (GitHub #840, Linear
SOOS-63; owner rulings of 2026-12-14; spec `AI/architect_spec_lock_eyes_mascot.md`)**: (1) The
mascot is polymorphic: the notch (PR A band), the "Classic" padlock (no mouth, plain white
shackle, unlock = spring up, half turn around the left leg, ends flat) when it moves, and the
pinned full-screen LED wall in giant mode; morphs interpolate shape parameters, never points.
(2) One arm rule (side-edge shoulders, everyday hands outside with elbows out, front gestures
switch layer only at the edge crossing, legs behind, no spider poses). (3) Still one `Canvas`,
one `MouseArea`, one `HoverHandler`, two QML files and two `Loader`s: the canvas switches
between the band and the surface; every gesture is resolved in the core on release (no click
handlers), presses outside the mascot are rejected to the locker; nothing takes focus or reads
keys. (4) **Amends item (4) of ADR 2026-12-14 "Opt-In Lock-Screen Eyes Companion"**: giant
mode covers the whole screen, the password field included (owner ruling of 2026-12-14), with
safeguards: focus never moves; the first `keystroke()` (any key) shrinks it while the key still
reaches the field; unlock is never delayed and removes it at once; any fault or feed loss
removes it at once; it is entered only by pulling the notch down and only when the locker
declares its hooks; an auth error, prompt, scan or remote-view notice shrinks it first; an
intruder alarm does not (the giant reacts and stays until a key press); it is off in reduced
motion.
The companion keeps locker-supplied rectangles clear. (5) Pure ES-module core, Node contract
tests, no new Rust, no new setting.

## 15. Revision log

| Rev | Date | Change |
|---|---|---|
| 1 | 2026-12-14 | First version; supersedes PR A spec §6/§7; owner rulings M1–M10 recorded, M10 safeguards (a)–(f) resolved with "shrink first" for (f) |
| 2 | 2026-12-14 | Owner rulings O1–O5 on the revision 1 questions (§13): giant off in reduced motion; companion keep-out confirmed; the alarm no longer shrinks the giant (it reacts and stays until a key press); second Canvas only after measuring; agents authorized to integrate into the owner's mono-lock (§16, matrix LEY57). §0.2 (f), §2.3, §3.4, §7.1, §7.3, §7.4, §8, §10, §11, §12, §14 adjusted |
| 3 | 2026-12-14 | Plan evaluation (`AI/plan_evaluator_report.md`, REVISION_REQUIRED): every finding resolved, see the table below |
| 4 | 2026-12-14 | PR A merged (`02fa63ef`) after its paint-cost fix (`0d1d1697`): §9.5 paint discipline and measured cost model (R1–R7, sprites, measurement spike); §9.4 budgets re-derived per mode; §2.3 smallest covering Canvas (companion stays whole-surface pending Q6); §7.5 giant wall = static tile cached once + stamped dots + class diff, canvas ≤ 2.1 MP, doze breathing moved to the eye halos; T-PLAN-STAGE and LEY58 added, T-WALL-INCR pixel-compared; open PR A host follow-ups listed (asleep visible run, E-LEY2, E-LEY0 live) |
| 5 | 2026-12-15 | Owner ruling on Q6: the companion Canvas is a square around the walker (48 px margin, 32 px step) that follows it instead of the whole surface (§2.3); the two whole-surface assertions of `23703c61` (T-FALL "the Canvas covers the surface", T-STAGE "companion: the whole surface" with its geometry-changes-only-with-the-mode check, `switches === 2` kept for mode switches) are migrated to bound the companion; the painters take the Canvas origin; a moved Canvas repaints its whole rectangle |
| 6 | 2026-12-15 | Host walking gate (E-LEY3, §9.4): the first fully visible run measured walking at +7.2 % (budget 5 %) with the 352 px square Canvas, whose whole image every walking paint uploads; the companion Canvas margin goes from 48 to 24 px (67 % of the area; a rectangle was tried and resized the Canvas twice per throw, doubling the airborne cost); sprites are read in device pixels and blitted 1:1 (at scale 1.6 a logical read cut the padlock and a logical destination blurred every dot); owner ruling of 2026-12-16: the floor states paint at 30 fps for a smooth walk, and the active budget becomes ≤ +15 % |
| 7 | 2026-12-16 | Owner ruling "just port the mockup onto the lock screen" (B1b + B2 restarted, walkthrough 425): the companion is the reference mockup's own `Walker` (`core/mascot_walker.mjs`, a mechanical conversion of the whole class: brain, behaviour library, props, particles, soos reactions, IK limbs and the arm rule) and the part of its `EyeSim` the companion needs (`core/mascot_eyes.mjs`), with the mockup's constants, timings and weights. It no longer draws on the Canvas: its drawing code runs against a recording context (`core/mascot_canvas.mjs`; every arc becomes a dot record) and a GPU dot renderer shows the records with pooled QtQuick `Image` items sharing a disc texture (`core/mascot_plan.mjs`, `core/mascot_texture.mjs`), translucent overlapping glows in offscreen layers (lit once, as a canvas fill), the body plate a `Shape`, the sleepy "z" a `Text`. Host measurement that decided it: 1,300 moving dots at 30 fps cost 89–90 % of a core on a Canvas (`Image` and `FramebufferObject` targets) and 7.8 % as `Image` items. The stage of B1a keeps the notch, its pokes and its tests; the QML takes the band's fall request before the stage and runs the companion instead (`core/mascot.mjs`). §2.3 (single Canvas) and §9.5 (sprite discipline) now cover the band only; the companion paces at 30 fps, 20 fps in a resting behaviour (§9.2). Keep-out (§3.4) is kept as rendering and floor rules on top of the mockup: no dot or plate on a rectangle, walk targets never across one, a stand in one left by a walk (a run when far), the climbed clock's top kept above it. Pointer games (B3) and giant mode (C) stay out |
| 8 | 2026-12-16 | Owner ruling on the host check of revision 7 (resting 18.4 %, walking 25.4 %, airborne 32.3 %, free run 25.9 %): ship this quality; §9.4 budgets for the ported companion become walking ≤ 27 %, airborne ≤ 34 % (transient), free run ≤ 28 %, resting ≈ 5 %. Resting is met by drawing only visible changes: at rest the mockup's simulation runs every step with its timings, a step is drawn when the eyes or the behaviour change and every 200 ms otherwise (walkthrough 425 §8). The B1a stage's unused companion paths and their tests stay as they are |
| 9 | 2026-12-16 | PRs B3 and C as one PR (walkthrough 426), ported from the mockup like revision 7: the pointer games are the mockup's own `Walker.pointerPlay` (switched on in `core/mascot.mjs`, kept on the floor span they start from), the notch paw is `core/swipe.mjs`, giant mode is `core/giant.mjs` (the mockup's `EyeSim` giant methods on the eye model, whose `update`/`eyes` regain the mockup's giant lines). §7.5 is replaced for the GPU renderer: the wall is `core/wall.mjs`, one pooled `Image` per lattice dot inside a lattice item that moves and scales with the grow, shrink and pull (morph frames move one item), a pinned live wall writes only class changes, only the eyes' and overlays' boxes are classified, ripples only touch their ring band; the halo is direct (one item per lit dot, no offscreen layer: overlaps between two lit dots are slightly brighter than the mockup's fill); T-WALL-INCR compares the item model with a full classification of each frame. §9.2: the wall is stepped on every display frame (the `FrameAnimation` of walkthrough 427) while it animates, 66 ms at rest, 100 ms dozing, 0 in deep sleep. Safeguard (f) on a host that reports `scanning` continuously (coordinator, 2026-12-16; open owner question): the feed exit is edge-triggered (a change into a non-idle state, or the remote view turning on, shrinks the wall; a persisting state does not), a scan older than `GIANT_SCAN_REACT_MS` = 4 s neither blocks the pull nor keeps the giant's scan look (approved by the owner, 2026-12-16). The static LEY55 checks are Node tests (`giant_static.test.mjs`): `tests/invariants/src/lib.rs` stays untouched. The `G` key toggle stays dropped; typing shrinks the giant |

### Revision 3: plan-evaluator findings and their resolution

| # | Finding | Resolution |
|---|---|---|
| 1 | BLOCKING: a throwing locker hook can block the unlock or drop keys | §3.6: every locker-side call is the first statement inside its own `try/catch`; module hook bodies are single `try` blocks that only set bounded flags and call `nudge()`/`step(0)` (which catch); Bindings that call functions compute in a `try` function returning `[]`; §0.2 (b)(c), §16 I1 rewritten; static tests `test_ley55_hooks_never_throw`, `test_ley55_locker_hook_calls_guarded`; E-LEY9 adds a throwing hook on a broken preview copy |
| 2 | MAJOR: one press/move/release per step loses taps and breaks double taps | §3.3a ordered, bounded FIFO (32 events, moves dropped first, never a lone press or release, immediate `step(0)` on release, cancel and 8 pending); consumed in arrival order; T-GESTURE and T-PULL-POKE add two taps per step, 30 taps at 8 Hz, release + press in one step as a double tap |
| 3 | MAJOR: §16 deadlock and no load-safety net | §16: stages applied from the PR branch before the merge (owner builds with `--override-input`); before each stage a clean `/etc/nixos` work tree, commits before and after, `nix-instantiate --parse`, an offscreen scene probe of the extracted `monoLockQml` in preview mode, distinct preview ids; owner checks `is-active` and a preview run; one-command rollback `nixos-rebuild switch --rollback`, source `git revert`, TTY `loginctl unlock-session`; agents never run `nixos-rebuild` |
| 4 | MAJOR: pointer fail-safe not pinned | §3.1–§3.2: `mouse.accepted = false` first, `stageAccepts` inside `try` (throw → `fault()`); `enabled` bound to `!root.faulted` and a live stage; `fault()` drops the stage; `rebuild()` recreates it in `"notch"`; other handlers only enqueue inside `try`; static `test_ley32_mascot_pointer_failsafe` |
| 5 | MINOR: keystroke details | `keystroke()` body pinned statically (`step(0)` when not in `"notch"`); keystroke during the grow reverses into the fast shrink; during a pull: spring back, release refused (§7.1, §7.4, T-GIANT-EXIT) |
| 6 | MINOR: QML backstop, dynamic `lockerHooks` | §7.4 backstop: still `"giant"` and not shrinking 1 s after a keystroke → `fault()`; `lockerHooks` false while giant → shrink (§3.5, T-GIANT-EXIT) |
| 7 | MINOR: watchdog routing, timer rule | §2.3 cost routing (band cost to `reportFrameCost`, then `faulted`, as `review_fixes` pins; stage cost to `reportStageCost`); §9.2 minimum of the non-zero intervals |
| 8 | MINOR: texture upload and full clears | §9.4: upload cost stated, compositor CPU recorded in every budget check, dirty-rectangle clears in companion mode (≤ 8), reduced-resolution `canvasSize` fallback that keeps one Canvas |
| 9 | MINOR: flash and long-run test budget | T-FLASH-STAGE/T-FLASH-GIANT rasterise every frame with a new 480 × 270 rasteriser in `mascot_helpers.mjs` (`flash_metric.mjs` reused read-only); T-GIANT-ENTRY 24 h at 250 ms steps without rasterising; a short-pull storm added |
| 10 | MINOR: traps in PR A tests | §10 "Traps": no `Loader` in any new §14 fence, no "copied into"; the magnifier never says "lens", no file says "shades" |
| 11 | MINOR: reduced-motion contradictions | reduced motion is fixed per lock; the stage is never entered in reduced motion (§4.7, §6); T-RM-STAGE and T-HOME rewritten |
| 12 | MINOR: probe entry points | `debugFall()`/`debugGiant()` only enqueue synthesized events through the queue, gated on `probe === true`, never set by lockers; `test_ley55_probe_entry_points_gated` (§11.3) |
| 13 | MINOR: bookkeeping | backlog ranges rewritten in B1a (§14); mockups moved to LEY32 (B0), LEY41 is E-LEY7 only; `REST_CLASS` listed in LEY36 and T-REST; B1a auditor constraints supersede PR A constraints 19 and 25 (§3.6) |
| 14 | MINOR: size of B1 | B0 (docs-only mockups), B1a (stage, queue, gestures, keep-out, limbless fall and home), B1b (IK, arm rule, grounded poses, throws) (§1) |
| 15 | MINOR: I2 leaves interactive UI uncovered | I2's fourth rectangle is the bottom row `foot`; any `kind` other than field/clock is a plain keep-out (`""` accepted); the `mapToItem` refresh dependency is stated (§3.4, §16) |
| 16 | MINOR: alarm composite, static wall | §8: T-FLASH-GIANT covers module frames only, the vignette composite is an E-LEY9 observation; OLED burn-in risk of a static wall documented |
| 17 | MINOR: accidental flick | `PULL_FLICK_MIN = 0.05` of the surface height also required for a flick (§3.3, §7.1); T-GIANT-ENTRY jitter case |
| 18 | MINOR: time base for speeds | events carry `t = Date.now()` from QML; deltas monotonic and clamped to [1, 1000] ms (§3.3a) |
| 19 | MINOR: E-LEY9 incomplete | E-LEY9 adds the double-tap and push-up exits, fast real pokes (M9), click-to-focus recovery, the throwing-hook preview check, the strobe composite (§11.4) |
| 20 | MINOR: C's dependency on B3 | the pointer velocity estimator lives in `core/pointer.mjs`, created in B1a; B3 adds the games; C depends on B1a only (§1, §7.3) |

## 16. Integration into the owner's `mono-lock` (owner ruling O5)

**File**: `/etc/nixos/home.nix`, the Nix string `monoLockQml = pkgs.writeText "mono-lock.qml" ''…''`
(about lines 383–1795 today; the `ShellRoot { id: root` of the lock scene, its functions
`succeed()`, `fail()`, `key(event)`, the `WlSessionLock { WlSessionLockSurface { id: surf; Face {…}; AlarmVignette {…} } }`
block and the `component Face: Item { id: face … }` with the items `centre` (clock, date, field
and status column), `clock` and `pill` (the password field)). Facts read, never edited by this
spec: `Face` holds the focus and handles every key through `root.key(event)`, which returns early
while `phase` is `checking` or `ok`; `succeed()` serves both the PAM success and logind's
`Unlock` (face unlock); `fail()` is the wrong password.

**Rules** (owner ruling O5, made workable by finding 3): agents edit **only that mono-lock
section**, only for this feature. Agents never run `nixos-rebuild`, never restart
`mono-lock.service`, never lock or preview the live session; the owner rebuilds and runs the host
checks. Comments in the edited Nix file follow that file's existing language. Module paths: the
soos package data directory the owner's flake installs (`/run/current-system/sw/share/soos/quickshell/SoosLockEyes/`
when soos is in the system profile, else the package path interpolated with `${…}` from the
`soos` flake input; never a literal store hash). Inside the Nix `''…''` string, no `''` and no
unescaped `${` may appear in the added QML.

**Order: stages are applied from the PR branch before the merge** (this resolves the deadlock:
PR A's merge needs E-LEY1/E-LEY2, which need the wiring). For a stage `k` tied to PR `P`:

1. **Agent, read only**: `git -C /etc/nixos status --porcelain` must be empty, else stop and ask
   the owner.
2. **Agent**: `git -C /etc/nixos commit --allow-empty -m "soos lock-eyes: before stage k"` (local,
   never pushed), then edit the mono-lock section.
3. **Agent, checks before handing over** (all must pass, else `git -C /etc/nixos checkout -- home.nix`
   and stop):
   - `nix-instantiate --parse /etc/nixos/home.nix > /dev/null` (read only, no build);
   - extract the `monoLockQml` text to the session scratchpad (Nix `''$` and `'''` un-escaped,
     `${…}` interpolations replaced by the checkout's module path and probe stubs) and load it
     with a **scene probe** under PR A's probe isolation rules (offscreen, display variables
     unset, temporary `HOME` and XDG directories, 10 s cap), with `MONO_LOCK_PREVIEW=1`, so the
     scene opens its preview window and never `WlSessionLock`; it passes when no QML error line
     (`ReferenceError`, `TypeError`, `SyntaxError`, `is not a type`, `Cannot assign`, `Duplicate id`)
     appears and the process is still alive at the cap. Before the first run the agent reads the
     scene's preview-mode `Process` items and records that none locks, unlocks or plays sound;
   - the preview copy uses its own ids (`soosEyesPreviewFeedLoader`, `soosEyesPreviewLoader`,
     `soosPreviewFace`), never the lock surface's.
4. **Agent**: `git -C /etc/nixos commit -am "soos lock-eyes: stage k (PR P)"` (local); records the
   diff and the probe output in the PR's walkthrough.
5. **Owner**: builds with the PR branch, e.g. `sudo nixos-rebuild switch --override-input soos
   'git+file:///home/belzebuth/Documents/soos?ref=<branch>'` (agents never run it), then
   `systemctl --user is-active mono-lock` and a `MONO_LOCK_PREVIEW=1` run **before** relying on the
   lock, then the host checks.
6. **Rollback, one command**: `sudo nixos-rebuild switch --rollback` (previous generation). The
   source is reverted with `git -C /etc/nixos revert --no-edit <stage-commit>`. If a broken scene
   ever leaves a locked session with a dead locker: switch to a TTY and run
   `loginctl unlock-session`. All three are written in the walkthrough.
7. After the merge, the owner rebuilds from `main` as usual and the stage stays. If the PR is
   abandoned, the agent reverts the stage commit and the owner rebuilds.

| Stage | With | Exact change |
|---|---|---|
| **I1** | PR A (before its merge, steps above) | (1) at the `ShellRoot { id: root` level: the Docs §14 part A (`soosEyesAllowed`, the feed `Loader` with `active: root.soosEyesAllowed && (root.active \|\| root.preview)`, `soosEyes`) and `property var soosEyesItem: null`; (2) **first statement** of `key(event)`, before its early return: `try { if (root.soosEyesItem) root.soosEyesItem.keystroke(); } catch (e) {}` (every key, Escape, Enter and F-keys included; no argument); (3) first statement of `fail()`: `try { if (root.soosEyesItem) root.soosEyesItem.passwordRejected(); } catch (e) {}`; (4) first statement of `succeed()`: `try { if (root.soosEyesItem) root.soosEyesItem.unlocking(); } catch (e) {}` — the guard swallows any throw, so the unlock and the key always proceed (§3.6); (5) inside `WlSessionLockSurface { id: surf`, after `AlarmVignette`: `id: soosFace` on the `Face`, the part-B `Loader` (`id: soosEyesLoader`, `anchors.fill: parent`, `active: root.soosEyesAllowed && root.soosEyes > 0 && surf.screen === Quickshell.screens[0]`), the feed `Binding` of §14, and `Binding { target: root; property: "soosEyesItem"; value: soosEyesLoader.item; when: soosEyesLoader.item !== null }`. The `AlarmVignette` keeps `z: 1000`, above the eyes |
| **I2** | PR B1a (before its merge) | in `component Face`: `function soosKeepOutRects() { try { const r = (it, kind) => { const p = it.mapToItem(face, 0, 0); return { x: p.x, y: p.y, w: it.width, h: it.height, kind: kind }; }; return [r(pill, "field"), r(clock, "clock"), r(centre, ""), r(foot, "")]; } catch (e) { return []; } }` and `readonly property var soosKeepOut: (face.reveal + face.width + face.height) >= 0 ? soosKeepOutRects() : []` — the fourth slot is the bottom row `foot` (user chip, media, battery, power actions) so the walker never swallows a press on them (finding 15); `mapToItem` is re-evaluated only through the `reveal`, `width` and `height` dependencies, so a layout that moves without them is refreshed at the next reveal; in `surf`: `Binding { target: soosEyesLoader.item; when: soosEyesLoader.item !== null; property: "keepOut"; value: soosFace.soosKeepOut }` |
| **I3** | PR C (before its merge) | in `surf`: `Binding { target: soosEyesLoader.item; when: soosEyesLoader.item !== null; property: "lockerHooks"; value: true }` (true because I1 wired all three hooks) |

The preview window (`LazyLoader { active: root.preview; FloatingWindow { Face … } }`) gets the
same part B, keep-out and hooks `Binding`s at I1–I3 (without the `screens[0]` comparison), so the
owner can try everything with `MONO_LOCK_PREVIEW=1` before locking. Each stage is recorded in the
walkthrough of its PR (diff of the mono-lock section) and in matrix row LEY57; the host checks
E-LEY1–E-LEY10 run only after the owner's rebuild.
