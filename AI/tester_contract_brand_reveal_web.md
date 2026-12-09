# Tester Contract — Issue #709 PR 3 (web app start-up brand reveal, V17, `crates/remote/assets/reveal.js`)

- **Spec**: `AI/architect_spec_brand_reveal.md` section 3 (revision 2, 3.1–3.8) and the binding notes N1–N7 of
  the round 2 section of `AI/plan_evaluator_report.md` (VALIDATION_VERDICT APPROVED). Normative behaviour:
  `Docs/UI_MOTION.md` section 12; ADR 2026-12-07 (owner decisions 3 and 4, answer Q2). Matrix rows BRV8–BRV11.
- **Reference values**: the contours and constants are not copied into the tests; the tests read them from
  `crates/brand-reveal/src/{geometry,timeline}.rs` and `crates/gui/src/reveal.rs` (`REVEAL_HARD_CAP_S`) and
  compare them with `reveal.js` after the N7 normalisation, so the web copy follows the Rust crate.
- **Red state**: there is no production change in this commit. `reveal.js`, `AssetId::RevealJs`, the route, the
  script tag, the capture flag and its documentation do not exist yet.
- **Satisfiability check**: a throw-away reference implementation (a minimal `reveal.js` built on the rules
  below, `AssetId::RevealJs` and its route, the script tag, `--force-prefers-reduced-motion` in the shared
  `flags` array and one line in `Docs/README_ASSETS.md`) turned every test of this contract green: the 10
  `remote_brand_reveal_contract` tests, the migrated invariants, the 3 `reveal_asset_tests`, the fixture test,
  every `soos-remote` and `soos-test-fixtures` test, and the whole Playwright bench on chromium, firefox and
  webkit (105/105, the 45 reveal cases included). The full `soos-invariants` run had exactly the same
  85 host-only failures with and without it (NixOS: no `/usr/bin/bash` for the setup/install script
  contracts; they also fail on `main`). It was then removed; nothing of it is committed.

## Commands

```
nix develop -c env CARGO_TARGET_DIR=<checkout>/target cargo test --locked -p soos-invariants --lib remote_
nix develop -c env CARGO_TARGET_DIR=<checkout>/target cargo test --locked -p soos-remote --test reveal_asset_tests
nix develop -c env CARGO_TARGET_DIR=<checkout>/target cargo test --locked -p soos-test-fixtures --test readme_fixture_tests
scripts/remote_browser_tests.sh          # Playwright, three engines (CI: the advisory browser workflow)
```

## `tests/invariants/src/remote_brand_reveal_contract.rs` (10 tests, 10 Red)

All checks run on `reveal.js` with its comments removed (strings kept), so a comment can neither satisfy nor
break a rule.

