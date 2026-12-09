# Walkthrough 294 — Start-up brand reveal (V17) in soos-gui and the `soos-brand-reveal` crate

- **Date**: 2026-12-09
- **Issue**: GitHub #709, PR 2 of 3 (GitHub-only feature issue, backlog section "Start-Up Brand Reveal", sub-issue
  #709.2 delivered; #709.3 is PR 3, #709.4 the owner device check) — **Branch**: `feat/gui-brand-reveal`
- **Matrix criteria**: BRV2, BRV3, BRV4, BRV5, BRV6, BRV7 (BRV8–BRV12 pending in PR 3 and the owner check)

PR 2 says `Refs #709`; the issue stays open until PR 3. The branch is not registered in `BRANCH_TO_ISSUE` of
`scripts/sync_issue.py` (no backlog id); `python3 scripts/sync_issue.py --check` passes.

## 1. Context & Objectives

PR 1 (walkthrough 293) recorded the owner's choice of the V17 "Pinwheel Exit" reveal, amended the Motion System ADR
and made `Docs/UI_MOTION.md` section 12 normative. PR 2 implements it in `soos-gui`: the reveal plays once per
launch, is skipped by a click, a tap or any key without that input reaching the app, never runs under reduced
motion, never shows a security state the app does not have (truth first), and leaves no repaint, texture or
transform behind once it is over.

## 2. Architect Design

`AI/architect_spec_brand_reveal.md` section 2 (revision 2) and 2.4 (N1–N8):

- New business crate `crates/brand-reveal` (package `soos-brand-reveal`, std only, no I/O, no clock,
  `#![forbid(unsafe_code)]`): the wall-clock timeline (`Reveal`, `RevealPhase`, `RevealFrame`, `frame_at`,
  `block_settle`, `depth_scale`, constants of 12.2 such as `REVEAL_TOTAL_S` 9.5, `INTRO_SPEED` 1.25,
  `MAX_STEP_S` 0.05), the V17 union contours and star blades with an SVG flattener, unroll fronts and laser
  trails, and the closed-form four-blade star rings (`blade_radius`, `ring_angles`, `star_ring`, `RING_LEN` 784).
  It is a separate crate because `soos-gui` is above the 20 000-line threshold.
- `crates/gui/src/reveal.rs`: `RevealDriver` (testable on a bare `egui::Context`), with `begin_frame(ctx, prefs,
  pending)` first in `SoosApp::ui()` and `paint(ctx, layout)` after `render_tour`.
- `MotionControl::apply` returns `(MotionPrefs, bool /* pending */)`; `widgets::toggle_switch` gains
  `reveal_knob: Option<f32>`; `header::daemon_panel_with_reveal` routes it while `daemon_panel` keeps its signature.
- Owner answers (2026-12-08): GUI step 12 is a uniform depth scale per block (Q1); GUI step 13 is the daemon switch
  and the glint round the main card of the opening tab, Refresh and the row sweep only on Profiles; brand marks
  scale uniformly with their block.

## 3. Plan Evaluation

`AI/plan_evaluator_report.md`: round 1 REVISION_REQUIRED with F1–F14 (BLOCKERs F1 geometry source and F3 skip and
event consumption; MAJORs F2 step 13 targets, F4 per-block layers, F5 cached textures, F6 star rays, F7 false
"off" switch state, F11 test seam; MINORs F8–F10, F12–F14). Round 2 APPROVED with refinements N1–N8 (workspace
dependency entry, masks rasterized once on the first running frame, glint target, `reveal_knob` callers, laser
widths and glow, clustered tip angles, `begin_frame`/`paint` order), folded into spec section 2.4.

## 4. Tester Contract

`AI/tester_contract_brand_reveal.md`, Red commits `9d62c14` (contract) and `c1f239b` (auditor tests T1–T8):

- `crates/brand-reveal/tests/timeline_tests.rs` (25 tests, BRV2 and the BRV3 allocation check): every step boundary
  of 12.2 and mid-step values from the prototype formulas, finiteness for any elapsed time, `advance` clamping,
  `skip`/`cancel` final, no allocation per frame.
- `crates/brand-reveal/tests/geometry_tests.rs` (17 tests, BRV3): contour starts, closure, half-turns, lengths and
  winding, flattening, unroll and trails, blade radius and rings, degenerate inputs (T6), no allocation.
- `crates/gui/tests/reveal_tests.rs` (23 tests, BRV2 GUI parts, BRV3 union-mask IoU, BRV4, BRV5, BRV6, T1–T5, T7,
  T8).
- `tests/invariants/src/brand_reveal_crate_contract.rs` (6 tests, BRV7).

Every new test failed on an assertion against the stubs; a throw-away reference implementation passed all of them
(10/10 GUI runs) and was removed. Recorded deviations from the auditor's literal T semantics (egui 0.35 facts):
T3(c) uses `max_texture_side = 1024` (egui panics below it), T2(c) allows `100 ms − predicted_dt` and exempts the
first minimised pass. No existing test was modified.

## 5. Auditor Constraints

`AI/auditor_constraints_brand_reveal.md` C1–C20, cleared once T1–T8 were committed Red:

