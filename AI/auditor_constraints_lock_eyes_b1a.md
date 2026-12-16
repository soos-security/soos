## Audit Constraints — GitHub #840, mascot PRs B0 and B1a (padlock companion stage)

Phase 3 audit of `AI/architect_spec_lock_eyes_mascot.md` revision 4 (`3d6e1d50`), the plan
evaluation (`AI/plan_evaluator_report.md`, APPROVED on revision 3, MINOR findings N1–N6 open)
and the red contract `23703c61` (`AI/tester_contract_lock_eyes_b1a.md`) on
`feat/lock-eyes-mascot`, rebased on `main` (PR A merged as `02fa63ef`). PR A constraints C1–C35
(`AI/auditor_constraints_lock_eyes_a.md`) stay in force, except C19 and C25, which constraints 4
and 8 below supersede (spec §3.6, finding 13).

Read: the spec (revision log, §0–§4, §8–§16), the plan evaluation, the tester contract, the
PR A constraints, `LockEyesEyes.qml`, the B1a core stubs (`stage`, `gesture`, `shape`,
`padlock`, `stagepaint`, `index`), `tests/lock-eyes/mascot_*.mjs`, PR A's `helpers.mjs`,
`static.test.mjs` and `painter.test.mjs`, `tests/invariants/src/lock_eyes_mascot_contract.rs`, and
the two source mockups in the maintainer's handoff folder (read only).

### Checks run (2026-12-14, on `3d6e1d50`)