| Test | Criterion | What it proves | Red evidence |
|---|---|---|---|
| `test_rbr_s1_reveal_js_is_served_and_embedded` | BRV8, 3.1, 3.5, F12 | `AssetId::RevealJs => Asset { … }` embeds `../assets/reveal.js` as `text/javascript; charset=utf-8`; `"/reveal.js"` maps to it; `style.css` has no reveal rule; `index.html` names the reveal only in its script tag | `read crates/remote/assets/reveal.js: No such file or directory` |
| `test_rbr_s2_contours_are_verbatim_copies_of_the_brand_reveal_crate` | owner decision 4, F8, N7 | the 4 `WORDMARK_CONTOURS` and 2 `STAR_CONTOURS` (Rust `\`-continuations removed) are each one JS string literal, byte for byte | same (no file) |
| `test_rbr_s3_constants_are_verbatim_copies_of_the_rust_values` | owner decision 4, F5, F8, N4(b), N7 | `const NAME = value;` declared once for the 13 timeline constants, the 7 geometry constants (incl. `WORDMARK_UNROLL_END_POINTS`, `LASER_CONTOURS`, trail steps) and `REVEAL_HARD_CAP_S`, equal after normalisation (`9.5_f32` = `9.5`, `1752.0 / 2000.0` = `1752 / 2000`); plus `TILT_MAX_Y_DEG = 11`, `TILT_MAX_X_DEG = 9` (N1, prototype `:932`) and `GESTURE_END_MS = 600` (N3); the normaliser itself is checked so the comparison cannot be vacuous | same |
| `test_rbr_s4_classic_iife_early_returns_and_try` | BRV9, 3.1, 3.4, F5, N4 | one IIFE spanning the file (optional `"use strict";`), no `import`/`export`; before the first attach call (`appendChild`, `insertBefore`, `prepend`, `append`, `before`, `after`): `prefers-reduced-motion: reduce` + `.matches`, `document.visibilityState` + `"hidden"`, `getContext("2d")`, `typeof requestAnimationFrame`, `typeof Path2D` (and `roundRect` if used), `return`; the attach is inside a `try` block; every named `requestAnimationFrame(cb)` callback runs its body in `try`/`catch` | same |
| `test_rbr_s5_one_aria_hidden_canvas_overlay` | BRV11, 3.1, F9–F12 | exactly one `createElement(`, a canvas; the only class written is `brand-reveal` (`.className = "brand-reveal"`); the only attribute written is `aria-hidden="true"`; CSSOM writes (`el.style.x =` or `setProperty`) for `position: fixed`, `inset: 0`, `touch-action: none`, a literal `z-index` > 100; `#0047BB`/`#101820` and `prefers-color-scheme: dark`; `Path2D(`, `.clip(`, `createLinearGradient(`, `"lighter"`, `getBoundingClientRect(`; `MAX_DPR = 2` and `MAX_BACKING_PIXELS` in 3.5–4.5 M, both used; no SVG (`createElementNS`, `<svg`) | same |
| `test_rbr_s6_no_html_eval_date_network_storage_style_id_or_app_state` | BRV8, BRV11, 3.4, F8, F12; migration 3.7 "Companion bans" | the RMC-S8 bans (`innerHTML`, `outerHTML`, `insertAdjacentHTML`, `document.write`, `eval(`, `new Function`, string timers, `setInterval`), the network bans (`fetch(`, XHR, `EventSource`, `WebSocket`, `sendBeacon`, `import(`, `importScripts`, schemes, `serviceWorker`), the PTR-S1/PTR-S4 storage bans and cookies, inline style (`setAttribute("style"`, `cssText`, `insertRule`, constructed sheets, `<style>`), ids (`.id`, `getElementById`, `#` selectors: every string with `#` is a hex colour), app state (`textContent`, `innerText`, `classList`, `data-state`, `dataset`, `.hidden`, `.disabled`, `.value`, `.checked`, focus/blur/click/dispatch, `history.`, `location`, `globalThis`); the identifier `Date` never appears; `performance.now()` does | same |
| `test_rbr_s7_capture_listeners_swallow_and_skip` | BRV10, 3.2, F2, F13, N2, N3 | the 9 events `pointerdown`, `pointerup`, `pointercancel`, `click`, `touchstart`, `touchend`, `keydown`, `keyup`, `wheel`; `capture: true, passive: false` and never `passive: true`/`capture: false`; `window.addEventListener`/`removeEventListener`, `preventDefault()`, `stopImmediatePropagation()`; `ctrlKey`/`metaKey`/`altKey` (combos keep their default); `"Shift"`, `"Control"`, `"Alt"`, `"Meta"` (bare modifiers do not skip); `GESTURE_END_MS` used | same |
| `test_rbr_s8_hard_cap_step_clamp_and_teardown` | BRV10, 3.4, F5, N3, N4 | a `setTimeout(…, REVEAL_HARD_CAP_S * 1000)`; a `Math.min(…MAX_STEP_S…)` step clamp; `"visibilitychange"`, `"pagehide"`, `"change"` (reduce query), `"resize"`; `cancelAnimationFrame(`, `clearTimeout(`, `.remove()`, `removeEventListener(`; no `"pageshow"` (no bfcache replay) | same |
| `test_rbr_s9_step12_blocks_and_step13_live_rectangles` | BRV11, 3.3, F4, N1 | the 4 N1 selectors appear in string literals; a CSSOM `transform-origin` write (pivot), `transition: none`, teardown clears `transform`, `transition` and `transform-origin` (`= ""` or `removeProperty`) with a forced reflow (`offsetWidth`/`offsetHeight`/`getComputedStyle(`); every `perspective(` template has `translateZ(`, `rotateX(`, `rotateY(` and no `rotate(`/`rotateZ(`/`scale`/`skew`/`matrix`; no `perspective`, `perspective-origin`, `transform-style`, `will-change`, `filter` style and no `documentElement.style`/`body.style`; `.stat-tile` and `.state` found by class; `PERSPECTIVE_PX`, `BLOCK_DEPTH_PX`, `BLOCK_DISTANCE_SCALE` used | same |
| `test_rbr_s10_readme_web_captures_force_reduced_motion` | 3.6, F7, N6 (the script change is tooling: Phase 4; the developer confirms the switch on the capture host and refreshes `screenshots/MANIFEST.toml` if a PNG changes) | `--force-prefers-reduced-motion` inside the shared `flags=(--headless=new …)` array, which both Chrome runs use (`"${flags[@]}"` twice); documented in `Docs/README_ASSETS.md` | `the shared Chrome flags force prefers-reduced-motion` |

## `crates/remote/tests/reveal_asset_tests.rs` (3 tests, 3 Red)

The asset id is reached through `route()` and pinned by its `Debug` name, so the file compiles before
`AssetId::RevealJs` exists (pattern of `android_assets_tests.rs`).

| Test | Criterion | Red evidence |
|---|---|---|
| `test_brv8_reveal_js_route_and_asset_table` | BRV8, 3.5: `GET`/`HEAD`, query ignored, `POST`/other → 405, `Allow: GET, HEAD`, near misses 404, own id `RevealJs` distinct from the 11 others, JS content type, embedded body = file, Funnel-public | `GET /reveal.js must route to an asset, got NotFound` |
| `test_brv8_reveal_js_is_served_public_no_store_with_the_unchanged_csp` | BRV8, 3.5, F6(i): real server, tailnet and anonymous Funnel: 200, JS, exact CSP, `nosniff`, `Cache-Control: no-store`, mandatory headers, no cookie, `HEAD` same headers and no body, `POST` 405 | `/…/assets/reveal.js must exist (spec 3.5): No such file or directory` |
| `test_brv8_index_loads_reveal_js_before_app_js` | BRV8, 3.1: the served `/` has `<script src="reveal.js"></script>` as first child of `<body>`, before `app.js` | `index.html loads reveal.js` |

## Fixture server (`tests/fixtures`)

| Test | Criterion | Red evidence |
|---|---|---|
| `readme_fixture_tests::test_rac_web_routes_serve_only_allow_listed_assets` (migrated, see below) | RAC8, 3.7 "Fixture server" | `ASSET_NAMES mirrors crates/remote/assets` (12 listed, 11 on disk) |

`tests/fixtures/mod.rs` `ASSET_NAMES` gains `reveal.js` (test-support code: without it the fixture answers 404
for `reveal.js` in Playwright and in the README captures).

## `tests/browser/specs/reveal.spec.mjs` (15 tests; Playwright, chromium, firefox, webkit)

File-level `test.use({ reducedMotion: "no-preference" })`, `test.setTimeout(45000)`; overlay locator
`canvas.brand-reveal`; `REVEAL_END_TIMEOUT_MS = 13000` (N6: > the 12 s cap, the default `expect` timeout is
5 s); skips must remove the overlay within 2 s (600 ms gesture bound + margin); `openApp` freezes `Date` and rAF
and timers keep running in real time.

| Test | Criterion |
|---|---|
| `the overlay covers the page at about one second and is gone within twelve seconds` | BRV11, 3.1: present, `aria-hidden="true"`, no id, `position: fixed`, `z-index` > 100, covers the viewport, backing store ≤ 4.5 MP; still present at 1 s; gone within 13 s |
| `the state is true while the overlay covers it` | BRV11 truth first: `#state` reads `Unlocked` / `data-state="unlocked"` while the overlay is up |
| `a click on Lock now during the reveal skips it and sends no lock` | BRV10, F2: mouse click at the centre of an enabled `#lock`: overlay gone, no `POST /api/lock` after the gesture bound, `#lock` not `.is-pending` |
| `a tap on Lock now during the reveal skips it and sends no lock` | BRV10, F2, N6: same with `test.use({ hasTouch: true })` and `page.touchscreen.tap` (the iOS follow-up click) |
| `Escape during the reveal skips it and leaves the tour open and unseen` | BRV10, F2: tour open (`tourSeen: false`), Escape: overlay gone, tour still visible, `localStorage` flag still absent |
| `a key skips the reveal and a bare modifier does not` | BRV10, N5 of PR 2 / F2: `Shift` alone keeps the overlay; `KeyA` removes it |
| `a modifier combination skips without losing its default action` | N2: `Control+KeyB` skips, and no keydown carrying Ctrl/Meta/Alt had `preventDefault()` called (recorded by an init-script wrapper) |
| `a hidden page skips the reveal` | BRV10, 12.1: `visibilityState` → `hidden` + `visibilitychange`: overlay gone |
| `with reduced motion the reveal adds nothing` | BRV9, F8: a MutationObserver installed before any script sees no canvas added and no `style` attribute written; no overlay; no lock request |
| `without Path2D the reveal adds nothing` | F5 feature detection: no overlay, no page error (the fixture's page-error guard) |
| `an exception in a frame tears the overlay down at once` | 3.4: canvas drawing calls throw once a flag is raised; overlay gone within 2 s, no uncaught error, state still shown |
| `a stalled frame loop is ended by the hard cap` | 3.4, F5: rAF stops calling back after 3 frames; the overlay is still removed within 13 s |
| `no inline style is left on the cards after the end` | 3.3, N1: every step 12 block has an empty `style` attribute and computed `transform: none` |
| `no inline style is left on the cards after a skip` | 3.3, N1: same after a key skip at about 7.3 s (inside step 12) |
| `no console error during the reveal` | 3.8: no console error located in `reveal.js` and no CSP violation during a full run |

**Red / local run**: run in the pinned Playwright image (`v1.64.0-noble@sha256:06a9…`) with the same flags as
`scripts/remote_browser_tests.sh` plus a read-only `/nix/store` mount (the NixOS-built fixture server links
against it). Without `reveal.js`: 39 failures (13 tests × 3 engines), each on
`expect(locator).toHaveCount(expected) failed` for `canvas.brand-reveal` = 1; the reduced-motion and `Path2D`
tests (2 × 3) pass as regression guards; every existing spec passes under the new `reducedMotion: "reduce"`
default. With the throw-away reference: 105/105.

## Migrated existing tests (recorded migrations, owner decision 4; spec 3.7, F6, N5, N6)

Every migration keeps the original checks for `app.js`, `style.css` and `index.html` and only adds the twelfth
asset / the second script tag. No tolerance, bound or verdict is relaxed.

| Test | Old assertion | New assertion | Mandating line |
|---|---|---|---|
| `remote_motion_contract::test_rmo_s12_csp_assets_ids_and_labels_unchanged` (RMO-S12) | `ASSET_FILES: [&str; 11]`; "the eleven assets, no new file"; 11 `include_bytes!`; `app.js` creates no id | `ASSET_FILES: [&str; 12]` (+ `reveal.js`); 12 `include_bytes!`; **added**: `reveal.js` creates no id (`.id = `, `.id=`, `setAttribute("id"`); CSP, the 30 element ids, labels, `<style`/` style=`/`view-transition` bans unchanged; doc comment updated (N5) | 3.7 RMO-S12, F6(a) |
| `remote_brand_contract::test_rmc_s49_no_inline_style_script_or_data_uri` (RMC-S49) | exactly one `<script>`, `<script src="app.js"></script>` present | exactly two `<script>` tags, each with `src` only (classic: no `defer`/`async`/`type`); `<script src="reveal.js"></script>` is the first child of `<body>`; `app.js` tag unchanged, after `reveal.js`, last element of `<body>`; every other S49 check unchanged | 3.1, 3.7 S49, F1, F6(c) |
| `remote_brand_contract::test_rmc_s54_system_fonts_and_fixed_asset_set` (RMC-S54) | 11 files on disk, 11 `include_bytes!`, each listed file embedded | 12 (+ `reveal.js`), each embedded; module and test doc comments updated (N5) | 3.7 S54, F6(b) |
| `remote_cross_browser_contract::test_rxb_s8_no_new_network_surface` (RXB-S8) | 11 asset files; scheme bans over `app.js`, `sw.js`, `style.css`, manifest | 12 asset files; the same bans also over `reveal.js` | 3.7 RXB-S8, F6(d) |
| `readme_fixture_tests::test_rac_web_routes_serve_only_allow_listed_assets` (RAC8) | `ASSET_NAMES.len() == 11` | `== 12`; **added**: `GET /reveal.js` → `Asset("reveal.js")`; on-disk mirror check unchanged | 3.7 "Fixture server", F6(e) |
| `remote_playwright_contract::test_rpw_s3_specs_cover_the_rxb_behaviours` (RPW-S3; green in this commit, since the spec file and the config are both bench files written here) | `SPECS: [_; 5]`; config needles `forbidOnly`, `retries`, `timezoneId`, `locale` | `SPECS: [_; 6]` with the 15 `reveal.spec.mjs` titles; **added** needle `reducedMotion: "reduce"` in the shared `use`; exactly three projects; only `motion.spec.mjs` and `reveal.spec.mjs` contain `reducedMotion: "no-preference"`; `reveal.spec.mjs` uses `test.use({ hasTouch: true })`, `page.touchscreen.tap(`, `"/api/lock"`, `MutationObserver`, `canvas.brand-reveal`, `REVEAL_END_TIMEOUT_MS = 13000`; every other check unchanged | 3.6, 3.7 RPW-S3, F7, N6 |
| `tests/browser/playwright.config.mjs` (bench, not a test) | no motion preference | `use.reducedMotion: "reduce"` for every project; `motion.spec.mjs` already sets both values explicitly per describe, so it needs no change | 3.6, F7 |

Red evidence of the migrated tests: RMO-S12 `the twelve assets (the base eleven plus reveal.js), no other new
file`; RMC-S49 `exactly two <script> tags`; RMC-S54 `the asset directory holds exactly twelve files`; RXB-S8
`the asset set keeps eleven files plus reveal.js`; RAC8 `ASSET_NAMES mirrors crates/remote/assets`.

Not migrated (spec 3.7 "Unchanged", F6(h)): RMO-S6, RMO-S8, PTR-S9 and the camera bans read only `style.css` /
`app.js`; the 2026-10-13 ADR line pinned by UIM-S1 ("eleven-file asset set") is not edited. The RMC-S8 and
PTR-S1/PTR-S4 bans are extended to `reveal.js` in the new module (RBR-S6), not by editing those tests (F6(g)).
N5 matrix texts (RMO12, RXB8, RAC8) and `Docs/REMOTE_COMPANION.md:1186`, `AI/ARCHITECTURE.md:454` ("eleven") are
read by no test: they belong to the developer / traceability phase.

## Decisions taken where the spec is silent (binding for the developer)

1. **Constant names**: `reveal.js` uses the Rust names (`const REVEAL_TOTAL_S = 9.5;` …), so N7 parity is a name
   match plus a value match. Names added for web-only values: `TILT_MAX_Y_DEG = 11`, `TILT_MAX_X_DEG = 9`,
   `GESTURE_END_MS = 600`, `MAX_DPR = 2`, `MAX_BACKING_PIXELS` (≈ 4 MP, a product of literals).
2. **Structure**: one IIFE; setup inside `try`; the frame callback is a named function passed to
   `requestAnimationFrame(name)` whose body is a `try`/`catch`.
3. **Overlay identity**: `.className = "brand-reveal"` (not `classList`), `setAttribute("aria-hidden", "true")` is
   the only `setAttribute`; one `createElement` call in the whole file.
4. **No id selectors**: step 13 finds the tile and the state line by class (`.stat-tile`, `.state`).
5. **Hard cap**: `setTimeout(…, REVEAL_HARD_CAP_S * 1000)` with `REVEAL_HARD_CAP_S = 12` copied from `soos-gui`.

### Flakiness check

Invariant and Rust tests are static or use the paused Tokio clock; three consecutive invariant runs gave the
same result. The Playwright reveal cases passed on all three engines in one full run with the reference.
The Playwright timings (1 s presence, 7.3 s step 12 skip, 13 s end) leave ≥ 1 s margins against the 9.5 s timeline
and the 12 s cap.
