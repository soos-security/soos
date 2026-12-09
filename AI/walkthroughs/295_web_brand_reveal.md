# Walkthrough 295 — Start-up brand reveal (V17) in the soos-remote web app

- **Date**: 2026-12-09
- **Issue**: GitHub #709, PR 3 of 3 (GitHub-only feature issue, backlog section "Start-Up Brand Reveal", sub-issue
  #709.3 delivered; #709.4 is the owner device check) — **Branch**: `feat/remote-brand-reveal`
- **Matrix criteria**: BRV8, BRV9, BRV10, BRV11 (BRV12 pending: owner device check); RMO12, RXB8 and RAC8 reworded
  for the twelve-file asset set

PR 3 says `Refs #709`; the issue stays open until the owner device check. The branch is not registered in
`BRANCH_TO_ISSUE` of `scripts/sync_issue.py` (no backlog id); `python3 scripts/sync_issue.py --check` passes.

## 1. Context & Objectives

Owner decision 4 of #709 (ADR 2026-12-07 "Start-Up Brand Reveal (V17 "Pinwheel Exit") in soos-gui and the
soos-remote Web App", `Docs/UI_MOTION.md` section 12): the web app plays a copy of the V17 sequence on every load —
the same timeline, colours, laser trails, sheens, CRT switch-off, unfolding star window, 3D settle of the cards
and centre glow — skippable with a tap or a key, never under `prefers-reduced-motion`, and never hiding or
implying the lock state (truth first). Owner answer Q2 sets step 13 on the web: a laser glint round the status
tile and a light sweep across the state line. The CSP stays unchanged; the existing contracts that pin the asset
set are migrated in recorded steps.

## 2. Architect Design

`AI/architect_spec_brand_reveal.md` section 3 (revision 2):

- One new asset `crates/remote/assets/reveal.js` (`AssetId::RevealJs`, `GET /reveal.js`, `text/javascript`,
  public, shared `Cache-Control: no-store`), loaded as a classic script, first child of `<body>`, before `app.js`.
- One `<canvas class="brand-reveal" aria-hidden="true">` fixed over the viewport, styled through CSSOM writes only;
  `Path2D` from the union contours of `crates/brand-reveal`; DPR capped at 2 and the backing store at about 4 MP.
- Input (3.2): window capture listeners for nine events; the first press, tap, key (not a bare modifier) or wheel
  skips, the rest of the gesture is swallowed until its click or 600 ms after its release.
- Step 12 (3.3): the N1 block list snapshotted at 6.85 s tilts about the viewport centre and comes forward; every
  inline style is restored.
- Lifetime (3.4): feature detection and reduced motion before any effect, `try` around setup and each frame, a
  12 s `setTimeout` hard cap, skip on page hide, `pagehide` and a switch to reduced motion, full teardown.
- Determinism (3.6): Playwright runs under `reducedMotion: "reduce"` except `motion.spec.mjs` and
  `reveal.spec.mjs`; the README web captures pass `--force-prefers-reduced-motion`.
- Constants copied verbatim from `crates/brand-reveal` and `crates/gui/src/reveal.rs` (`REVEAL_HARD_CAP_S`).

## 3. Plan Evaluation

`AI/plan_evaluator_report.md`: round 1 `REVISION_REQUIRED` with eight major findings (F1 load order, F2 gesture
leak, F3 SVG cannot copy V17, F4 step 12 under-specified, F5 no fail-safe, F6 incomplete migration list, F7 no
deterministic bench and captures, F8 tests blind to a non-V17 reveal) and five minor ones (F9–F13). Round 2
`APPROVED`: F1–F13 closed, with binding notes N1 (shared vanishing point and exact block list), N2 (non-passive
listeners), N3 (end of the swallow phase), N4 (lifetime edges: hidden page at start, `MAX_STEP_S` clamp, no
`pageshow` replay), N5 (documentation rows saying "eleven"), N6 (bench and capture pins) and N7 (normalised
verbatim parity check).

## 4. Tester Contract

`AI/tester_contract_brand_reveal_web.md` (Red commit `4e01b00`):

- `tests/invariants/src/remote_brand_reveal_contract.rs` RBR-S1 to RBR-S10 (served and embedded; verbatim contours
  and constants; classic IIFE with early returns and `try`; one `aria-hidden` canvas; bans; capture listeners;
  hard cap, step clamp and teardown; step 12 blocks and step 13 live rectangles; README captures forced to reduced
  motion) → BRV8–BRV11.
- `crates/remote/tests/reveal_asset_tests.rs` (3 tests) → BRV8: route and asset table, public `no-store` serving
  with the unchanged CSP on tailnet and anonymous Funnel, script order in the served `index.html`.
- `tests/browser/specs/reveal.spec.mjs` → BRV9–BRV11 on Chromium, Firefox and WebKit (overlay present at 1 s and
  gone within 12 s, true state under the cover, click and tap on Lock now send no lock, Escape keeps the tour,
  modifier rules, hidden page, reduced motion, no `Path2D`, frame exception, stalled loop, no inline style left,
  no console error).
- Recorded migrations (each keeps its original checks): RMO-S12, RMC-S49, RMC-S54, RXB-S8, RAC8
  (`readme_fixture_tests::test_rac_web_routes_serve_only_allow_listed_assets`) and RPW-S3, plus
  `reducedMotion: "reduce"` in `tests/browser/playwright.config.mjs`.