- C1 no panic paths: no `unwrap`/`expect`/indexing; casts finite-checked and clamped (clippy clean).
- C2/C3 step 12: `transform_block` applies `transform_range` only for an in-range, same-layer range and a finite
  transform with scale in `[depth_scale(0), 1]`; ranges are recorded and transformed only while `Running` (T7).
- C4/C5 the overlay always ends: `REVEAL_HARD_CAP_S` 12 s of visible time, frame dt `stable_dt` → `predicted_dt`
  → 1/60 (T2).
- C6/C7 skip hold bounded by release, pointer gone, focus lost or `SKIP_HOLD_MAX_S` 1 s; stripped set includes
  paste, copy, cut and IME (T1, BRV5).
- C8 masks clamped to `[8, min(2048, max_texture_side)]` px (T3); C9 every overlay vertex finite (T4); C10 crate
  functions total (T6); C11 masks freed on every end path (T5).
- C12 truth-first switch: `reveal_knob` sanitised, never a knob on the wrong side (T8); C13 `daemon_panel` and
  `DaemonSwitch` unchanged, no existing test edited; C14 the app is built underneath every frame.
- C15 README captures byte-identical (the reveal cancels before the first paint); C16 no per-frame log, no
  read-back of shapes; C17 repaint only while not `Finished`, 100 ms while minimised; C18 per-frame allocation
  bounded; C19 splash `#0047BB` (light-only GUI); C20 crate rules (BRV7, `cargo deny`).

## 6. Implementation

- `8dda576` `crates/brand-reveal/src/{lib,timeline,geometry,star}.rs`: the pure timeline and geometry; every
  per-frame function total and allocation-free.
- `3d611a4` `crates/gui/src/reveal.rs` (`RevealDriver`, `block_transform`, `transform_block`, mask rasterization,
  overlay painting on `Order::Tooltip`), `crates/gui/src/app.rs` (driver call order, step 12 block recording:
  header wordmark, tab band, band before the daemon panel, daemon panel, video panel or status card, right column,
  and the whole content area on the other tabs), `crates/gui/src/motion.rs` (pending flag),
  `crates/gui/src/widgets.rs` (`reveal_knob`), `crates/gui/src/header.rs` (`daemon_panel_with_reveal`),
  `crates/gui/src/app/capture.rs`, `crates/gui/src/onboarding_view.rs`.
- `02b9c02` crate registration: `Cargo.toml` members and `[workspace.dependencies]`, `Docs/BRAND_REVEAL_CRATE.md`,
  `Docs/README.md`, the workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md`, the dev-workflow project facts.
- Documented deviations: the timeline computes the step 13 Refresh turn and row sweep, but `soos-gui` does not wire
  them because production always opens on Live Model Diagnostic (owner answer of 2026-12-08); step 12 scales the
  recorded blocks listed above and nothing else.
- This traceability commit: matrix BRV2–BRV7 verified, backlog #709.2 ticked, `Docs/GUI_APPLICATION.md` 5.5
  rewritten for the implemented reveal, `Docs/UI_MOTION.md` 12.1 budget states the GUI pause and 12 s cap,
  `Docs/BRAND_REVEAL_CRATE.md` completed (view-box and ring constants, Refresh and sweep not used by the GUI).

## 7. Candid Review

The independent pre-push review is recorded in `AI/candid_review_report.md`, bound to the final diff fingerprint
of this branch.

## 8. Verification Results

On the NixOS host (`nix develop`, toolchain 1.95, shared `CARGO_TARGET_DIR`; CI is authoritative):

- `cargo test --locked -p soos-brand-reveal --all-features`: 42/42 (25 timeline, 17 geometry).
- `cargo test --locked -p soos-gui --no-default-features --features system-onnxruntime`: 40 test binaries green,
  including `reveal_tests` 23/23, `motion_tests` 33, `motion_flicker_tests` 9, `responsiveness_tests` 11,
  `brand_layout_tests` 9, `theme_tests` 15.
- `cargo test --locked -p soos-gui --no-default-features --features system-onnxruntime,readme-capture --test
  readme_snapshots`: 9/9, the committed `Docs/assets/screenshots/gui-*.png` byte-identical.
- `cargo test --locked -p soos-invariants --all-features`: BRV1 and BRV7 green; the host-only failures are
  identical to `main` per the differential run of `Docs/NIXOS.md`; `matrix_citations` green with the BRV2–BRV7
  citations.
- `cargo fmt --all -- --check` and `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`
  (host features): clean.
- `./scripts/candid_review.sh` and `python3 scripts/sync_issue.py --check`: pass.

## 9. Known Limitations / Follow-ups

- BRV12: the owner checks the reveal on the desktop (GNOME Wayland and X11), light theme, after PR 3; the GUI step 12
  visual result on the real tabs and the glint following a moving target are part of that check.
- PR 3 (#709.3): the web app reveal `reveal.js` and the recorded contract migrations (BRV8–BRV11).
- The `cargo build --timings` critical path before and after the new crate was not measured locally (memory-bound
  host); CI timings are the reference.
- The Refresh turn and row sweep are computed but unused by `soos-gui` while it opens on Live Model Diagnostic.
