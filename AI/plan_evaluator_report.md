# Plan Evaluation Report
- **Date**: 2026-12-09
- **Issue**: Backlog "Start-Up Brand Reveal" — PR 3 web app (GitHub #709, sub-item #709.3)
- **Branch**: `feat/remote-brand-reveal`
- **Base commit**: `6d75eb6` (PR 1 #710 and PR 2 #713 merged)
- **Plan under evaluation**: `AI/architect_spec_brand_reveal.md` section 3, matrix rows BRV8–BRV11 (section 4), owner
  answers section 5 (Q2). Normative: `Docs/UI_MOTION.md` section 12, ADR 2026-12-07 (owner decisions 3 and 4).

## 1. Coverage Matrix

| Acceptance line / TDD test | Spec element (section 3) | Status |
|---|---|---|
| BRV8 asset served and embedded | `include_bytes!`, `GET /reveal.js`, `no-store` | Covered; migration list wrong and incomplete (F6) |
| BRV8 CSP unchanged | same-origin script | Covered; CSSOM-only rule not stated (F12) |
| BRV8 recorded contract migrations | list in section 3 | **Incomplete** (F6) |
| BRV9 reduced motion: nothing created | early return | Covered; Playwright "nothing created" probe not specified (F8) |
| BRV10 skip on tap, key, page hide | `pointerdown`, `keydown`, `visibilitychange` | **Unsafe as written**: the skipping gesture reaches the app (F2) |
| BRV11 truth first (aria-hidden, state underneath, step 13 implies nothing) | overlay `aria-hidden`, app built underneath | Partly: load order makes the app paint before the cover (F1); a stuck overlay hides the state (F5); no test that `#state` is true under the overlay (F8) |
| Owner decision 4: copy of V17, never a simplified version | "V17 engine trimmed" | **No test can fail** against a simplified fade (F8); SVG/id plan contradicts the no-id rule (F3) |
| Owner decision 3: every load, skippable | skip listeners | Covered except gesture leakage (F2) |
| Step 12 (3D settle of cards) | "`.card`, status tile, V17 3D tilt" | **Under-specified and conflicts with existing CSS** (F4) |
| Step 13 (Q2: tile glint, state-line sweep) | section 3 bullet 2 | Covered (see Pillar 6 note) |
| README captures / Playwright determinism | not addressed | **Missing** (F7) |

## 2. Facts Verified Against Code

| Fact cited or relied on | Code location | Actual value | Match |
|---|---|---|---|
| App script tag | `crates/remote/assets/index.html:118` | `<script src="app.js"></script>`, a classic parser-blocking script at the end of `<body>`, no `defer` | A `defer` script runs **after** it (F1) |
| CSP | `crates/remote/src/http.rs:263-267` | `script-src 'self'; style-src 'self'` (no `unsafe-inline`): CSSOM property writes allowed, `style` attributes and `setAttribute("style")` blocked | Yes |
| `Cache-Control: no-store` | `http.rs:263` (`MANDATORY_HEADERS`, every response) | global | Yes, nothing to add |
| Asset routing | `crates/remote/src/routes.rs:213-224`; `assets.rs:9-92` | 11 `AssetId`s, 11 `include_bytes!` | One variant + route needed |
| Funnel-public assets | `routes.rs:450-459` (`Route::Asset(_)`), `server.rs:1612` | every asset is public | Yes, automatic |
| Nix source set | `nix/package.nix:41-55` | whole `crates/` | Yes, no change |
| Service worker | `sw.js:60,119,131` | `push`, `pushsubscriptionchange`, `notificationclick` only; no `fetch` handler, no cache | Unaffected |
| 11-asset pins | `remote_motion_contract.rs:210,1931,1936`; `remote_brand_contract.rs:344,2432,2435`; `remote_cross_browser_contract.rs:1256`; `tests/fixtures/mod.rs:316`; `tests/fixtures/tests/readme_fixture_tests.rs:108,118` | `11` | Spec names only 2 of the 5 places (F6) |
| One-script pin | `remote_brand_contract.rs:1934-1938` (RMC-S49) | exactly one `<script src="app.js"></script>` | Yes (S49 named) |
| `remote_tour_contract` asset lists | `remote_tour_contract.rs:864,930,1040` | storage bans over `[SW_JS, INDEX, STYLE]`/`[APP_JS, SW_JS, INDEX]`; no asset count | Spec's claimed migration does not exist (F6) |
| RMO-S6 scope | `remote_motion_contract.rs:1198-1290` | parses `style.css` only | No migration needed; spec mislabels it (F6) |
| `.style.`/rAF bans | RMO-S8 `:1416-1434`, PTR-S9 `remote_tour_contract.rs:1558-1566`, `remote_camera_contract.rs:1132` | read `app.js` only | Unchanged, keep as is (F6) |
| `innerHTML`/`eval` bans | `remote_companion_contract.rs:1072-1087` (RMC-S8) | `app.js` only | Must be extended to `reveal.js` (F6) |
| Playwright spec list | `remote_playwright_contract.rs:62-100,469-476` | exactly 5 spec files | Adding `reveal.spec.mjs` fails RPW-S3 (F6) |
| Lock without confirmation | `app.js:1060-1072` (`requestLock`) | no `window.confirm` | A leaked tap locks the PC (F2) |
| Escape handlers | `app.js:3001-3005,3071-3076`; `closeTour` `:2942-2950` | Escape closes the tour **and marks it seen**; exits camera full screen | A key skip that propagates breaks the tour (F2) |
| Card transitions | `style.css:384-390,1193-1195` | `.card.login/.alerts/.push/.enroll/.camera` and `.tour` transition `transform` over `--t-medium` | Per-frame inline transforms would be smoothed and the end would animate (F4) |
| Nested status tile | `index.html:47-68` | `.stat-tile` and `.card.actions` are children of `section.status`, not of `main` | Parent `perspective` would not reach them (F4) |
| Camera stage | `style.css:1092-1095` | `.camera-stage.camera-full` fixed, `z-index: 100` | Overlay must sit above it; no ancestor transform/perspective may persist (F4, F11) |
| Dark splash colour | `style.css:19,185-188` | `--ink: #101820` is the dark `--page` | Matches section 12.1 (F9) |
| Fixture clock | `tests/fixtures/mod.rs:355-362`; `tests/browser/fixtures.mjs:172` | `Date` frozen (FixedDate, `page.clock.setFixedTime`) | A `Date`-timed reveal never ends (F5) |
| README capture | `scripts/capture_readme_web.sh:43,176-199` | `--virtual-time-budget=4000`, no reduced-motion flag | Screenshot would catch the reveal at about 4 s (F7) |
| GUI hard cap | `crates/gui/src/reveal.rs:40` | `REVEAL_HARD_CAP_S = 12.0` | No web equivalent in the plan (F5) |
| Shared geometry and constants | `crates/brand-reveal/src/geometry.rs:8-45`, `timeline.rs:10-34` | union contours, start/end points, 9.5/1.25/6.4/0.6/0.9/90/1500/40/34/26 | No parity test planned (F8) |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Scenario: on iPhone, the user taps "where Lock now is" to skip; the overlay is removed on `pointerdown`; WebKit hit-tests the synthesized `click` after `touchend` and delivers it to `#lock`, so `POST /api/lock` goes out without a deliberate action. Result: **FINDING F2 (MAJOR)**.
- Routes, CSP, auth and headers are unaffected (one more `Route::Asset`, public like the others). PASS.

### Pillar 2 — PAM deadline & concurrency
- Not touched (web asset only). PASS, N/A.

### Pillar 3 — Panic safety & fail-closed (web equivalent: never hide the truth)
- Scenario: `getContext("2d")` returns `null`, `Path2D`/`roundRect` throws on an old engine, or rAF stalls; the brand-blue cover stays over the status tile for good. Result: **FINDING F5 (MAJOR)**.

### Pillar 4 — Dependencies
- No library, CDN, polyfill or `blob:`; Path2D with SVG data and `roundRect` are Baseline widely available by 2026-12 (ADR 2026-10-13 floor). PASS, provided F5 feature detection.

### Pillar 5 — Data confidentiality
- The reveal reads no frame, writes no storage, makes no request. The plan's "no network, no storage" checks hold if F8 adds them for `reveal.js`. PASS with F8.

### Pillar 6 — Test integrity
- The planned tests pass against a one-second CSS-like fade (owner decision 4 violated). Five pinned contracts fail or silently stop covering the new file; the migration list names a tour migration that does not exist and misses RPW-S3, RXB-S8, the fixture allow-list and RMC-S8. Result: **FINDINGS F6, F7, F8 (MAJOR)**.
- Step 13 (Q2): glint round `.stat-tile` and sweep across `#state`, drawn on the overlay canvas from live `getBoundingClientRect()`; nothing is written to the app. Acceptable, with F8's "writes no app state" invariant and a sweep alpha that never hides the state word.

## 4. Findings

1. **[MAJOR] F1 — Wrong load order; the app paints before the cover** (spec line 151; `index.html:118`). A `defer` script runs after parsing, so after the classic `app.js`. The browser can paint the app, "Connecting" included, before the splash appears. *Required revision*: load `reveal.js` as a classic script, `<script src="reveal.js"></script>`, as the **first child of `<body>`**. The preload scanner still fetches `app.js` and `style.css` in parallel. It creates the overlay synchronously before the body content is parsed, and the `app.js` tag stays byte-identical (the `capture_page` marker in `tests/fixtures/mod.rs:366` still matches). Pin that exact order in the S49 migration. Otherwise, specify and test a "late start" rule: no reveal at all if it would start after the first paint.

2. **[MAJOR] F2 — The skipping gesture leaks to the app** (spec line 158-159; `app.js:1060`, `:3001`, `:3071`, `:2949`). *Required revision*:
   - **Pointer**: register the listeners at window **capture** phase with `{ passive: false }` and call `preventDefault()` and `stopImmediatePropagation()`. `pointerdown` ends the animation at once (canvas cleared, inline styles restored). The now-transparent overlay stays in place and keeps swallowing `pointerup`, `mousedown`/`mouseup`, `touchend` and `click` until the gesture's `click` arrives, or 600 ms after `pointerup`/`pointercancel`, then removes itself. Give the overlay `touch-action: none`.
   - **Keys**: listen at window capture and stop `keydown` and `keyup` until the skipping key is released, so the tour is not closed and marked seen, Escape does not leave the camera, and Space/Enter do not activate a focused button. Bare modifiers do not skip, as in PR 2 N5.
   - **Tests**: Playwright clicks and taps (`hasTouch` project or `page.touchscreen.tap`, WebKit included) at the centre of an enabled `#lock` in the `unlocked` scene: the reveal is skipped, no `POST /api/lock` is sent, and `#lock` is not `.is-pending`. Escape with the tour open: the reveal is skipped, the tour stays visible and `localStorage` is unchanged.

3. **[MAJOR] F3 — "One inline `<svg>` without element ids" cannot copy V17** (spec line 152; prototype lines 146-190, 337-393). The V17 fills, sheens and masks use `<clipPath>`, `<mask>` and `<linearGradient>` referenced by `url(#id)`, and the prototype builds that markup with `innerHTML`. *Required revision*: canvas only, with no SVG. Build `Path2D` from the union contours of `crates/brand-reveal/src/geometry.rs` (`WORDMARK_CONTOURS`, `STAR_CONTOURS`), use `clip()` + `createLinearGradient` for the sheens and dashes or polylines for the traced fronts and trails (the PR 2 decisions on start points, meeting points, laser indices, trail step and ring sampling). If an SVG is kept, list every id it adds and migrate the id rules explicitly. Either way: no `innerHTML`, `createElementNS` only.

4. **[MAJOR] F4 — Step 12 on the web DOM is under-specified and breaks existing rules** (spec line 155-156; `style.css:384-390,1193-1195,1092-1095`; `index.html:47-68`; `Docs/UI_MOTION.md` section 6 note). *Required revision*:
   - **Perspective per block, not on an ancestor**: `transform-origin` = viewport centre relative to the block; `transform: perspective(1500px) translate(dx,dy) translateZ(-90k) rotateX(..) rotateY(..) translate(-dx,-dy)`. No `perspective`, `transform-style`, `will-change` or `filter` on any ancestor: they would make it the containing block of the fixed camera stage, and a parent `perspective` does not reach `.stat-tile`, a grandchild of `main`.
   - **Transitions**: inline `transition: none` while a block is tilted. On end or skip, clear `transform` first, force a style flush, then clear `transition`, so the return is instant, not a 260 ms animation.
   - **Block list**: an exact selector list, snapshotted at 6.85 s: `.tour`, `section.status > .stat-tile`, `section.status > .card`, `main.page > .card:not([hidden])`, restricted to blocks that intersect the viewport. Cards shown after the snapshot keep their `@starting-style` entry untouched. State whether the header band is tilted.
   - **Portrait normalisation**: `ox/(innerWidth/2)` and `oy/(innerHeight/2)` clamped to [-1, 1]; `d` clamped so every block is flat by 8.6 s on an 844 px-tall phone.
   - **Test**: after the end and after a skip, every block's inline `style` is empty and its computed `transform` is `none`.

5. **[MAJOR] F5 — No fail-safe for a stuck overlay** (truth first, section 12.1). *Required revision*:
   - **Before creating anything**: feature-detect `getContext("2d") !== null`, `Path2D` and `roundRect`. On failure, create nothing.
   - **During the run**: wrap each frame in `try`/`catch`; a throw tears the overlay down. Add a 12 s hard cap through `setTimeout`, independent of rAF (parity with `REVEAL_HARD_CAP_S`).
   - **Time source**: rAF timestamps or `performance.now()` only, never `Date` (both benches freeze `Date`), with a stated per-frame `dt` clamp.
   - **Teardown**: cancel rAF and the timer, remove every listener, set the canvas to 0×0 and remove it, restore every inline style. No replay on `pageshow` with `persisted`.
   - **Also skip on** `pagehide` and on a `prefers-reduced-motion` change during the run.

6. **[MAJOR] F6 — The contract-migration list is inaccurate and incomplete** (spec lines 161-165). *Required revision*: replace it with this list. Each item keeps its original checks for `app.js`, `style.css` and `index.html`.
   - **(a)** `remote_motion_contract.rs:210` `ASSET_FILES` 11→12, plus the messages at `:1931` and `:1936` (RMO-S12, `:1909`). The CSP, the 30 `ELEMENT_IDS`, the labels and the `<style`/` style=` checks stay. The "creates no element id" check (`:1969-1975`) is extended to `reveal.js`.
   - **(b)** `remote_brand_contract.rs:344` and the literals at `:2432` and `:2435` (RMC-S54, `:2405`) 11→12, with an `include_bytes!` per file.
   - **(c)** RMC-S49 `remote_brand_contract.rs:1934-1938`: exactly two scripts, `<script src="reveal.js"></script>` before `<script src="app.js"></script>`; every other S49 check unchanged.
   - **(d)** RXB-S8 `remote_cross_browser_contract.rs:1256` 11→12, and `reveal.js` added to the scheme ban list at `:1257` (`http(s)://`, `importscripts`, `blob:`, `unsafe-inline`).
   - **(e)** `tests/fixtures/mod.rs:316` `ASSET_NAMES` 11→12 and `readme_fixture_tests.rs:108` (test `:98`). Without it, the fixture server answers 404 for `reveal.js` in Playwright and the captures.
   - **(f)** RPW-S3 `remote_playwright_contract.rs:62` `SPECS` 5→6, with the `reveal.spec.mjs` titles.
   - **(g)** Extend to `reveal.js`, in the new module: the RMC-S8 bans `remote_companion_contract.rs:1073-1087` and the storage bans of `remote_tour_contract.rs:864,930,1040`.
   - **(h)** No change to RMO-S6, RMO-S8, PTR-S9 or the camera ban: they read only `style.css` or `app.js` and must stay as they are. Remove "`remote_tour_contract` asset lists" and "RMO-S6 scope" from the migration list; there is nothing to migrate in either.
   - **(i)** Additive Rust tests: `routes_tests.rs:47-60,122-`, `server_tests.rs:1416` and a Funnel-anonymous `GET`/`HEAD /reveal.js` like `android_assets_tests.rs:186`.
   - **(j)** Docs: `Docs/REMOTE_COMPANION.md:1186` and `AI/ARCHITECTURE.md:454` say "eleven". Do **not** rewrite the 2026-10-13 ADR line: UIM-S1 (`ui_motion_spec_contract.rs:558`) pins "eleven-file asset set". Record the change in the 2026-12-07 ADR instead.

7. **[MAJOR] F7 — No deterministic plan for the existing bench and the README captures** (`playwright.config.mjs:21-27`, `capture_readme_web.sh:43,176-199`). The reveal would run in all five existing specs: clicks are intercepted for 9.5 s (degradation "lock keeps working", tour) and keys are swallowed. The 4000 ms virtual-time screenshot would capture the reveal. *Required revision*, with no production hook:
   - **Playwright**: set `reducedMotion: "reduce"` in `use` of `playwright.config.mjs`. `motion.spec.mjs` "full motion" already overrides it with `no-preference`; `reveal.spec.mjs` uses `no-preference`. Record this as a bench migration and pin it in RPW-S3.
   - **README captures**: add `--force-prefers-reduced-motion` to both Chrome runs of `capture_readme_web.sh`, document it in `Docs/README_ASSETS.md`, and have `readme_assets_contract` check the flag.

8. **[MAJOR] F8 — The tests cannot detect a non-V17 or a state-writing reveal** (spec lines 166-169; owner decision 4, BRV11). *Required revision*: add these to `remote_brand_reveal_contract.rs`:
   - every `WORDMARK_CONTOURS`/`STAR_CONTOURS` string of `crates/brand-reveal` appears verbatim in `reveal.js`;
   - the timeline constants (9.5, 1.25, 6.4, 0.6, 0.9, 90, 1500, 40, 34, 5.5, 0.8, 26, 680/1120) appear verbatim;
   - `reveal.js` has no `Date`, `fetch`, `XMLHttpRequest`, `EventSource`, `WebSocket`, `sendBeacon`, `import(`, storage, `textContent`, `classList`, `.hidden`, `.disabled`, `data-state`, `setAttribute("style"` or `cssText`, and no `setAttribute` on nodes it did not create.

   Add these Playwright tests on the three engines:
   - the overlay is present at about 1 s and gone within 12 s under `page.clock.setFixedTime`;
   - `#state` shows the scene's real state while the overlay is up;
   - a key skips;
   - under `reduce`, a `MutationObserver` installed by an init script sees no node added by `reveal.js`;
   - no console error.

9. **[MINOR] F9 — Theme and viewport.** The splash colour comes from `matchMedia("(prefers-color-scheme: dark)")` (`#101820`, else `#0047BB`), as `style.css:185` does. The overlay is `position: fixed; inset: 0`, so it covers the safe areas under `viewport-fit=cover` (`index.html:5`). Re-lay out on `resize`, which covers orientation changes and the iOS toolbar.
10. **[MINOR] F10 — Canvas budget.** Cap the DPR at 2 and the backing store at about 4 MP (a 4K desktop at DPR 2 is 33 MP). The prototype uses two canvases (cover `source-over`, trails `lighter` over transparent). If they become one, state the draw order, or the trails will add onto the blue cover.
11. **[MINOR] F11 — Overlay stacking and addressability.** Use a `z-index` above the camera stage (`style.css:1095`, 100). Allow a fixed class name (no id, no `style.css` rule) so tests can find the overlay rather than the camera canvas.
12. **[MINOR] F12 — State that `style.css` and `index.html` gain nothing but the script tag.** All overlay styling goes through CSSOM property writes (`el.style.x = …`, `setProperty`). `setAttribute("style")` and `style=` are blocked by `style-src 'self'` and would fail silently.
13. **[MINOR] F13 — Wheel and trackpad scrolling** during the reveal scroll the page under the cover: either skip on `wheel`, or state that block rects are read every frame.

## 5. Verdict
VALIDATION_VERDICT: REVISION_REQUIRED

---

# Round 2 — revision 2 of section 3 (subsections 3.1–3.8)
- **Date**: 2026-12-09, base `6d75eb6`, worktree `feat/remote-brand-reveal`.

## R2.1 Status of the round 1 findings

| F | Status | Evidence (spec section 3 / code) |
|---|---|---|
| F1 load order | **Closed** | 3.1: classic `<script src="reveal.js"></script>` first child of `<body>` (`index.html:17`); `app.js` tag unchanged, so the fixture marker `tests/fixtures/mod.rs:357` (`CAPTURE_APP_SCRIPT_MARKER`) still matches once. `document.body`, `matchMedia`, `innerWidth` and `devicePixelRatio` are all available to a parser-blocking script in `<body>`. |
| F2 gesture leak | **Closed** (notes N2, N3) | 3.2: window capture listeners, `preventDefault` + `stopImmediatePropagation`, canvas kept until the gesture's `click`/`keyup`; Playwright cases for `#lock` and the tour in 3.8. |
| F3 SVG ids | **Closed** | 3.1: canvas only, `Path2D`, `clip()`, `createLinearGradient`; no SVG/`innerHTML`/id (also keeps RXB-S8's `http://` ban satisfiable: no SVG namespace string). |
| F4 step 12 | **Mostly closed** (note N1) | 3.3: no ancestor perspective, inline `transition: none`, clear transform → reflow → clear transition, snapshot at 6.85 s, angles clamped to 11°/9° (prototype `:932`). Pivot and exact selector list left loose. |
| F5 fail-safe | **Closed** (note N4) | 3.4: feature detection, per-frame `try`/`catch`, 12 s `setTimeout` cap (parity `REVEAL_HARD_CAP_S`), rAF/`performance.now()` only, `pagehide`/`visibilitychange`/reduce change skip, full teardown. |
| F6 migrations | **Closed** (note N5) | 3.7 rows match the code: RMO-S12 (`remote_motion_contract.rs:210,1931,1936`), RMC-S49 (`remote_brand_contract.rs:1934-1938`), RMC-S54 (`:344,2432,2438`), RXB-S8 (`remote_cross_browser_contract.rs:1256-1257`), fixture `mod.rs:316` + `readme_fixture_tests.rs:108`, RPW-S3, RMC-S8 and storage bans; RMO-S8/PTR-S9/camera bans and the UIM-S1-pinned ADR line correctly left alone. |
| F7 determinism | **Closed** (note N6) | 3.6: global `reducedMotion: "reduce"`; no existing spec other than `motion.spec.mjs` reads motion (grep of `cards`, `degradation`, `signin`, `tour` specs and `fixtures.mjs`: no `animation`/`transition`/`reduce`), and `motion.spec.mjs:23,34` already sets both values explicitly. Its full-motion case only reads computed styles of `#state`/`#lock` (no click), so the running reveal does not break it. `--force-prefers-reduced-motion` is a Chromium content switch, honoured by `--headless=new`. |
| F8 test power | **Closed** | 3.8: contour strings and timeline constants verbatim (a simplified fade fails), state truth under cover, `#lock` tap/click, tour Escape, MutationObserver under reduce, no inline style left, no console error. |
| F9 theme/viewport | **Closed** | 3.1: `#0047BB`/`#101820`, `inset: 0`, re-layout on `resize`. |
| F10 canvas budget | **Closed** | 3.1: DPR ≤ 2, about 4 MP, single canvas with a stated draw order (trails drawn after the cover with the star window cut out). |
| F11 stacking | **Closed** | 3.1: class `brand-reveal`, no id, `z-index` > 100. The only `z-index` in `style.css` is `:1095` (camera stage); `.tour` is a plain section, not a top-layer `<dialog>`. The only View Transition (`app.js:1941-1960`) is started by a user camera action, which the capture listeners swallow during the reveal, so the top-layer `::view-transition` cannot overlap it. |
| F12 CSSOM only | **Closed** | 3.1 and 3.4: no `setAttribute('style')`, no `cssText`; `style.css` unchanged. |
| F13 wheel | **Closed** | 3.2: `wheel` skips. |

## R2.2 New findings (none blocking; binding notes for tester and developer)

1. **N1 [MINOR] Step 12 pivot and block list** (spec 3.3; prototype `:31,932`). V17 tilts every block about one shared vanishing point (`perspective-origin` at the stage centre). `transform: perspective(1500px) …` on each block puts the vanishing point at the block's own centre, so the blocks do not converge. *Rule*: set the block's inline `transform-origin` to the viewport centre expressed in the block's coordinates (restored at teardown), or use the `translate(dx,dy) … translate(-dx,-dy)` sandwich of round 1 F4. Use the exact list `section.status > .stat-tile`, `section.status > .card`, `main.page > .card:not([hidden])`, `.tour:not([hidden])` that intersect the viewport. The header band is not tilted. The depth is `BLOCK_DEPTH_PX * k` with `BLOCK_DISTANCE_SCALE`. Test: at the end and after a skip, every listed block has an empty inline `style` and computed `transform: none`.
2. **N2 [MINOR] Passive defaults** (spec 3.2). A `touchstart`/`wheel` listener on `window` is passive by default, so `preventDefault()` is silently ignored. *Rule*: register every capture listener with `{ capture: true, passive: false }`. Do not `preventDefault` a `keydown` that carries Ctrl, Meta or Alt, so browser shortcuts (reload, tab close) keep working. It still skips.
3. **N3 [MINOR] End of the swallow phase** (spec 3.2). Define the end for every skip kind. Pointer: the `click`, or 600 ms after `pointerup` **or `pointercancel`**. Key: the matching `keyup`, or 600 ms after it. `wheel`, `visibilitychange`, `pagehide`, a reduce change, an exception and the hard cap remove at once. Without the `pointercancel` rule, a cancelled iOS touch keeps a transparent, input-eating layer until the 12 s cap.
4. **N4 [MINOR] Lifetime edges** (spec 3.4). (a) Create nothing when `document.visibilityState === "hidden"` at start (a background-tab load would otherwise show a frozen cover on return). (b) Clamp the per-frame `dt` to `MAX_STEP_S` (0.05 s, `timeline.rs:30`), as round 1 F5 asked. (c) Wrap the whole IIFE, setup included, in `try`/`catch` with teardown. (d) The script runs once, so a bfcache restore replays nothing: state it in `Docs/UI_MOTION.md` section 12.
5. **N5 [MINOR] Documentation rows missing from 3.7**: `Docs/REMOTE_COMPANION.md:1186` and `AI/ARCHITECTURE.md:454` ("eleven"), the doc comments `remote_motion_contract.rs:209,1906` ("motion hooks live in style.css and app.js only"), `remote_brand_contract.rs:20,2402`, and the matrix text of RMO12/RXB8/RAC8 (`AI/VERIFICATION_MATRIX.md:3038,2317,2613`). The additive Rust tests of round 1 F6(i) also belong in the list: `routes_tests`, `server_tests`, and an anonymous Funnel `GET`/`HEAD /reveal.js`.
6. **N6 [MINOR] Bench and capture pins** (spec 3.6). Pin `reducedMotion: "reduce"` in the RPW-S3 config needles (`remote_playwright_contract.rs:430-446`). The touch case uses `test.use({ hasTouch: true })` inside `reveal.spec.mjs`, not a fourth project: RPW-S3 pins the three projects. The "gone within 12 s" assertion needs an explicit timeout of at least 13 s (the default `expect` timeout is 5 s, the test timeout 30 s). Under `page.clock.setFixedTime`, rAF and `setTimeout` keep running in real time. After adding the flag, rerun `capture_readme_web.sh` and update `screenshots/MANIFEST.toml` if any PNG changes (Docs/README_ASSETS.md: SHA-256, byte-identical reruns). Chromium was not available on this host to confirm the switch: the developer confirms it on the capture host, for example with a throw-away probe page.
7. **N7 [MINOR] Verbatim parity check**: compare the Rust literals after normalisation (`9.5_f32`/`9.5`, `1752.0 / 2000.0`, `680.0 / 1120.0`). Compare the contour strings with the Rust string continuations (`\` + newline) removed, so that formatting alone cannot fail the check or let a wrong value through.

## R2.3 Pillars (delta)
- Pillar 1: the only new attack surface is a public static asset under the unchanged CSP. Leaked-gesture scenarios (iOS follow-up click on Lock now, Escape marking the tour as seen, Space/Enter on a focused button) are closed by 3.2 together with N2 and N3. PASS.
- Pillar 3 (truth first): a stuck overlay is bounded by the feature detection, the per-frame catch, the 12 s cap and the N3/N4 edges. PASS.
- Pillar 6: every migration rewrites a count or a list and keeps the original checks. No test is weakened. PASS.

## R2.4 Verdict
All of F1–F13 are closed with rules that can be implemented and tested. N1–N7 are binding notes for the tester and the developer, not blockers.

VALIDATION_VERDICT: APPROVED