- Red evidence: the ten RBR tests and the three asset tests fail on the missing file and route; the migrations
  fail with the messages listed in the contract (for example RMC-S49 `exactly two <script> tags`).

## 5. Auditor Constraints

`AI/auditor_constraints_brand_reveal_web.md` (commit `6aeb8ae`, CLEARED): W1–W23 and the extra tests WT1–WT10
plus RBR-S11. Key constraints and how they are met:

- W1–W4, W19: one asset arm, one route line, unchanged headers and CSP, one script tag → RBR-S1, the three asset
  tests, RMC-S49.
- W5–W7, W13: CSP-clean script with no network, storage, `Date`, id or app-state access; early returns before any
  DOM effect; setup inside one `try` → RBR-S4, RBR-S6, WT8.
- W8–W12: the lock state is never masked for long (frame `try`, 12 s cap armed at setup and cleared only by the
  final teardown, page hide and reduce change); a skip never reaches the app; a lone `click` also skips (WT1);
  the swallow ends per N3 (WT2); one idempotent teardown (WT7, WT9) → RBR-S7, RBR-S8.
- W14, W15, W17, W18: bfcache-safe, never focusable, never makes the app inert, no `pointer-events` write, no text
  drawn → RBR-S11, WT4.
- W16: contour paths built once (WT10); W20: README capture flag (RBR-S10); W21: documentation rows of N5;
  W22: no test of `4e01b00` or `6aeb8ae` modified; W23: full gate.

## 6. Implementation

- `crates/remote/assets/reveal.js` (new): the canvas copy of V17 with the contours and constants of
  `crates/brand-reveal`; `crates/remote/src/assets.rs` (`AssetId::RevealJs`), `crates/remote/src/routes.rs`
  (`/reveal.js`), `crates/remote/assets/index.html` (script tag), `scripts/capture_readme_web.sh`
  (`--force-prefers-reduced-motion`). The fixture server list `ASSET_NAMES` of `tests/fixtures/mod.rs` gained
  `reveal.js` in the Red commit `4e01b00` with the RAC8 migration.
- Documentation: `Docs/REMOTE_COMPANION.md` (reveal section, route table, cross-browser asset count),
  `Docs/UI_MOTION.md` section 12.1 (no back-forward cache replay), `Docs/README_ASSETS.md` (capture flag),
  `AI/ARCHITECTURE.md` (twelve embedded assets).
- Recorded deviations from the letter of spec section 3.1, within owner decision 4 (documented in
  `Docs/REMOTE_COMPANION.md`): the V17 prototype draw order; the star window cut with `Path2D` and
  `destination-out` instead of the polar ring maths; `performance.now()` with each frame step clamped by
  `MAX_STEP_S`; the step-13 colour rule (additive laser tint in the dark theme, brand blue `source-over` in the
  light theme).

## 7. Candid Review

The independent pre-push review is recorded in `AI/candid_review_report.md`, bound to the final diff fingerprint
of this branch.

## 8. Verification Results

On the NixOS host (`nix develop`, toolchain 1.95, shared `CARGO_TARGET_DIR`; CI is authoritative):

- `cargo test --locked -p soos-invariants --lib` with the filters `remote_`, `brand_reveal`, `ui_motion`, `matrix`
  and `readme`: green except the NixOS-only host failures, identical to `main` (85, differential run per
  `Docs/NIXOS.md`); `remote_brand_reveal` 11/11, `matrix_citations` 10/10, `walkthrough` and `sync_issue` green.
- `cargo test --locked -p soos-remote --all-features --all-targets`: green, including `reveal_asset_tests` 3/3.
- `cargo test --locked -p soos-test-fixtures --test readme_fixture_tests`: 7/7.
- `cargo fmt --all -- --check` and `cargo clippy` with `-D warnings`: clean.
- Playwright bench in the pinned container: 135/135 on chromium, firefox and webkit.
- README capture flag verified by a probe on the capture host; the committed web PNGs are unchanged.
- `./scripts/candid_review.sh` and `python3 scripts/sync_issue.py --check`: pass.

## 9. Known Limitations / Follow-ups

- BRV12 (#709.4): the owner checks the reveal on the GNOME desktop and on a phone, light and dark, in iOS Safari,
  including the skip and reduced motion.
- Two non-blocking suggestions from the PR 2 candid review for `soos-gui` stay open: cancel a running GUI reveal
  when the preference switches to reduced motion mid-run (the web reveal already does), and add `Event::Zoom`
  (Ctrl+wheel) to the stripped event set (cosmetic).
- Accepted rare risks of the auditor: a press held past the 12 s cap and released after teardown has lost its
  down target (the canvas), so no control receives the click; an exception tears the overlay down mid-gesture,
  so a follow-up click could reach the app (bug path only, same bounds; Lock now is the safe direction and
  Unlock needs a passkey ceremony).
- `a stalled frame loop is ended by the hard cap` is effective on Firefox and WebKit only (on Chromium the page
  clock replaces the stubbed `requestAnimationFrame`); `a press held after the skip is ended by the hard cap`
  covers the cap on every engine.
