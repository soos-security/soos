# Candid Review Report

- **Date**: 2026-12-09
- **Target Branch**: `feat/remote-brand-reveal` (PR 3 of GitHub #709)
- **Base (merge-base)**: `6d75eb6`
- **Reviewed-Diff-Fingerprint**: `14adeb63fd601f6acbc3203312e3a0ba235044b0129bf56a13ff058096375946`
- **Audited Files**: AI/ARCHITECTURE.md, AI/BACKLOG.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_brand_reveal.md,
  AI/auditor_constraints_brand_reveal_web.md, AI/tester_contract_brand_reveal_web.md, AI/walkthroughs/295_web_brand_reveal.md,
  Docs/README_ASSETS.md, Docs/REMOTE_COMPANION.md, Docs/UI_MOTION.md, crates/remote/assets/index.html,
  crates/remote/assets/reveal.js, crates/remote/src/assets.rs, crates/remote/src/routes.rs,
  crates/remote/tests/reveal_asset_tests.rs, scripts/capture_readme_web.sh, tests/browser/playwright.config.mjs,
  tests/browser/specs/reveal.spec.mjs, tests/fixtures/mod.rs, tests/fixtures/tests/readme_fixture_tests.rs,
  tests/invariants/src/lib.rs, tests/invariants/src/remote_brand_contract.rs,
  tests/invariants/src/remote_brand_reveal_contract.rs, tests/invariants/src/remote_cross_browser_contract.rs,
  tests/invariants/src/remote_motion_contract.rs, tests/invariants/src/remote_playwright_contract.rs

## 1. Executive Summary

The diff adds a twelfth embedded web asset, `reveal.js` (a classic IIFE loaded as the first child of `<body>`),
which draws the V17 start-up brand reveal on one `aria-hidden` canvas over the soos-remote app, plus one route
arm, one asset-table arm, the recorded contract migrations of the asset-count tests, a Playwright default of
reduced motion, and a reduced-motion flag for the README captures. No PAM, daemon, IPC or CSP change. The
overlay is bounded by a 12 s `setTimeout` hard cap armed before any other setup, every frame and handler is
in `try/catch` with an idempotent teardown, and the skip gesture is swallowed at window capture. No CRITICAL
or MAJOR finding; two MINOR and one SUGGESTION below.

## 2. Test Changes (mechanical listing)

Test files touched: `crates/remote/tests/reveal_asset_tests.rs` (new), `tests/browser/specs/reveal.spec.mjs` (new),
`tests/invariants/src/remote_brand_reveal_contract.rs` (new), `tests/browser/playwright.config.mjs`,
`tests/fixtures/mod.rs`, `tests/fixtures/tests/readme_fixture_tests.rs`, `tests/invariants/src/lib.rs`,
`tests/invariants/src/remote_{brand,cross_browser,motion,playwright}_contract.rs`.

Removed/changed assertions (each compared with `git show 6d75eb6:<file>`):
- `readme_fixture_tests.rs` `ASSET_NAMES.len() == 11` → `12`, plus a new `/reveal.js` route assertion; the on-disk
  equality check is kept. Justified by the asset addition (architect spec 3.7 recorded migration).
- `remote_brand_contract.rs` RMC-S49 "exactly one `<script>`" → exactly two; the original `app.js` tag check is kept,
  and new checks pin `src`-only attributes, `reveal.js` as first child of `<body>`, `reveal.js` before `app.js`,
  `app.js` last in `<body>`. Stricter, not weaker. RMC-S54 eleven → twelve (listing equality and `include_bytes!`
  count kept).
- `remote_cross_browser_contract.rs` RXB-S8 count 11 → 12; the scheme-ban loop is extended to `reveal.js`.
- `remote_motion_contract.rs` RMO-S12 eleven → twelve with exact set equality kept; new "reveal.js creates no id".
- `remote_playwright_contract.rs`: `SPECS` gains the reveal spec; RPW-S3 gains reduced-motion and project-count checks.
No `#[ignore]`, `should_panic`, tolerance or epsilon added. `git diff 6aeb8ae..HEAD -- tests/ crates/*/tests` is
empty: the developer commits touched no test after the tester/auditor commits.

Playwright default `reducedMotion: "reduce"`: only `motion.spec.mjs` used motion-dependent assertions
(`grep animation|transition` matches only it) and it opts back to `no-preference` (RPW-S3 enforces that only
motion and reveal specs do), so no existing spec lost coverage.

## 3. Deep Reasoning Audit

### Logic & Architecture
- CSP: `http.rs` untouched; RMO-S12 still pins the exact CSP string. Overlay styling uses CSSOM property writes
  (allowed under `style-src 'self'`), no `setAttribute("style")`, no `<style>`. PASS.
- Asset set: `assets.rs` arm, `routes.rs` read route, `is_funnel_public` covers every `Route::Asset(_)`; `sw.js`
  has no precache list to update. Content type `text/javascript; charset=utf-8`. PASS.
- Timeline `frameAt` matches the Rust port shape (verified by RBR-S2/S3 verbatim-constant tests, which pass).
- `localTime`, `unroll`, `wrap` guard non-finite values; `pointAt` handles zero-length contours. PASS.
- Scenario: canvas appended while `<body>` is still being parsed → it becomes the first child; no CSS or `app.js`
  code depends on `body` children order (grep `firstElementChild|body.children`: none). PASS.

### PAM Concurrency & Deadlines (here: bounded lifetime of a security-state overlay)
- Never hide the lock state indefinitely: `capTimer = setTimeout(teardown, 12000)` is the first statement of setup
  and is never cleared except by teardown. The frame step clamp (`MAX_STEP_S`) slows rather than extends: the cap
  still wins. `visibilitychange` hidden, `pagehide`, reduced-motion change, any exception → teardown. Tried: rAF
  never firing (cap), exception in `draw` (catch → teardown), exception in setup after append (catch → teardown
  removes canvas and listeners), press held forever after skip (cap; touch click suppressed by `touchstart`
  preventDefault, mouse click retargets to the common ancestor `body` because the canvas was the down target). PASS.
- No PAM, daemon or IPC code touched. PASS.

### Panic Safety & Fail-Closed
- Rust: one enum variant, one `match` arm, one route literal; no `unwrap`, indexing or panic. PASS.
- Skip gesture never reaches Lock/Unlock/passkey/confirm/tour: all nine input types are captured on `window`
  (first in the propagation path) with `stopImmediatePropagation` and `preventDefault` (except the Ctrl/Meta/Alt
  keydown default action, still stopped from the app). Enter activation (keydown) and Space activation (keyup) are
  both prevented; the click of a skipped press is swallowed and ends the overlay; `confirm()` can only open from an
  app handler, which never runs. The overlay never reads app state (no `#id` queries; class selectors for geometry
  only). Every failure ends in teardown (app visible), never in an action. Teardown steps each in their own `try`,
  idempotent through `done`. PASS.

### Test Integrity & Anti-Weakening
- See section 2. Targeted runs on this host: `soos-remote --test reveal_asset_tests` 3/3, `soos-invariants --lib`
  filtered on the five remote contract modules 57/57, `soos-test-fixtures --test readme_fixture_tests` 7/7. PASS.

### Memory, Bounds & Secrets
- No `fetch`, XHR, WebSocket, storage, `eval`, `Function`, `innerHTML`, `Date` in `reveal.js` (RBR-S6 passes,
  manual read confirms). Contours parsed once at setup; per-frame buffers preallocated (`trailPts`, `glintPath`,
  `fronts`). Backing store capped at DPR 2 and 2048² px. Per-frame work is fixed: 4 trails × 34 segments, plus a
  `querySelector`/`getBoundingClientRect`/`getComputedStyle` during the 1.15 s glint window (see MINOR). PASS.
- Accessibility: canvas `aria-hidden`, no text drawn, the app DOM (with its `aria-live` regions) is readable from the
  first frame; a lone click (assistive technology activation) skips. Reduced motion creates nothing and a switch to
  it tears down. PASS.
- README captures: `--force-prefers-reduced-motion` added to the shared Chrome flags → deterministic. PASS.

### Supply Chain & Automation
- No dependency or workflow change; `capture_readme_web.sh` gains one Chrome flag only. PASS.

### English-Only Policy
- All code, comments, docs and test titles in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/assets/reveal.js:822` — with every frame step clamped to 50 ms, the opaque cover
  (until reveal time 8.0 s) needs 160 frames; a phone averaging under about 13 fps never reaches the four-blade
  window before the 12 s hard cap, so it sees 12 s of splash and an abrupt cut. Bounded and documented, not a
  security defect; consider clamping only real stalls (e.g. steps above ~250 ms) in a follow-up.
- **[MINOR]** `crates/remote/assets/reveal.js:676-682` — `drawStartUp` runs `querySelector`, `getBoundingClientRect`
  and `getComputedStyle` every frame of the glint window right after `tiltBlocks` wrote transforms, forcing a style
  recalc per frame on phones. Bounded (~70 frames); caching the radius once would remove the computed-style read.
- **[SUGGESTION]** `crates/remote/assets/reveal.js:902-913` — a key held past the 12 s cap auto-repeats into the
  app after teardown (e.g. Enter on a tour button that `app.js` focused). Requires an intentional 12 s key hold;
  optionally keep swallowing `event.repeat` keydowns until the matching keyup.

## 5. Final Verdict

**VERDICT: APPROVED**