| Check | Result |
|---|---|
| `time scripts/lock_eyes_tests.sh` (Node 24.19) | 188 tests: 128 pass, 60 fail (exactly the 18 + 22 + 10 + 5 + 2 + 3 red tests of the contract; all 120 PR A tests green). Wall time **13.9 s** on the stubs (user 40.7 s). The two T-FLASH-STAGE tests already take 4.7 s and 3.2 s with a painter that draws nothing |
| `CARGO_TARGET_DIR=…/soos/target nix develop --command cargo test --locked -p soos-invariants lock_eyes` | 24 tests: 14 pass (13 `lock_eyes_contract` + `test_ley55_single_try_checker`), 10 fail as the contract states |
| Grep of the new core stubs for `console`, `Math.random`, `Date`, `performance`, timers, `Path2D`, `fetch`, `XMLHttpRequest`, `WebSocket`, `eval`, `??`, spread, `async`, `await`, `require`, `process`, `Buffer`, `TextEncoder`, `structuredClone`, `Intl` | none |
| Grep of the module QML for `console`, `http`, sound, media, clipboard and file writes | none (the only `Process` is PR A's feed) |
| Grep of the new Rust contract for `unsafe`, `std::net`, `Command::new` | none; its `unwrap`/`expect`/indexing sit under the same scoped `allow` with a `reason` as PR A's contract (test runner) |
| Grep of the new Node tests for `child_process`, network, `spawn`, file writes, sound, `loginctl`, `hyprctl`, `/etc/nixos`, `~/.config/soos` | none; the tests only read repository files |
| Source mockups (handoff folder) | both load Google Fonts; v27 documents the sunglasses Konami code; both contain the word `lens` (a shape case and a path variable); the form study keeps the `tall`, `chunky` and `slim` candidates. No other network URL, no storage or audio API |

### Judgement of the tester's resolved ambiguities

| # | Choice | Verdict |
|---|---|---|
| 1 | Drag, shake, throw and cancel encoded in B1a through the gesture core, without limbs or landing reactions | **Accepted.** It is the §3.3 table, not B1b's limb work. It also pins the safety-relevant bounds early (throw clamps, airborne ≤ 6 s, walker inside the surface, cancel → zero velocity). |
| 2 | `pk` non-decreasing during `fall`, non-increasing during `fly`, within [−0.25, 1]; the back-out overshoot goes to the other parameters | **Accepted**, with constraint 21. A negative `pk` must never extrapolate an outline past the §4.1 bounds. |
| 3 | Keep-out behaviour checked on the ground after a 3 s grace; random sets leave the right quarter of the floor free | **Accepted for the tests.** The spec does not say what happens when the floor is fully covered, and the owner's I2 wiring adds the bottom row `foot`, which may span the full width. Constraint 24 makes that case safe (home) and constraint 37 makes stage I2 check it. |
| 4 | The stage watchdog acts inside `reportStageCost`: the 10th consecutive slow frame switches to `"notch"` at once | **Accepted**: faster is safer. `reportStageCost` runs inside `onPaint`, so constraint 15 makes the QML apply the geometry change outside `onPaint` and never leave the stale walker image on screen. |
| 5 | "Reaches the ground" allows 30 s, to leave room for B1b's grow phases | **Accepted.** It is a test horizon, not a product bound; the 6 s airborne cap (§9.1) stays separate and is tested. |

### Ruling on owner question Q6 (whole-surface companion Canvas)

Keeping the two assertions (`mascot_stage.test.mjs`: "companion: the whole surface" and
`switches === 2`) is **safe**. The Canvas takes no input: the `MouseArea` has its own
`stageHitRect` and rejects every press outside the mascot. Transparent pixels and the keep-out
`clearRect`s leave the locker visible, and memory stays inside the +40 MB companion budget
(2560 × 1600 × 4 B ≈ 16.4 MB image, plus at most one texture copy).

It is **not proven to be within the CPU budget**. A `Canvas.Image` paint re-uploads the whole
image, whatever the dirty boxes are: about 16 MB per paint. At the 15 fps limb cap that is about
245 MB/s of copy, and at the 30 fps airborne rate about 490 MB/s. The default (keep the tests,
re-ask with figures) is right if the measurement comes first (constraint 32). Neither the
developer nor the tester may change these assertions without the owner. The first mitigation that
needs no test change is a reduced `canvasSize` in companion mode: the tests pin
`stageCanvasRect`, not the canvas resolution.

### Superseded PR A constraints

- **C19** ("the `MouseArea` covers the module's bounding box only") is replaced by constraint 5:
  the hit rectangle follows `stageHitRect`.
- **C25** (the unguarded `if (item) item.hook()` locker call) is replaced by constraint 8: the
  guarded one-liner.

Every other PR A constraint applies unchanged to the new code. No PR A test, invariant or
allow-list may be edited (spec §10). The only test file edits B1a may make are the ones in the
contract: additive re-exports, the `mod` line and the pending matrix rows.

## Constraints

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| **Lock-out safety (hooks, unlock, faults)** ||||
| 1 | Each of `passwordRejected()`, `unlocking()` and `keystroke()` takes no argument, returns nothing and has a body that is exactly one `try { … } catch (e) {}`. The `try` only sets PR A's bounded counters (`pendingRejected ≤ 3`, `pendingUnlock`, `pendingStrokes ≤ 7`), restarts the backstop `Timer` (`keystroke()` only), and calls `root.nudge()` or `root.step(0)`, which catch internally. Nothing in a hook is awaited, loops, allocates per call, or reads the key. | `LockEyesEyes.qml` hooks | `test_ley55_hooks_never_throw`, `test_ley55_hooks_are_void` (C), `test_ley55_single_try_checker` |
| 2 | Unlock is never delayed. `unlocking()` only sets a flag and steps. No hook, step or paint calls back into the locker, waits, or blocks. A synchronous `step(0)` from a hook never paints synchronously: it only calls `requestPaint()`. A stage step that a hook triggers costs at most the stage step itself, with no full-surface work. Record the Node bench of `stageTick` worst case (informative, < 2 ms) in the walkthrough. | `keystroke`, `unlocking`, `step` | review; bench line in the walkthrough |
| 3 | Any fault removes the stage. An exception in `stageTick`, `stageFrame`, `planStage`, `paintStage*`, `stageAccepts` or any queue call → `root.fault()`, which sets `faulted`, `ctrl = null`, `stage = null` and `lastFrame = null` and stops every timer, including the backstop. The Canvas is hidden for the rest of the lock. The stage watchdog's "home at once" (§9.3) is the non-fault degrade path. A fault is never converted into "keep drawing the last frame". | `fault`, `step`, `onPaint`, `MouseArea` handlers | `test_ley32_mascot_pointer_failsafe`; T-STAGE watchdog; review |
| 4 | `lockerHooks` gates **giant mode only** (§0.2 (b), §3.5). In B1a no code path reads it to enter anything. A missing or false `lockerHooks` leaves the companion stage available, as the contract requires (the helper default is `false` and the fall must still happen). This is safe because the companion never covers the field (constraints 22–24) and needs no key to leave. The brief's "a missing `lockerHooks` disables the stage" applies to the giant stage (C), where it is mandatory. | `core/stage.mjs` | T-FALL with `lockerHooks: false`; C's T-GIANT-ENTRY gate |
| **Focus and keys** ||||
| 5 | Still exactly one `MouseArea` (`Qt.LeftButton`, `preventStealing: false`, `hoverEnabled: false`, no `onWheel`, `onClicked`, `onDoubleClicked` or `onPressAndHold`, default `propagateComposedEvents`), one passive `HoverHandler` and one `Canvas`. The `MouseArea` geometry is `stageHitRect(stage)` (supersedes C19), applied from `step()`. `enabled` is `!root.faulted && root.stage !== null` plus an item that stays visible in the stage modes: never PR A's `band.visible` if the Canvas hides while the walker is shown. Remove PR A's `onClicked`; pokes come only from the core. | `LockEyesEyes.qml` `MouseArea` | `test_ley32_mascot_qml_items_unchanged`, `test_ley32_mascot_pointer_failsafe`, PR A LEY15 |
| 6 | `onPressed`: the **first** statement is `mouse.accepted = false`. Then, inside `try`, the press is mapped to surface coordinates (`mapToItem(root, …)`), non-finite values are refused, and `mouse.accepted = Core.stageAccepts(stage, x, y) === true`. Only an accepted press is enqueued. `catch` sets `mouse.accepted = false` and then calls `root.fault()`. A press outside the notch outline or the walker hit box is refused and reaches the locker unchanged. | `onPressed`, `core/stage.mjs::stageAccepts` | `test_ley32_mascot_pointer_failsafe`; T-GESTURE "presses outside every hit region are rejected" |
| 7 | Nothing sets `focus`, calls `forceActiveFocus`, `grabMouse`, `grabToImage` or `cursorShape`, or adds `Keys`, `Shortcut`, `FocusScope` or a text item (PR A C18 unchanged). No key name or code appears in the module. `debugFall()` adds no key path. | module QML | PR A LEY15; `test_ley32_mascot_qml_items_unchanged`; grep `Qt.Key_\|Keys\.\|focus\s*:` = 0 |
| 8 | Every locker-side hook call documented in Docs §14 and in any walkthrough's mono-lock diff is `try { if (<item>) <item>.<hook>(); } catch (e) {}` on one line, as the **first statement** of its caller (supersedes C25). The `keepOut` value is computed in a function whose own `try` returns `[]`. No Docs §14 ```qml fence adds a `Loader` or sets `probe`, and §14 never says "copied into" (PR A traps). | `Docs/LOCKSCREEN_WIDGET.md` §14.7, walkthrough | `test_ley55_locker_hook_calls_guarded`, `test_ley28_snippet_documents_keep_out`, `test_ley55_probe_entry_points_gated`, PR A LEY15 |
| 9 | The backstop `Timer` (N5): exactly one, `interval: 1000`, `repeat: false`, with an `id`. It reads `Core.stageMode(root.stage)` inside `try`: still `"giant"` → `root.fault()`, and a throw → `root.fault()`. It never runs `Core.stageTick` or `root.step`. `keystroke()` restarts it by id. It is stopped by `fault()` and when the item is destroyed. In B1a it can never fire a fault, because no giant exists yet. | `LockEyesEyes.qml` | `test_ley55_keystroke_backstop_has_own_timer` |
| **Pointer queue (§3.3a, N4)** ||||
| 10 | `pushPointerEvent` is O(cap) at most, allocates no more than one event object, and never grows past `POINTER_QUEUE_CAP = 32`. A move replaces a move that is last in the queue. Overflow drops the oldest move first, then the oldest complete press–release pair. A lone press or release is never dropped. `dropped` saturates at `Number.MAX_SAFE_INTEGER`. It returns `true` only for press, release and cancel. Unknown `type`, `null`, non-objects and non-finite `x`/`y` are refused before they enter the queue. A non-finite `t` is replaced by `previous + 1` at consumption time. | `core/gesture.mjs` | T-GESTURE queue tests (1000 Hz drag ≤ 3 immediate steps, queue ≤ 2 between frames, 100,000-event storm) |
| 11 | No step storms. The QML calls `root.step(0)` only when `pushPointerEvent` returns true. There is no "N pending" rule. Moves are never stepped immediately. An immediate step only requests a paint, and Qt coalesces paints to one per frame. Events are stamped with `Date.now()` in the QML handler, never in the core. | `MouseArea` handlers | `mascot_static.test.mjs` LEY29 (no `pending…length >= 8`, `Date.now()`, `step(0)` on release and cancel) |
| 12 | The core consumes every queued event in one step, in arrival order, with deltas clamped to [1, 1000] ms. At most one gesture is active at a time. A press during an active gesture cancels it first. A cancel drops a pending tap and drops a held walker with zero velocity. Taps are decided on release, in the core (M9). `takeFallRequest` is consumed at the start of the next `stageTick` only. | `core/gesture.mjs`, `core/stage.mjs::stageTick` | T-GESTURE, T-FALL |
| **Re-entrancy and geometry switches** ||||
| 13 | `step()` is not re-entrant. A `root.stepping` guard makes a nested call (from `onCanvasSizeChanged` → `repaintAll()` → `step(0)` while the geometry binding changes inside a step, or from a hook) set a "step again" flag, which the outer step honours once at its end. That bounds it to one extra step, with no recursion. | `LockEyesEyes.qml::step`, `repaintAll` | review; offscreen probe (no `faulted`, `stagePaints > 0`) |
| 14 | The Canvas and `MouseArea` rectangles are applied from `step()` only, from `stageCanvasRect` and `stageHitRect` cached into QML properties. The Canvas rectangle changes only on a mode change, at most twice per transition. Returning to `"notch"` restores PR A's band rectangle and its exact `paintBand` path. | `step`, `Canvas` | T-STAGE "Canvas geometry changes only with the mode"; `mascot_static.test.mjs` |
| 15 | A mode change decided inside `onPaint` (the stage watchdog in `reportStageCost`) never resizes the Canvas inside `onPaint`. The QML compares `Core.stageMode` before and after the report and, on a change, schedules one step outside the paint (for example `Qt.callLater(root.step, 0)`), even if the band's interval is 0. The stale companion image must be gone within 100 ms. | `onPaint` | review; offscreen probe |
| **Cost routing and watchdogs** ||||
| 16 | `onPaint` keeps one `try { … } catch (e) { root.fault() }`. In `"notch"` it is PR A's path unchanged. In the stage modes, in this order: paint the stage (full `paintStage` on a geometry switch or a look change, else `paintStagePartial`); report only the band's own step cost plus its sub-paint time to `Core.reportFrameCost`; read `Core.faulted(ctrl)` (→ `fault()`); report the stage step plus stage paint to `Core.reportStageCost`; count `stagePaints` (saturating). Wall and walker cost never reach PR A's band watchdog. | `onPaint` | `mascot_static.test.mjs` LEY30; T-HOME "the stage cost never feeds PR A's band watchdog"; PR A `review_fixes` |
| 17 | `reportStageCost` ignores non-numbers, non-finite and negative values. Only consecutive frames over 50 ms count. 5 → 15 fps cap and particle cap 32. 5 more → home at once (stage `"notch"`, walker `null`, band visible, Canvas back to the band). Counters saturate. | `core/stage.mjs::reportStageCost` | T-HOME, T-STAGE watchdog tests |
| **Bounded loops and memory (all new core modules)** ||||
| 18 | Every `for`/`while` in `stage`, `gesture`, `shape`, `padlock`, `walker`, `brain`, `pointer` and `stagepaint` is bounded by a constant or a §9.1 cap and carries a one-line bound comment. There is no recursion. Spring sub-steps come from the clamped `dt` (`[0, 0.05]` s; walker `[0, 0.04]`; shackle: exactly 4 sub-steps). A non-finite `nowMs`, `dt`, pointer, event or keep-out value is rejected before any arithmetic. `Math.ceil(x / step)` is never used on an unclamped `x`. | `core/*.mjs` (new) | T-STAGE 10-minute storms with NaN/Infinity; T-SHACKLE hostile steps; review of every loop |
| 19 | Bounded memory: pointer history ≤ 32 samples and ≤ 1.5 s; keep-out ≤ 4; particles ≤ 64 (32 under the watchdog); behaviour history ≤ 4. Dot, sprite and image buffers are allocated on a mode, size or density change only, and reused per frame. `stageFrame` may return views of reused objects. No array grows per frame. Sprite and `CanvasImageData` caches are dropped on return to `"notch"` and on `fault()`, so memory comes back within +8 MB of the notch value 10 s later (§9.4). | `core/stage.mjs`, `stagepaint.mjs` | T-STAGE bounds; E-LEY6 RSS; review |
| 20 | Stage randomness is the stage's own `createRng(seed ^ 0x9e3779b9)` stream and time is only the injected `nowMs` and event `t`, so PR A's band frame hashes (T-RNG) are unchanged. | `core/stage.mjs` | PR A T-RNG; T-STATIC |
| **Shape and shackle** ||||
| 21 | Every outline is a valid parameter set every frame: `wt, wb, h ≥ 1 px`, `rt, rb ∈ [0, 0.48 × shortest adjacent edge]`, all finite, else the previous set is kept. `lerpShape` clamps its result to these bounds for any `t`, so a `pk` below 0 cannot produce an inverted outline. `insideShape` is analytic. There is no `resample(` and no point-array lerp. The shackle is one lit fill style plus one halo. There is no mouth or keyhole class. | `core/shape.mjs`, `padlock.mjs` | T-SHAPE, T-PAD, T-SHACKLE |
| **Keep-out (§3.4, O2)** ||||
| 22 | Validation: at most the first 4 entries, dropping `null`, non-objects, non-finite values and sizes ≤ 0. `kind` is `"field"` or `"clock"` only when exactly that string, else plain. With no valid entry, the default is the central 0.5 W × 0.5 H. The rectangles are copied into the core (never kept as references to locker objects), and a throw while reading one drops that entry. | `core/stage.mjs` | T-KEEPOUT validation |
| 23 | Paint guarantee: every companion frame, full or partial, ends with a `clearRect` of every keep-out rectangle that a painted box touches. A full `paintStage` clears all of them last. `paintStage` itself never uses `drawImage` or `getImageData` (PR A's `recordingContext` would throw), so the keep-out and flash tests exercise the real full path. | `core/stagepaint.mjs` | T-KEEPOUT "every companion frame ends by clearing"; T-PLAN-STAGE (gate G1) |
| 24 | Behaviour guarantee: after the 3 s grace, a grounded walker bbox (body, shackle, particles) never intersects a keep-out rectangle grown by one dot pitch. **Defined fallback (new)**: when no free floor span at least as wide as the walker bbox plus 2 pitches exists, or the walker cannot reach one within 10 s, the walker goes home (stage `"notch"`) instead of standing in a keep-out rectangle. Ground targets are only ever chosen in free spans. | `core/walker.mjs`, `brain.mjs` | T-KEEPOUT (walks off, random sets); review of the fallback |
| **Photosensitivity and reduced motion** ||||
| 25 | Reduced motion (PR A's read-once `SOOS_REDUCE_MOTION` → `reduced`) means the stage is **never entered**. `takeFallRequest` results are discarded, no walker is built, and the mode stays `"notch"` for the whole lock. Taps still poke the band. The shackle's reduced path is a steady open pose with no springs. | `core/stage.mjs::stageTick`, `padlock.mjs` | T-RM-STAGE (30 simulated minutes), T-FALL reduced, T-SHACKLE reduced |
| 26 | Stage frames pass the PR A flash metric (WCAG 2.3.1 general and red, plus the band-local rule ≤ 3 per second) at the stage's own frame times. No full-surface fill, dim or colour change in B1a. Joy, alarm and wrong-password reactions never alternate the walker's brightness faster than 3 per second. | `core/stagepaint.mjs`, `walker.mjs` | T-FLASH-STAGE |
| **Paint discipline (§9.5, LEY58)** ||||
| 27 | **R1 no-op**: `planStage` returns `null` when nothing visible changed; then there is no `paintStage*` call and no `requestPaint`. Resting frames between whole-dot steps plan `null` (R5). | `core/stagepaint.mjs::planStage`, `step` | T-PLAN-STAGE (gate G1) |
| 28 | **R2 dirty boxes**: at most 8 pixel-aligned boxes (on the `pixel` grid of PR A), merged on overlap, else one union box, grown so no halo is cut. Keep-out rectangles are cleared where a box touches them (constraint 23). A full repaint happens only on a geometry switch, a look change (alarm colour, density) or after `repaintAll()` (canvas lost or resized). | `paintStagePartial` | T-PLAN-STAGE (gate G1) |
| 29 | **R3 coalescing**: calm states hold changes of ≤ 8 dots for up to 500 ms, with paints ≥ 100 ms apart. The last frame before an interval of 0 is never held back. **R6 rates**: dotted non-rigid content ≤ 15 fps while walking, ≤ 30 fps only while airborne (≤ 6 s). Simulation intervals stay as in §9.2. | `planStage`, `stageInterval` | T-PLAN-STAGE (gate G1), T-STAGE pacing |
| 30 | **R4 sprites**: the body with its dim dots and current eyes, and the folded shackle, are rendered once into a cached image, re-rendered only when the eye classes change (coalesced by R3), and blitted with `drawImage` under the walker transform. The Context2D subset is PR A's whitelist plus `drawImage`, `getImageData` and `createImageData`, and only in the partial path. **R7**: the partial and sprite paths equal `paintStage` within 2/255 after random scripts. | `core/stagepaint.mjs` | T-PLAN-STAGE (gate G1); new static whitelist test (gate G1) |
| 31 | **Gate G1 (sequencing, not a block)**: the red contract `23703c61` predates revision 4 and has **no LEY58 test** (no `planStage`, `paintStagePartial`, R1–R7 or whitelist check). The developer may implement everything else now. `planStage`, `paintStagePartial` and the sprite path land only after a tester addendum commits the T-PLAN-STAGE red tests and the `drawImage` whitelist static test, recorded in `AI/tester_contract_lock_eyes_b1a.md`. Without them B1a would ship the full-repaint path that failed E-LEY3 in PR A (+30 to +78 %). | process | addendum commit before the paint commits; candid review |
| 32 | **Measurement spike first** (§9.5): the first developer commit extends the offscreen probe to a bench mode (scale 2, offscreen, PR A isolation) that measures `k_arc`, `k_stamp`, `k_px` and `k_up` (full-surface upload at 2560 × 1600 and at 2.1 MP). It must also answer whether `drawImage` of a `CanvasImageData` is under 10 µs per stamp, and stop and return to the architect if not. If `k_up` × the companion paint rates exceeds the §9.4 companion budgets, the developer stops and the owner question Q6 is re-asked with these figures. No test is edited. A reduced companion `canvasSize` is the allowed mitigation in the meantime. | probe bench, walkthrough | figures in the walkthrough; E-LEY6 |
| **No network, no sound, no writes** ||||
| 33 | No new `Process`, `Image`, `Text`, `FontLoader`, network string, `Clipboard`, file API, `Loader`, window, `Behavior`, `*Animation`, `ShaderEffect`, `layer.enabled` or sound token in the module, core, probe scripts or tests (PR A C20–C22). The core has no I/O. Nothing writes outside the probe's `mktemp -d`. Nothing is audible: no test, probe or host step plays a sound. | module, `core/*.mjs`, `scripts/lock_eyes_mascot_qml_check.sh`, tests | PR A LEY15 and T-STATIC; `test_ley32_mascot_probe_script`; grep record in the walkthrough |
| **Qt JS dialect** ||||
| 34 | Every new `core/*.mjs` passes PR A's T-STATIC banned list. In addition, no object spread (`{...x}`), no spread in calls ported from the mockup's `begin(type, now, extra = {})`, no `Path2D` (the mockup uses it everywhere: port the geometry, not the code), no `Buffer`, `TextEncoder`, `structuredClone`, `Intl`, `Array.prototype.flat*`, `Object.fromEntries`, `String.prototype.replaceAll` or class fields. The offscreen probe must load the module on the owner's quickshell 0.3.1 / Qt 6.11.1. | `core/*.mjs` | T-STATIC; grep `\.\.\.\|flat(\|fromEntries\|replaceAll` = 0 in the new modules; offscreen probe |
| **CI budget and the probe** ||||
| 35 | `scripts/lock_eyes_tests.sh` is unchanged. With the real core, the whole Node suite runs in ≤ 45 s on this host and inside the 90 s budget on CI; `time scripts/lock_eyes_tests.sh` is recorded in the walkthrough. The stubs already take 13.9 s, and the flash tests take 7.9 s with an empty painter, so painter cost is the risk. Make the full painter cheap for the 480 × 270 rasteriser (one arc per dot and halo, no per-dot allocations). If the budget is still missed because of the tests' own cost, escalate to the tester; never edit a test. | core, walkthrough | timing in the walkthrough |
| 36 | `scripts/lock_eyes_mascot_qml_check.sh` follows PR A C32 isolation exactly: `set -euo pipefail`; `QT_QPA_PLATFORM=offscreen`; `env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK`; `HOME` and every `XDG_*` directory inside a `mktemp -d` removed by a `trap`; `timeout 10 quickshell -p`. A fake feed `QtObject` is used, never `Process`, `WlSessionLock` or the real `soos-lockstatus`. `probe: true` is set only by the probe's `Binding`. `debugFall()` only enqueues five synthesized taps through `Core.pushPointerEvent`. It passes only on `soos-lock-eyes-mascot-probe: ready` after `stagePaints > 0`, `"companion"` reached, and not `faulted`. Without quickshell it warns and exits 0. `./save.sh` runs it. | probe script, `save.sh`, `debugFall` | `test_ley32_mascot_probe_script`, `test_ley55_probe_entry_points_gated` |
| **B0 (docs-only mockups)** ||||
| 37 | `AI/reference/lock_eyes_mascot_v27.html` and `AI/reference/mascot_forms_v14.html` are trimmed copies of the handoff sources. They carry the exact header ("Reference mockup for GitHub #840 — not shipped, not loaded by any code; the spec wins on conflict"). Remove: both Google Fonts `<link>`s (preconnect included) and any other remote URL; the sunglasses expression, Konami listener, its help-table row and the `G` toggle; the `tall`, `chunky` and `slim` candidates; and every "lens" word (rename the shape case and the path variable, for example `loupe`/`glass`). Add no other remote resource. The copies are not packaged, imported or referenced by the module. Each copy is < 400 KB. The PR is docs-only: no code, test or packaging change. | `AI/reference/*.html` | `test_ley32_reference_mockups_trimmed`; grep `http` = 0 in both copies |
| **Owner's mono-lock (§16, stage I2 with B1a; O5)** ||||
| 38 | Agents may edit **only the mono-lock section** (`monoLockQml`) of `/etc/nixos/home.nix`, only for this feature. They never run `nixos-rebuild`, never restart `mono-lock.service`, never lock or preview the live session, never touch `~/.config/soos`, and never push `/etc/nixos`. **`/etc/nixos` is dirty today, so step 1 stops and asks the owner** to commit his own changes first. No agent commits, stashes or reverts the owner's files. Apply the N3 fixes: commit with `git -C /etc/nixos commit -- home.nix` (never `-am`), and tell the owner that `--override-input soos …?ref=<branch>` also deploys the branch's `pam_soos.so` and daemon. | `/etc/nixos/home.nix` (mono-lock only) | walkthrough diff; owner |
| 39 | Stage I2 checks before handing over: `nix-instantiate --parse`; the isolated scene probe in preview mode (N2); the lock and preview copies textually identical except for ids, with the `diff` recorded; no `''` or unescaped `${` in the added QML; every hook call in the guarded form of constraint 8; `soosKeepOutRects()` returns `[]` from its own `catch`. **It also checks whether `foot` spans the floor** (its probe-time rectangle against `0.975 × height` and the walker width). If no free floor span is left, it records the result and asks the owner before handing over, because constraint 24 would then send the walker home on every landing. | stage I2 procedure | walkthrough record |
| 40 | **N1 recovery text**, written in the walkthrough. For a locked session with a **dead** locker, from a TTY: `sudo nixos-rebuild switch --rollback`, then `systemctl --user -M belzebuth@ restart mono-lock` (the previous scene relocks from its state file; `allow_session_lock_restore` permits it), then unlock with the password. `loginctl unlock-session` is listed only for a **live** locker. Agents never run any of these. | walkthrough, Docs §14.7 | candid review |
| **Docs and bookkeeping** ||||
| 41 | Docs §14.7 states: the companion is cosmetic; presses outside the mascot reach the locker; the keep-out `Binding` (≤ 4 rectangles, surface coordinates, `kind`, the central 50 % default); the guarded hook form; reduced motion means no stage; costs as measured. The backlog ranges are rewritten (§14, finding 13), and N6's leftover sentence in spec §11.1 is deleted. No owner path, user name or store hash appears in the docs (the §16 commands live only in the walkthrough). | Docs, `AI/BACKLOG.md`, spec | `test_ley28_snippet_documents_keep_out`; candid review |

### Pre-existing violations found (not introduced by this change)

- None new. PR A's notes stand: the §12 vignette strobe, and `unwrap_or(0)` in
  `watch_with_options`.
- The source mockups in the handoff folder load remote fonts and keep the Konami egg. They are not
  in the repository; B0 trims them (constraint 37).

### Observations for the tester (non-blocking unless noted)

- Gate G1 (constraint 31) needs a tester addendum: T-PLAN-STAGE (R1–R7, per-mode arc-dot
  counters) and a static check that `drawImage`, `getImageData` and `createImageData` appear only
  in the partial path. This is required before the paint-discipline code lands.
- No test covers a keep-out set that covers the whole floor (constraint 24's fallback). An
  addendum case would pin it.
- `test_ley32_mascot_pointer_failsafe` accepts any `enabled` binding that contains `!root.faulted`
  and `root.stage`. Constraint 5 adds the "stays enabled while the walker is shown" rule, which
  T-GESTURE covers only in the core.

### Clearance: CLEARED

No test of `23703c61` weakens a security invariant, and the tester's five resolutions are accepted.
Q6 stays at its default (tests unchanged, re-asked with the constraint 32 figures).

The developer may start Phase 4 under constraints 1–41 with one sequencing gate, G1
(constraint 31): the paint-discipline code waits for the tester's LEY58 addendum. The measurement
spike (constraint 32) is the first commit.

Stage I2 stops at step 1 until the owner cleans `/etc/nixos` (constraint 38).
