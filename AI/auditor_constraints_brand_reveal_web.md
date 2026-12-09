# Audit Constraints — Issue #709 PR 3 (web app start-up brand reveal, `crates/remote/assets/reveal.js`)

- **Phase**: 3 (auditor), branch `feat/remote-brand-reveal`, base `4e01b00` (Red contract).
- **Inputs**: `AI/architect_spec_brand_reveal.md` section 3 (revision 2); notes N1–N7 of the round 2 section of
  `AI/plan_evaluator_report.md`; `AI/tester_contract_brand_reveal_web.md` and its tests; `crates/remote/src/{assets.rs,
  routes.rs,http.rs}`; `crates/remote/assets/{index.html,app.js}`; `scripts/capture_readme_web.sh`;
  `Docs/prototypes/brand_reveal_prototype.html` (V17); `crates/gui/src/reveal.rs` (PR 2).
- **Threat summary**: the only new surface is one public static script under the unchanged CSP. The real risks are
  UI-level: a cover that hides the lock state too long, a skip gesture that leaks into Lock now / Unlock / passkey
  sign-in / the tour, input swallowed after the cover is gone, and per-frame cost on phones. The constraints below
  close each of them with a test.

## Audit Constraints — Issue #709 (PR 3)

| # | Constraint | Applies to (file::fn) | Verified by (test / lint / invariant / grep) |
|---|---|---|---|
| W1 | `AssetId::RevealJs` (doc comment `/// \`/reveal.js\`: the start-up brand reveal.`), one `asset()` arm `content_type: "text/javascript; charset=utf-8"`, `body: include_bytes!("../assets/reveal.js")`; no other change to `asset()`. No `unwrap`/`expect`/indexing; the match stays exhaustive (no `_` arm). | `crates/remote/src/assets.rs:8-32, 46-91` | RBR-S1, RMO-S12, RMC-S54, `reveal_asset_tests::test_brv8_reveal_js_route_and_asset_table`; `cargo clippy -p soos-remote --all-targets -- -D warnings` |
| W2 | One route line `"/reveal.js" => Some(Route::Asset(AssetId::RevealJs)),` inside `read_route` (GET/HEAD only, so POST/other → 405 and `Allow: GET, HEAD` come from the existing code). `is_funnel_public` is **not** edited (`Route::Asset(_)` already covers it). No new API route, no new header path. | `crates/remote/src/routes.rs:211-236, 451-463` | RBR-S1, `test_brv8_reveal_js_route_and_asset_table`, `test_brv8_reveal_js_is_served_public_no_store_with_the_unchanged_csp` (anonymous Funnel GET/HEAD) |
| W3 | `MANDATORY_HEADERS` and `HARDENING_HEADERS` unchanged: `Cache-Control: no-store`, the exact CSP (`script-src 'self'`, `style-src 'self'`), `nosniff`. No per-asset cache exception for `reveal.js` (a cached copy could outlive a fix). | `crates/remote/src/http.rs:263-280` | `test_brv8_reveal_js_is_served_public_no_store_with_the_unchanged_csp`, RMO-S12 (CSP literal), RXB-S8 |
| W4 | `index.html` gains exactly `<script src="reveal.js"></script>` as the first child of `<body>` (classic: no `defer`/`async`/`type`/`nonce`/inline body); `app.js` tag unchanged and last; `style.css` unchanged. | `crates/remote/assets/index.html:17,118` | RMC-S49, RBR-S1, `test_brv8_index_loads_reveal_js_before_app_js` |
| W5 | CSP-clean script: no inline script/style, no `eval`/`new Function`/string timers/`setInterval`; styling only through CSSOM property writes (`el.style.x = …`, `setProperty`); never `setAttribute("style")`, `cssText`, `insertRule`, constructed sheets. | `crates/remote/assets/reveal.js` | RBR-S6, Playwright "no console error during the reveal" (CSP violations are console errors) |
| W6 | No new attack surface: no network (`fetch`, XHR, `EventSource`, `WebSocket`, `sendBeacon`, `import()`, URL schemes), no storage/cookies, no `Date`, no `location`/`history`/`globalThis`, no element id, no read or write of app state (`textContent`, `classList`, `data-state`, `dataset`, `.hidden`, `.disabled`, `.value`, `.checked`), no `focus`/`blur`/`click`/`dispatchEvent`. | `reveal.js` | RBR-S6, RMO-S12 (no id), RXB-S8 (schemes) |
| W7 | Early returns before any DOM effect: reduced motion (`matchMedia(...).matches`), `document.visibilityState === "hidden"`, no 2D context, no `requestAnimationFrame`, no `Path2D` (and `roundRect` if used). The single `createElement("canvas")` may precede the `getContext` probe only while detached; no style write, no listener and no attach happens before every check has passed. | `reveal.js` (IIFE head) | RBR-S4, Playwright "with reduced motion the reveal adds nothing" (MutationObserver), "without Path2D the reveal adds nothing" |
| W8 | **The lock state is never masked for long** — three independent bounds: (a) every frame body in `try`/`catch` → teardown; (b) the hard cap `setTimeout(teardown, REVEAL_HARD_CAP_S * 1000)` is armed during setup, before the first frame, and is **cleared only by the final teardown, never at a skip**, so the transparent swallow phase after a skip is bounded by the same 12 s; (c) `visibilitychange` to hidden, `pagehide` and a `change` of the reduce query to `matches` tear down at once. The app writes the true state underneath at all times. | `reveal.js` (setup, `teardown`, frame callback) | RBR-S4, RBR-S8, Playwright "the state is true while the overlay covers it", "a hidden page skips the reveal", "an exception in a frame…", "a stalled frame loop…", **WT3**, **WT4**, **WT5** |
| W9 | **A skip gesture never reaches the app**: window listeners `{ capture: true, passive: false }` for the 9 events; every swallowed event gets `stopImmediatePropagation()` **unconditionally**; `preventDefault()` on all of them except a `keydown` carrying Ctrl, Meta or Alt (N2: the default stays, propagation still stops — `tourKeydown` of `app.js:3001` closes the tour on any `Escape`, modifiers included). | `reveal.js` (input handler) | RBR-S7, Playwright click / tap / Escape / modifier tests, **WT6** |
| W10 | **A `click` that is not part of a skipped gesture also skips** (and ends at once: it is its own gesture end). Assistive technologies, voice control and switch access can activate a button with a lone `click`; without this rule such users have every activation silently eaten for up to 9.5 s. | `reveal.js` (input handler) | **WT1** |
| W11 | Swallow-phase end exactly as N3: pointer → the `click`, or `GESTURE_END_MS` after `pointerup` **or `pointercancel`**; key → `GESTURE_END_MS` after the matching `keyup`; `wheel`, a lone `click`, page hide, reduce change, an exception and the cap → at once. Re-arming the gesture timer clears the previous one. | `reveal.js` | RBR-S3 (`GESTURE_END_MS = 600`), RBR-S7, **WT2**, Playwright skip tests |
| W12 | Teardown is one idempotent function (a `done` flag checked first) whose steps cannot be skipped by an earlier throw (one `try` per step, or the canvas removal and listener removal in their own `try`): `cancelAnimationFrame`, `clearTimeout` (cap and gesture), `removeEventListener` of **every** registered listener with the **same `capture` value** it was added with (a mismatched flag silently leaves the listener), the reduce-query and `resize` listeners, restore of every step 12 inline style (W17), `canvas.remove()`. The frame callback returns without drawing or requesting a frame once `done` is set. | `reveal.js::teardown`, frame callback | RBR-S8, **WT7** (Lock now works after the end), **WT9** (no canvas work after the end), inline-style tests |
| W13 | Setup (everything after the early returns) runs in one `try` whose `catch` calls the same teardown, so a canvas or listeners attached before the throw are removed; the exception never escapes (the page-error guard of the bench fails the test). | `reveal.js` (setup) | RBR-S4, **WT8** |
| W14 | bfcache-safe: no `unload`/`beforeunload` listener; `pagehide` tears down; no `pageshow` replay (N4(d): the script runs once; state it in `Docs/UI_MOTION.md` section 12). | `reveal.js`, `Docs/UI_MOTION.md:321+` | RBR-S8 (no `pageshow`), **RBR-S11**, **WT4** |
| W15 | Accessibility: the canvas is `aria-hidden="true"`, never focusable (no `tabIndex`/`tabindex`/`autofocus`/`role`/`contentEditable`), no focus moves; the app is never made `inert` or `aria-hidden`, so screen readers keep it; the only attribute written is `aria-hidden` on the canvas. | `reveal.js` | RBR-S5, RBR-S6 (`.focus(`), **RBR-S11** |
| W16 | Per-frame cost bounded on phones: the contour `Path2D` objects are built **once during setup** (never per frame, never lazily later); trail/laser polylines sampled once into fixed arrays (the prototype's SVG `getPointAtLength` is not available: no SVG); no array grows across frames (any per-frame scratch array is bounded by a constant such as `TRAIL_SAMPLES`); a constant number of gradients per frame; `dt` clamped with `MAX_STEP_S`; the backing store is sized only at setup and on `resize` (DPR ≤ `MAX_DPR`, pixels ≤ `MAX_BACKING_PIXELS`), never per frame, and `resize` never creates a second canvas. | `reveal.js` (setup, frame callback, resize) | **WT10** (Path2D from path data built once), RBR-S3, RBR-S5, RBR-S8, Playwright overlay test (≤ 4.5 MP); review grep `grep -n "\.push(\|new Path2D(\|createElement(" reveal.js` |
| W17 | Step 12 writes only `transform`, `transition` and `transform-origin`, only on the N1 block list snapshotted once, and restores each one (clear `transform`/`transform-origin`, force a reflow, clear `transition`) in teardown on every path (end, skip, exception, cap). No `pointer-events` write anywhere: the canvas stays the hit target of every press until it is removed, so no control underneath is pressed, focused or activated through it. | `reveal.js` (step 12, teardown) | RBR-S9, **RBR-S11**, Playwright "no inline style is left on the cards after the end / after a skip" |
| W18 | Truth first, no spoofing: the canvas draws brand marks and the step 13 glint/sweep only, positioned from live `getBoundingClientRect()` of `.stat-tile` / `.state`; it never draws text (`fillText`/`strokeText`/`measureText`) and never reads the state text or `data-state`, so it can never display a lock state of its own. | `reveal.js` (step 13) | RBR-S6, RBR-S9, **RBR-S11**, Playwright "the state is true while the overlay covers it" |
| W19 | Public Funnel exposure is acceptable: `/reveal.js` is static, identical for every caller, contains no secret, session or user data, sets no cookie; no new authenticated or public API route. | `routes.rs`, `reveal.js` | `test_brv8_reveal_js_is_served_public_no_store_with_the_unchanged_csp`, RBR-S6 |
| W20 | README capture determinism: `--force-prefers-reduced-motion` in the shared `flags=(--headless=new …)` array (`scripts/capture_readme_web.sh:175`), used by both runs (`:194`, `:199`); documented in `Docs/README_ASSETS.md`; the developer confirms the switch on the capture host (N6) and updates `screenshots/MANIFEST.toml` only if a PNG changes. | `scripts/capture_readme_web.sh`, `Docs/README_ASSETS.md` | RBR-S10; README capture rerun (byte-identical PNGs) |
| W21 | Documentation rows of N5 (`Docs/REMOTE_COMPANION.md:1186`, `AI/ARCHITECTURE.md:454` "eleven", matrix RMO12/RXB8/RAC8, `Docs/UI_MOTION.md` section 12 bfcache sentence). The doc comment of RMO-S12 (`remote_motion_contract.rs:1908-1911`) still says "motion hooks live in `style.css` and `app.js` only": a comment-only rewording is allowed (no assertion change). | docs | traceability phase review |
| W22 | Test integrity: no test of commit `4e01b00` or of this audit commit is modified, weakened or deleted; the developer changes production files, `Docs/`, `scripts/capture_readme_web.sh` and screenshots only. | all | `git diff 4e01b00..HEAD -- tests/ crates/remote/tests/` shows only this audit commit |
| W23 | Gates: `cargo fmt --all -- --check`, workspace clippy `-D warnings`, `cargo test --workspace`, `cargo deny --locked check` (no new dependency), English only in code, comments and docs. | workspace | `./save.sh` / the full gate |

### Extra tests written by the auditor (committed with this document; Red until `reveal.js` exists)

| # | Test | Location | Exact expectation |
|---|---|---|---|
| WT1 | `a click without a press skips the reveal and sends no lock` | `tests/browser/specs/reveal.spec.mjs:316` | `#lock.click()` from script during the reveal: overlay gone ≤ 2 s; after 900 ms no `POST /api/lock`; `#lock` not `.is-pending` (W9, W10) |
| WT2 | `a cancelled pointer ends the swallow within the gesture bound` | `reveal.spec.mjs:329` | synthetic `pointerdown` then `pointercancel` on `<body>`: overlay gone ≤ 2 s (not at the 12 s cap) (W11) |
| WT3 | `a press held after the skip is ended by the hard cap` | `reveal.spec.mjs:340` | `mouse.down()` at (2, 2) and never released: overlay gone ≤ 13 s (the cap is not cleared at the skip) (W8) |
| WT4 | `pagehide ends the reveal` | `reveal.spec.mjs:349` | `pagehide` on `window`: overlay gone ≤ 2 s (W8, W14) |
| WT5 | `switching to reduced motion ends the reveal` | `reveal.spec.mjs:356` | `page.emulateMedia({ reducedMotion: "reduce" })`: overlay gone ≤ 2 s (W8) |
| WT6 | `a modified Escape skips the reveal and leaves the tour open and unseen` | `reveal.spec.mjs:363` | tour open, `Control+Escape`: overlay gone ≤ 2 s; after 900 ms the tour is visible and the storage flag is absent (W9) |
| WT7 | `Lock now works once the reveal has ended` | `reveal.spec.mjs:380` | key skip, overlay gone, 900 ms later a mouse click on `#lock` sends exactly one `POST /api/lock` (all capture listeners removed) (W12) |
| WT8 | `an exception during setup leaves no overlay and no listener` | `reveal.spec.mjs:393` | `window.addEventListener("wheel", …)` throws: no page error, no overlay after 1.5 s, a click on `#lock` sends one `POST /api/lock` (W13) |
| WT9 | `the frame loop stops after the reveal` | `reveal.spec.mjs:415` | 2D canvas calls (prototype methods) counted: > 0 during the reveal; constant over 700 ms once the overlay is gone (W12). Counted through canvas work, not `requestAnimationFrame`, because the page clock of `openApp` replaces `requestAnimationFrame` after init scripts on Chromium |
| WT10 | `the contour paths are parsed once` | `reveal.spec.mjs:445` | `Path2D` built from a path-data string: same count at about 1 s and 3.5 s, overlay still present (W16) |
| RBR-S11 | `test_rbr_s11_bfcache_safe_never_focusable_no_text_and_always_the_hit_target` | `tests/invariants/src/remote_brand_reveal_contract.rs:1149` | comment-free `reveal.js` has no `unload`/`beforeunload`, `tabindex`/`tabIndex`/`autofocus`/`contentEditable`/`role`, `inert`, `fillText`/`strokeText`/`measureText`, and no CSSOM `pointer-events` write (W14, W15, W17, W18) |

RPW-S3 (`remote_playwright_contract.rs`) now also pins the ten WT titles (additive; the check stays green).

**Satisfiability**: a throw-away lifecycle-only `reveal.js` (canvas, capture listeners, cap, N3 gesture ends, lone-click
skip, idempotent per-step teardown, contours parsed at setup) plus the temporary script tag turned the whole Playwright
bench green on chromium, firefox and webkit: **135/135** (105 existing + 30 new), and RBR-S11 green. It was then removed;
nothing of it is committed. **Red**: WT1–WT7, WT9, WT10 fail on `toHaveCount(1)` without `reveal.js`; WT8 passes in Red
as a regression guard (like the reduced-motion and `Path2D` cases); RBR-S11 fails on the missing file.

### Findings on the tester contract (no test weakened, none unsatisfiable)

- **Migrations** (compared with `git show 2d924b7:<file>`): RMO-S12, RMC-S49, RMC-S54, RXB-S8, RAC8 and RPW-S3 each keep
  every original check and only add the twelfth file / second script tag / new needles (RMC-S49 additionally pins
  `src`-only classic scripts and `app.js` as the last element of `<body>`; RMO-S12 adds the id ban on `reveal.js`).
  No count, tolerance or verdict is relaxed. PASS.
- **Weak on Chromium**: `a stalled frame loop is ended by the hard cap` stubs `requestAnimationFrame` in an init script,
  but `page.clock.setFixedTime` (in `openApp`) replaces it afterwards on Chromium, so there the loop never stalls and the
  case passes on the natural 9.5 s end. It is effective on firefox and webkit (WT9 showed the same override), and WT3
  checks the cap on every engine. Not blocking; recorded for the traceability phase.
- No wrongly Red/Green test found; RBR-S1–S10 are Red for the stated reason; the reference run of the tester and this
  one agree.

### Pre-existing violations found (not introduced by this change)

- `tourKeydown` (`crates/remote/assets/app.js:3001`) ignores modifiers (closes the tour on Ctrl/Alt+Escape). Harmless
  on its own; it is why W9 requires `stopImmediatePropagation()` for modifier combinations too.
- The full `soos-invariants` run has host-only failures on NixOS (e.g. `setup_user_phase_contract::test_set_u17_…`,
  no `/usr/bin/bash`); they also fail on `main`.

### Accepted residual risks

- A press held past the 12 s cap and released after teardown: the down target (the canvas) is gone, so engines do not
  deliver the click to a control; Lock now is the safe direction and Unlock needs a passkey ceremony. Accepted.
- An exception tears down at once even mid-gesture (N3); a follow-up click could then reach the app. Bug path only,
  same bounds as above. Accepted.

### Grep record (checklist)

- Panic paths: `grep -nE '\.unwrap\(|\.expect\(|panic!' crates/remote/src/assets.rs crates/remote/src/routes.rs` → none.
- Unsafe: `crates/remote/src/lib.rs:42` `#![forbid(unsafe_code)]`; the change adds none.
- Output isolation, filesystem, secrets, PAM: not affected (static asset, no I/O at run time, no log line).
- Supply chain: no new dependency, no workflow change; `scripts/capture_readme_web.sh` gains one Chrome flag only.

### Clearance: CLEARED
