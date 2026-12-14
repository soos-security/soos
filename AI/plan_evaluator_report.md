# Plan Evaluation Report

- **Date**: 2026-12-14
- **Issue**: Lock-screen mascot: padlock companion and giant mode (GitHub #840, Linear SOOS-63; `AI/BACKLOG.md` section "Lock-Screen Eyes Companion (GitHub #840)", items #840.B and #840.C)
- **Branch**: `feat/lock-eyes-mascot` (based on `feat/lock-eyes-companion`, PR #842, not merged)
- **Base commit**: `6d691b4e` (`origin/main`); evaluated head `b370d3be`
- **Plan**: `AI/architect_spec_lock_eyes_mascot.md` revision 2 (PRs B1, B2, B3, C and the owner's `mono-lock` integration of §16), owner rulings M1–M10 and O1–O5, earlier rulings R1–R3 of `AI/architect_spec_lock_eyes.md`
- **Checked against**: `AI/ARCHITECTURE.md`, `AI/DECISIONS.md` (ADR 2026-12-14 "Opt-In Lock-Screen Eyes Companion"), `AI/BACKLOG.md`, `AI/VERIFICATION_MATRIX.md` (LEY0–LEY19), the PR A code (`packaging/quickshell/SoosLockEyes/{LockEyesEyes,LockEyesFeed}.qml`, `core/*.mjs`), `tests/lock-eyes/*.mjs`, `tests/invariants/src/lock_eyes_contract.rs`, `scripts/lock_eyes_qml_check.sh`, `AI/auditor_constraints_lock_eyes_a.md`, and the owner's `mono-lock` section of `/etc/nixos/home.nix` (read only, not edited)

The previous report (PR A plan) is in git history.

## 1. Coverage Matrix

| Ruling / acceptance line | Spec element | Status |
|---|---|---|
| M1 polymorphic mascot (notch, padlock, wall) | §2.2 stage modes, §4, §7 | Covered |
| M2 Classic padlock, plain shackle, no mouth | §4.1, §4.2; T-PAD (LEY21) | Covered |
| M3 unlock gesture (lift, half turn on the left leg, flat) | §4.2; T-SHACKLE (LEY22) | Covered |
| M4 fall and climb home | §4.3, §4.7; T-FALL, T-LAND, T-HOME (LEY20, 22, 26) | Covered |
| M5 morphs on shape parameters only | §4.1; T-SHAPE static (LEY21) | Covered |
| M6 arm rule, legs behind, no spider | §4.5; T-ARMS (LEY24) | Covered |
| M7 library, pointer games, rests most of the time | §5, §6; T-LIB … T-SWIPE (LEY34–LEY44) | Covered; the "rest class" of T-REST is not defined (finding 13) |
| M8 giant: pull entry, push or double-click exit, notch only, pinned, no auto-entry | §7.1–§7.4; T-GIANT-ENTRY, T-GIANT-EXIT, T-WALL (LEY46, 48, 50) | Covered; the double-tap delivery is at risk (finding 2) |
| M9 pokes on the notch never swallowed | §3.3; T-GESTURE (LEY29), T-PULL-POKE (LEY47) | **Partial**: taps inside one frame interval are dropped by design (finding 2) |
| M10 (a) typing reaches the field | §0.2 (a), §3.1–§3.2 | Covered in the module; **broken by a throwing hook** in the locker (finding 1) |
| M10 (b) any key shrinks the giant | §0.2 (b), I1 (2), T-GIANT-EXIT | Covered in the core; the "step at once" claim has no failing test (finding 5) |
| M10 (c) unlock never delayed | §0.2 (c), I1 (4) | **Not guaranteed**: the hook is the first line of `succeed()`, unguarded (finding 1) |
| M10 (d) fault or feed loss removes the wall | §0.2 (d), §9.3, T-GIANT-FAULT | Partial: the QML pointer path and the watchdog routing are not pinned (findings 4, 7) |
| M10 (e) never automatic | §7.1, static one call site, T-GIANT-ENTRY | Covered; the probe-only `debugGiant()` needs a defined path (finding 12) |
| M10 (f) auth UI shown, or giant shrinks first | §0.2 (f), §7.4 | Covered (shrink first; alarm exception O3) |
| O1 giant off in reduced motion | §7.1 gate, §8 | Covered |
| O2 companion keep-out | §3.4; T-KEEPOUT (LEY28) | Covered; I2 leaves interactive locker UI out (finding 15) |
| O3 alarm does not shrink | §7.3, §7.4, T-GIANT-EXIT | Covered; composite with the §12 strobe not checked (finding 16) |
| O4 one Canvas, second only after E-LEY6 | §2.3, §10 | Covered |
| O5 agents edit the mono-lock section only | §16, LEY57 | **Sequencing contradiction and no load-safety net** (finding 3) |
| PR A tests unchanged | §10 | Holds by inspection (§2 below); traps listed in finding 10 |

## 2. Facts Verified Against Code

| Fact cited by the plan | Code location | Actual value | Match |
|---|---|---|---|
| Exactly two module QML files | `lock_eyes_contract.rs` `module_qml()` | `[EYES_QML, FEED_QML]` asserted | Yes |
| One `MouseArea` (`Qt.LeftButton`, `preventStealing: false`, `hoverEnabled: false`), one `HoverHandler` (`Qt.NoButton`), one `Canvas` (Cooperative, Image, `paintBand` + `catch`) | `test_ley15_qml_input_items_are_bounded` | as cited; no test requires `onClicked` | Yes |
| §14 snippet: exactly two `Loader`s, feed `Binding` | `test_ley15_plugging_snippet_uses_loaders` | counts `Loader {` over **all** ```qml fences of §14 (including future §14.7–§14.10) | Yes, with a trap (finding 10) |
| T-STATIC accepts extra modules | `static.test.mjs` | `files.length >= REQUIRED.length`; imports must match `^\.\/[a-z][a-z0-9_-]*\.mjs$` | Yes |
| T-POKE: 5th poke → `squeeze` + `fallRequested` | `poke.test.mjs`, `moods.mjs:58` | set only when not reduced, never cleared | Yes (T-POKE drives the band controller only; the stage never runs in it) |
| `review_fixes`: `step()` reads `Core.faulted` after `Core.tick`, before `Core.frame`; `onPaint` reads it after `reportFrameCost` | `review_fixes.test.mjs` | the `onPaint` slice ends at the next `MouseArea` token | Yes |
| Probe passes on `paints > 0 && !faulted` | `scripts/lock_eyes_qml_check.sh` | as cited | Yes |
| Packaging picks up new core modules | `install.sh`, `nix/package.nix`, `PKGBUILD`, `soos.spec` | all glob `core/*.mjs` | Yes |
| Colours `#111113`, `rgba(255,255,255,0.09)`, `#ffffff`, `#ff5c5c`, `#ff5b88` | `core/constants.mjs` `COLOURS` | identical | Yes |
| Hooks take no argument | `LockEyesEyes.qml` | `passwordRejected()`, `unlocking()`, `keystroke()`; `keystroke()` only nudges when `frameMs === 0` | Yes |
| PR A pokes: several per step | `LockEyesEyes.qml` `onClicked`, `input()` | `pendingPokes` up to 5 per step | The new "one press per step" design regresses this (finding 2) |
| Feed loss → `eyes = 0` | `LockEyesFeed.qml` `onExited` → `off()` | yes for a dead helper; a live helper with a dead daemon keeps `eyes` | Yes (no wall risk: keys still exit) |
| mono-lock `key(event)` returns early on `checking`/`ok`; `succeed()` serves PAM and logind `Unlock`; `fail()` is the wrong password | `/etc/nixos/home.nix` lines 439–490, 739–750 | as cited | Yes |
| mono-lock `Face` re-takes focus | `home.nix` `Face` | `Timer { interval: 300; running: !face.activeFocus; onTriggered: face.forceActiveFocus() }` plus the full-surface `MouseArea` | Yes (mitigates focus recovery while giant swallows clicks) |
| `AlarmVignette` above the eyes | `home.nix` `component AlarmVignette` | `z: 1000` on the component root, `enabled: false` | Yes |
| Last walkthrough | `AI/walkthroughs/` | `423_lock_eyes_band.md` | Yes |
| Wall pitch `max(6, sW/112)`, cap 12,000 | §7.2 | ≈ 112 × 63 ≈ 7,060 dots at 16:9 at any width; the cap binds only on portrait or tall outputs | Consistent |
| Node suite runtime | `node --test tests/lock-eyes/*.test.mjs` (Node 24) | 120 tests, 12.6 s locally; band `tick` ≈ 1 µs (1 simulated hour at 33 ms in 117 ms) | Budget plausible, see finding 9 |
| Matrix and backlog ranges | `AI/BACKLOG.md` line 2197 | still "LEY20–LEY39 (PR B), LEY40–LEY49 (PR C)" | Conflicts with LEY20–LEY57 (finding 13) |

## 3. Pillar Analysis

### Pillar 1 — Architecture and threat model
- Scenario: the module enters the authentication path. It does not: PAM, the daemon and logind's `Unlock` are untouched, the hooks are content-free and never awaited. The ADR amendment of item (4) is drafted (§14). PASS.
- Scenario: the locker's own hook call throws (stale `soosEyesItem`, an exception thrown out of a hook body). The call is the first line of `succeed()` and of `key(event)`, so the exception aborts the unlock or drops the key. FINDING 1 (BLOCKING).

### Pillar 2 — Deadline and concurrency (transposed: the locker's GUI thread)
- Scenario: the wall's frame cost grows past 50 ms. The giant degrade ladder (§9.3) is defined, but which watchdog receives the stage cost is not; PR A's band watchdog would fault the whole module first. FINDING 7 (MINOR).
- Scenario: two taps inside one 66–100 ms frame interval. The "at most one press per step" input drops the second tap. FINDING 2 (MAJOR).

### Pillar 3 — Panic safety and fail-closed (transposed: QML exceptions and stuck wall)
- Scenario: `Core.stageAccepts` throws in `onPressed`. `mouse.accepted` defaults to true, so the press is swallowed and grabbed, and nothing faults. Scenario: `fault()` clears `ctrl` but the spec does not say the stage, the `MouseArea` `enabled` binding and `rebuild()` follow. FINDING 4 (MAJOR).
- Scenario: a core bug leaves the stage in `giant` after a keystroke. Typing still reaches the field (blind typing and Enter unlock), so this is a nuisance, not a lock-out; a QML backstop is cheap. Finding 6 (MINOR).
- Scenario: the edited `mono-lock` scene fails to load. quickshell refuses the whole scene, `lock-screen` gives up after its retries, and hypridle or suspend leaves the machine unlocked. FINDING 3 (MAJOR).

### Pillar 4 — Dependencies
- Scenario: a new npm dependency or a new Rust crate. None: pure ES modules, Node built-ins, no new setting (R1). PASS.

### Pillar 5 — Data confidentiality
- Scenario: a key value reaches the module. `keystroke()` keeps no argument; `test_ley55_hooks_are_void` and `test_ley55_giant_has_no_key_path` pin it. The pointer is never moved or reshaped (no `cursorShape`). PASS.

### Pillar 6 — Test integrity
- Scenario: a PR A test must change. None does by design (§10, verified in §2). Three PR A assertions are easy to trip by accident: the §14 `Loader` count, the `copied into` phrase, and the R3 regex `\bLENS\b|shades`. FINDING 10 (MINOR).
- Scenario: a test that cannot fail. "keystroke() runs one core step at once" has no test that fails against a plain nudge (the probe allows 500 ms; the frame timer is ≤ 66 ms). The flash tests as written sample one frame per second. FINDINGS 5 and 9 (MINOR).

## 4. Findings

1. **[BLOCKING] An exception from a locker hook call can block the unlock or drop every key.** I1 puts `if (root.soosEyesItem) root.soosEyesItem.unlocking();` as the first line of `succeed()`, which serves both the PAM success and logind's `Unlock`. It also puts `…keystroke();` as the first line of `key(event)`. The Docs §14 pattern (`if (item) item.hook()`) only guards against null. A TypeError on a stale or half-destroyed item, or an exception thrown out of a hook body (in C, `keystroke()` is meant to run a stage step at once), aborts the caller. The result: the PAM success never unlocks (a lock-out: face unlock goes through the same `succeed()`), or no key reaches the field (safeguards (a) and (b) both fail). **Required:**
   - (a) In Docs §14 and in I1, wrap every locker-side hook call in its own `try { … } catch (e) {}` and keep it the first statement, so a throw is swallowed and the locker's own logic always runs.
   - (b) In the module, every hook body only sets bounded flags inside `try/catch` and never throws. Any immediate step goes through `step()`, which already catches.
   - (c) Add static tests in the new contract module:
     - every hook body in `LockEyesEyes.qml` is a single `try` block;
     - the §14 hook pattern contains `try`.
   - (d) Add to E-LEY9: an injected throwing hook still unlocks. Use the preview with a deliberately broken copy, never the live session.

2. **[MAJOR] Gesture input coalescing loses taps and reorders release and press.** §2.2 and §3.3 allow at most one `press`, `move`, `release` and `cancel` per step, processed in that fixed order. Steps are 50–100 ms apart in notch mode (PR A pacing) and 66–100 ms in giant rest or doze. Two consequences:
   - Fast pokes are lost (people click 6–8 Hz to reach the 5th poke). PR A's `onClicked` counted up to 5 pokes per step, so this is the v26 "poke swallowed" bug class that M9 forbids.
   - When a tap's release and the next tap's press fall in one step, the fixed order runs the press first. The press is then ignored as "a second press while one is active", and the double-tap exit of M8 fails.

   **Required:** a bounded FIFO of pointer events with their arrival times (for example ≤ 16 events; the overflow drops `move`s first, never `press` or `release`), consumed in arrival order within one step. Alternatively, the QML runs a zero-advance step on each press and release. Add T-GESTURE and T-PULL-POKE cases:
   - two complete taps inside one step → two pokes;
   - a release and a press in one step → a double tap recognised;
   - 30 taps at 8 Hz with 100 ms steps → 30 pokes.

3. **[MAJOR] §16 cannot be followed as written, and it has no load-safety net.**
   - (a) Sequencing: I1 waits for "PR A merged", but PR A's merge waits on E-LEY1 and E-LEY2, which need the module wired into `mono-lock`. Likewise, E-LEY5–E-LEY10 are merge gates (§9.4), but I2 and I3 are allowed only after the merge. The owner's flake builds soos from `git+file:///home/belzebuth/Documents/soos` at the pinned lock. Define a pre-merge stage: the flake input is pinned by the owner to the PR branch or commit, and I1–I3 are applied for the host checks, then kept or reverted.
   - (b) Safety: a QML error in the edited scene makes quickshell refuse all of `shell.qml`. `mono-lock.service` then fails, and `lock-screen` silently gives up after its restart retries, so Super+L, hypridle and suspend leave the session **unlocked**. If the scene is relaunched while the state file says locked, the compositor shows a dead-locker screen. Possible causes:
     - a duplicate `id` between the lock surface and the preview `FloatingWindow` copy;
     - a stray `''` (it ends the Nix string) or an unescaped `${`;
     - a typo.

     **Required before handing a stage to the owner:**
     - `nix-instantiate --parse /etc/nixos/home.nix` (read only);
     - an offscreen load probe of the extracted `monoLockQml` text with `MONO_LOCK_PREVIEW=1`, using the PR A probe's isolation rules (offscreen, display variables unset, temporary XDG directories, 10 s cap, never the live session);
     - distinct ids in the preview copy (for example `soosEyesPreviewLoader`);
     - a commit of `/etc/nixos` before and after each stage (it is a git work tree), so one `git revert` undoes a stage.

     **Owner step after the rebuild:** `systemctl --user is-active mono-lock` and a `MONO_LOCK_PREVIEW=1` run before relying on the lock. Record the recovery path in the walkthrough: roll back the generation, and `loginctl unlock-session` from a TTY.

4. **[MAJOR] The QML fail-safe of the pointer path is not pinned.** `onPressed` must set `mouse.accepted = false` **first**, then compute `Core.stageAccepts` inside `try/catch`, and fault on an exception. As planned, a throw leaves the default `accepted = true`: the press is swallowed and grabbed in companion or giant geometry. Also make explicit, and test statically:
   - the `MouseArea`'s `enabled` stays bound to the Canvas being visible and `!faulted` (as PR A's `enabled: band.visible`);
   - `fault()` also drops the stage (no wall geometry survives a fault);
   - `rebuild()` (density, width or height change) recreates the stage in `"notch"` mode;
   - `onPositionChanged`, `onReleased` and `onCanceled` only enqueue events and never throw.

   Safeguard (d) depends on all four.

5. **[MINOR] Keystroke details of safeguard (b) are under-specified.**
   - "keystroke() runs one core step at once" has no test that can fail against PR A's nudge-only-in-deep-sleep, since the frame timer already runs at ≤ 66 ms. Either drop the claim (the key reaches the field either way) or pin it with a static check of the `keystroke()` body.
   - Specify the keystroke during `grow`: reverse into the fast shrink from the current outline.
   - Specify the keystroke during a pull: spring back, and refuse entry on release.

6. **[MINOR] Optional QML backstop and dynamic `lockerHooks`.**
   - If `lockerHooks` turns false while the giant is shown, shrink at once.
   - Defence in depth against a core bug: if the stage still reports `giant` (not shrinking) 1 s after a keystroke, the QML removes the wall (the fault path).

7. **[MINOR] Watchdog routing and the timer rule.**
   - State that in the `companion` and `giant` modes `onPaint` reports the stage cost to `reportStageCost`, and the band's `reportFrameCost` gets only the band's cost. Otherwise PR A's band watchdog (5 slow frames → 10 fps, 5 more → faulted) fires before the giant's pitch and fps ladder of §9.3. `review_fixes` still needs `Core.reportFrameCost(` followed by `Core.faulted(` in `onPaint`.
   - "The Canvas timer uses the minimum of band and stage" must be the minimum of the **non-zero** intervals (a band in deep sleep returns 0).

8. **[MINOR] The Canvas cost model leaves out the per-paint image upload and the full-surface clear.**
   - With `Canvas.Image`, each paint uploads the whole surface image to a texture: about 8 MB per frame at 1080p and 33 MB at 4K. Incremental painting saves raster work only.
   - In companion mode, a full-surface `clearRect` per frame costs the same for a small walker. Specify dirty-rectangle clears (previous and new walker bounding box).
   - Name a fallback that keeps one Canvas: a reduced-resolution canvas scaled up for the wall (the dot pitch is ≥ 17 px at 1080p).
   - Record the compositor's CPU in E-LEY6 and E-LEY10 as well as quickshell's.

9. **[MINOR] The test plan's flash and long-run parts need a concrete budget.**
   - The WCAG metric needs **every** frame inside the checked windows, not "one rasterised frame per simulated second".
   - PR A's `rasterContext` draws discs, `fillRect` and the band outline only. The pull blind, the walker body and the wall outline need a new rasteriser in `mascot_helpers.mjs` (`flash_metric.mjs` is a PR A file). Rasterise a downscaled surface (for example 480 × 270, windows scaled) so T-FLASH-STAGE and T-FLASH-GIANT fit in the 90 s budget.
   - State the step size of T-GIANT-ENTRY's 24 h run (for example 250 ms steps with no rasterising).
   - Add to T-FLASH-GIANT a storm of short pulls with spring-back (user-driven, with no re-entry limit). Pulls darken up to 35 % of the screen, and the spring-back wobble has a period of about 470 ms.

10. **[MINOR] Traps in the PR A tests to list in §10, so that no developer is tempted to edit a test.**
    - `test_ley15_plugging_snippet_uses_loaders` counts `Loader {` blocks across **every** ```qml fence of §14, including the new §14.7–§14.10. No new fence may contain a `Loader` (the preview copy of §16 included). The section must not contain the phrase "copied into".
    - The T-STATIC R3 regex `/shades|sunglass|konami|\bGLINT\b|\bLENS\b/i` reads raw text, comments included. The B2 magnifier must not use the word "lens", and no file may say "shades".
    - The Rust R3 test scans the whole module directory for `shades`.

11. **[MINOR] Reduced-motion contradictions.**
    - `reduced` comes from `Quickshell.env("SOOS_REDUCE_MOTION")` in a `readonly property`, so "reduced motion switched on mid-lock" (§4.7, T-HOME) cannot happen.
    - The companion never exists in reduced motion (no fall), so the reduced-motion rules for B3 games other than the paw swipe can never run.
    - Rewrite both as "never entered" and test that.

12. **[MINOR] Probe entry points.**
    - `debugGiant()` must enter the giant through the gesture core: synthesized press, move and release with `lockerHooks` true. Otherwise it is a second `enterGiant` path that breaks §7.1's single call site and safeguard (e).
    - Document that lockers never set `probe`.
    - Gate `debugFall()` the same way.

13. **[MINOR] Matrix, backlog and constraints bookkeeping.**
    - `AI/BACKLOG.md` still assigns LEY20–LEY39 to B and LEY40–LEY49 to C. Rewrite these ranges in B1.
    - LEY41 mixes a B1 item (the reference mockups, `test_ley41_*` written in B1) with a B2 host check. Move the mockups to LEY32 or LEY33.
    - LEY36 needs the exact list of rest-class behaviours.
    - The B1 auditor constraints must explicitly supersede PR A constraint 19 ("the `MouseArea` covers the module's bounding box only") and constraint 25 (the hook pattern; see finding 1).

14. **[MINOR] Size of the B1 PR.** B1 is the largest PR (≈ 1,800 core lines, the QML input rewrite, a new probe, a new invariants module) and the riskiest one. It also adds ≈ 280 KB of reference HTML, which would swamp the candid review's diff context.
    - Land the trimmed mockups in their own docs-only commit, kept out of the reviewed diff, or in a preceding PR.
    - Consider B1a (stage, gesture core, QML input, keep-out, fall and home with a limbless padlock) and B1b (IK, limbs, arm rule).

15. **[MINOR] The I2 keep-out leaves interactive locker UI uncovered.**
    - `mono-lock` also has the power actions, the user chip, the media pill and the battery along the bottom, where the walker lives. A press on the walker's hit box over a power button is swallowed.
    - Use the free fourth slot for the bottom row.
    - Make the module accept `kind: ""`.
    - Note that `mapToItem` is re-evaluated only through the `reveal` dependency.

16. **[MINOR] The alarm composite and the static wall.**
    - Under O3 the giant stays up during an alarm. The locker's §12 vignette strobe (60 ms steps) then plays over a 0.9-dark wall, which raises its contrast. The owner approved the strobe, but T-FLASH-GIANT covers only the module's frames: state this, and add the composite to E-LEY9 as an observation.
    - A pinned wall can stay static for hours in deep sleep. Note the risk on OLED outputs (DPMS usually ends it).

17. **[MINOR] An accidental flick can enter the giant.** Any travel over 6 px with a speed over 2.2 surface heights per second counts as a flick. An 8 px jitter in 3 ms on a poke qualifies, so a poke could enter the giant. Require a minimum flick travel, for example ≥ 5 % of the surface height.

18. **[MINOR] The time base for speeds.** The core's `nowMs` is PR A's `elapsedMs`, which advances by nominal timer intervals, not by wall time. Flick, throw, shake and pointer speeds are therefore skewed when the GUI thread lags. The QML should pass each event's arrival time (QML may read `Date.now()`; the core may not) as event data.

19. **[MINOR] Host check E-LEY9 is incomplete.** It does not cover:
    - the double-tap exit and the push-up exit;
    - pokes on the notch not swallowed on the real pointer stack (M9);
    - the click-to-focus recovery while the giant swallows clicks (the `Face` focus timer covers `mono-lock`).

20. **[MINOR] The dependency of C on B3 is unclear.** The giant's flinch and surprise reactions need the pointer's speed. §1 says C depends only on B1, but `pointerSense` lives in B3's `core/pointer.mjs`. State where pointer velocity is computed for C.

## 5. Verdict

The plan is careful and largely sound. It keeps every PR A contract with one Canvas, one `MouseArea` and one `HoverHandler`, makes gestures core-decided, and puts the giant's safeguards in the core where Node can test them.

Three things block it:
- a throwing locker hook can block the unlock (finding 1);
- the input coalescing reintroduces swallowed pokes and breaks the double tap (finding 2);
- the owner integration has a sequencing deadlock and no protection against a scene that fails to load (finding 3).

The QML fail-safe of the pointer path must also be pinned (finding 4). No PR A test needs editing.

VALIDATION_VERDICT: REVISION_REQUIRED
