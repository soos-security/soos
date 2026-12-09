# Plan Evaluation Report

- **Date**: 2026-12-08
- **Issue**: GitHub #709 — Start-Up Brand Reveal (V17), PR 2 `soos-gui` (backlog item #709.2, matrix BRV2–BRV7)
- **Branch**: `feat/gui-brand-reveal`
- **Base commit**: `29de7cc`
- **Round**: 2 (re-evaluation of `AI/architect_spec_brand_reveal.md` section 2 "revision 2", section 5 owner answers
  of 2026-12-08, and `Docs/UI_MOTION.md` 12.2 rows 12 and 13 as amended in the working tree)
- **Sources checked**: `crates/gui/src/{app.rs,motion.rs,brand.rs,widgets.rs,header.rs,onboarding_view.rs,main.rs,
  app/capture.rs}`, `crates/gui/tests`, `tests/invariants/src/{brand_reveal_spec_contract.rs,gui_motion_contract.rs,
  lib.rs}`, `Cargo.toml`, `deny.toml`, egui/epaint 0.35.0 sources, V17 JavaScript of
  `Docs/prototypes/brand_reveal_prototype.html`.

## 0. Round 1 findings and their resolution

| Round 1 | Severity | Resolution in revision 2 | Status |
|---|---|---|---|
| F1 geometry source | BLOCKER | §2.1: `soos-brand-reveal` owns the V17 union contours (`OUTER_L`, `HOLE_L`, half-turns) and the two centre-started star paths copied from the prototype; fronts, unroll and trail rules stated; IoU ≥ 0.99 test against `WORDMARK`. Verified: `OUTER_L` starts at `(876, 109.5)`; `OUTER_L` and `HOLE_L` have opposite windings (signed areas +175 252 / −51 614), so the nonzero `brand::rasterize` (`brand.rs:310`) fills the hole correctly when both are one shape | Resolved |
| F2 step 13 targets | MAJOR | Owner answer of 2026-12-08: switch + glint round the main card of the opening tab; Refresh/sweep only on Profiles. `Docs/UI_MOTION.md` 12.2 row 13 amended | Resolved (N3 minor) |
| F3 skip / event consumption / tour modal | BLOCKER | §2.2: interactable `Area` on `Order::Tooltip` covering the screen, kept until the skip press is released, plus `ctx.input_mut` stripping at the top of `ui()`. Verified against egui (section 2) | Resolved |
| F4 per-block layers | MAJOR | §2.2: `transform_range` on recorded shape ranges, uniform `depth_scale` about the window centre, nothing when `Finished`; brand marks scale uniformly (owner answer, row 12 amended) | Resolved |
| F5 cached textures | MAJOR | §2.2: two white masks built once, vertex-tinted; sizes from mesh positions; −20° slanted sheens; freed at the end | Resolved (N2 minor) |
| F6 star rays | MAJOR | §2.1: rings in the star's turning frame, 720 + 4 × 16 tip angles, tips exact, `a² − 1` clamped | Resolved (N7 minor) |
| F7 false "off" state | MAJOR | §2.2: undetermined (no knob) until 7.85 s, then eases to the real state via `toggle_switch(..., reveal_knob: Option<f32>)`; row 13 amended ("never off when it is active") | Resolved (N4 minor) |
| F8 pending window | MINOR | Static splash while pending (≤ 200 ms), then `start()`/`cancel()` | Resolved |
| F9 pending API | MINOR | `MotionControl::apply` returns `(MotionPrefs, bool)` | Resolved |
| F10 idle/resources | MINOR | Repaint only while not `Finished`; textures freed; `advance(0.0)` while minimised/hidden | Resolved |
| F11 test seam | MAJOR | `crates/gui/src/reveal.rs` `RevealDriver`, tested on a bare `egui::Context` with synthetic input | Resolved (N8 minor) |
| F12 boundary-only tests | MINOR | Mid-step values from the prototype formulas required | Resolved |
| F13 constants | MINOR | Layout fractions, trail samples/steps, CRT curves, centre glow, `d` normalisation (680/1120) stated | Mostly resolved (N5) |
| F14 registration | MINOR | Members, `[workspace.dependencies]`, forbid list, docs index, trees, project-facts, `--timings` | Mostly resolved (N1) |

## 1. Coverage Matrix

| Acceptance line / TDD test | Spec element | Status |
|---|---|---|
| BRV2 timeline constants and 12.2 step boundaries | §2.1 constants, `Reveal::frame`, `block_settle`, `depth_scale`; `timeline_tests.rs` boundaries + mid-step goldens | Mapped |
| BRV3 blade radius, unfold, window/rim rings, no per-frame allocation | §2.1 "Star window"; `geometry_tests.rs` | Mapped |
| BRV4 start only after the preference resolves; never when reduced | §2.2 pending preference; `reveal_tests.rs` static cover while pending, never started when reduced, started on full motion | Mapped |
| BRV5 skip on click or key, event consumed | §2.2 input; `reveal_tests.rs` Button and Modal not reached by click or key | Mapped |
| BRV6 no repaint after the end; existing motion tests unmodified | §2.2 budget; `reveal_tests.rs` no repaint after `Finished`; §2.3 list of unmodified suites | Mapped |
| BRV7 crate rules | §2.1 registration list | Mapped (N1) |
| 12.1 truth first | §2.2 step 13 undetermined → real switch; nothing recorded/transformed when `Finished` | Mapped |
| 12.2 row 12 (affine depth, uniform brand-mark scale) | §2.2 step 12 | Mapped |
| 12.2 row 13 (switch + glint on Live Model Diagnostic) | §2.2 step 13 | Mapped (N3) |
| 12.3 union contours, no inner seam, logo 60 % of the shorter side | §2.1 geometry, `LOGO_SIDE_FRACTION`, `WORDMARK_WIDTH_FRACTION` | Mapped |
| README captures unchanged | `app/capture.rs:359` `MotionControl::fixed(REDUCED)` → driver `cancel()` on frame 1, no cover, no transform | Mapped |
| `brand_reveal_spec_contract` needles (`| BRV1 |`…`| BRV12 |`, `soos-brand-reveal`, `reveal.js`, `#![forbid(unsafe_code)]`, `Q1`, `Q2`; section 12 needles incl. `| 13 |`, `1500 px`) | spec §4/§5, `UI_MOTION.md` §12 | Present after the revision |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `ctx.graphics_mut(...).transform_range` on recorded ranges | egui `context.rs:973` `graphics_mut`, `:979` `graphics`; `layers.rs:121` `next_idx`, `:178` `transform_range(start, end, TSTransform)` (also transforms clip rects), `:197` `entry`, `:204` `get` | Exists with that shape; egui's own `Ui::with_visual_transform` (`ui.rs:2745-2763`) is exactly this pattern | Yes |
| Shapes survive the transform | epaint `shape.rs:443` `Shape::transform` (rect, path, mesh, text via `TextShape::transform`) | Uniform `TSTransform` scales positions, widths and galleys; textured rects (video, brand marks) scale without re-rasterizing | Yes |
| Hit testing resolved before `ui()` | egui `context.rs:469-492` `begin_pass` → `hit_test` on `prev_pass.widgets` → `interaction::interact` | Clicks are attributed from the previous frame's widget rects; event stripping alone cannot stop a click, the overlay must exist in the previous frame | Spec covers both (overlay from `Waiting`, kept until release) |
| `Order::Tooltip` area holds the pointer | egui `layers.rs:41` `allow_interaction` true for Tooltip; `hit_test.rs:117-123` stops at the first layer covering the search area; `:142-152` hides widgets fully contained by a widget on another layer; `memory/mod.rs:925` Tooltip ≥ Foreground modal | Overlay wins over every app widget and over the tour backdrop, including at the window edge | Yes |
| Key stripping stops the modal and widgets | egui `modal.rs:155-162` Escape via `consume_key` (events), backdrop via `clicked()`; `input_state/mod.rs:750` `num_presses` counts `events`; `context.rs:937` `input_mut` | Stripping `Event::Key`/`Text` in `ui()` hides them from `Modal::should_close` and focused widgets | Yes |
| GUI widgets read raw pointer state | `grep primary_clicked/any_click/key_pressed crates/gui/src` | Only `widgets.rs:920` `is_pointer_button_down_on` (response-based) | No bypass |
| `toggle_switch` location and callers | `widgets.rs:992` `(ui, rect, id, position: Option<bool>, interactive)`; callers `header.rs:429`, `onboarding_view.rs:275`; no test caller | Two callers to update | See N4 |
| `MotionControl::apply` callers | `app.rs:2191` `self.motion.apply(&ctx);`, `motion_tests.rs:1324` `answered.apply(&ctx);` | Both statements; a tuple return compiles unchanged (no `#[must_use]`) | Yes |
| Pending flag | `motion.rs:796` `current()` returns `(prefs, pending)` | Available to `apply` | Yes |
| Launch tab and main card | `app.rs:220` `LiveInspection`; `app.rs:2236-2249` video panel / "Camera unavailable" card / `render_status_banner` | Three states, spec names two | See N3 |
| Block settle timing | prototype `:928-930` `d = hypot(ox,oy)/680`, `k = 1 − outCubic(seg(u,.45,1.55+.55d))`, `translateZ(−90k)` | Start 6.4 + 0.45 = 6.85, end 7.95 + 0.55·d, scale 1500/(1500 + 90k), 680/1120 = 0.607 | Yes |
| Blade radius | prototype star path `M148 148V0C148 81.7381 214.262 148 296 148Z` (quarter circle centred on the square corner) | `r = R(a − √(a² − 1))`, `a = cos θ + |sin θ|` in the blade quadrant (= `cos θ − sin θ` for θ ∈ [−π/2, 0], y down) | Yes |
| CRT curves, centre glow | prototype `:731-732`, `:883-893` | As cited; the glow radius is `26·dot` and blends with `lighter` | See N5 |
| Trail | prototype `:575-587` | 34 samples, step 5.5 / 0.8, glow 7 px at 0.16·fade, core 1.6 px at 0.9·fade^1.5 | Core only in spec (N5) |
| Workspace dependency style | `Cargo.toml:117-122` | Every internal entry carries `version = "0.1.0"`; `deny.toml:64` `wildcards = "deny"` | Spec entry lacks version (N1) |
| No invariant forbids reveal code in the GUI | `gui_motion_contract.rs` (portal/zbus/tokio only); no needle on `request_repaint`, `toggle_switch` or row 12/13 wording | — | Yes |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Scenario: the daemon is `Active` and the window opens at 6.85 s. Revision 2 draws no knob until 7.85 s, then eases
  to the real side; an `Unknown` state stays knobless. No false state is shown. **PASS.**
- Scenario: first launch, tour modal open, the user clicks the backdrop or presses Escape during the reveal. The
  Tooltip overlay was registered in the previous frame, so `hit_test` attributes the press and the release to it
  (the modal backdrop is a contained widget on a lower layer and is discarded); the Escape `Event::Key` is stripped
  before `render_tour` calls `should_close()`. The tour stays open and unseen. **PASS.**
- Residual: `Memory::begin_pass` handles Tab focus moves before `ui()`, so a Tab during the reveal can move keyboard
  focus underneath; it also skips the reveal and changes no state. Accepted, no finding.

### Pillar 2 — PAM deadline & concurrency
- Not touched: no change to `crates/pam`, the daemon or IPC; the new crate is std-only. **PASS.**

### Pillar 3 — Panic safety & fail-closed
- Scenario: `elapsed` NaN/±inf or `dt` negative → non-finite rects. `advance` clamps, `frame()` is tested finite for
  NaN/±inf; `a² − 1` is clamped. Scenario: a reversed recorded range would make `transform_range` slice
  `start..end` and panic; ranges come from monotonic `next_idx()` reads on the same layer within one frame, so
  `end ≥ start` holds. **PASS.**

### Pillar 4 — Dependencies
- No external dependency. The `[workspace.dependencies]` entry as written (path only) is a wildcard under
  `deny.toml` `wildcards = "deny"`. **FINDING N1 (MINOR).**

### Pillar 5 — Data confidentiality
- Step 12 transforms the shape range that contains the live video texture, but only scales it; nothing is read,
  copied or logged. **PASS.**

### Pillar 6 — Test integrity
- Scenario: a wrong easing in `block_settle` → caught by the mid-step goldens. Scenario: the hole contour winding is
  flipped by a port error → caught by the IoU ≥ 0.99 test. Scenario: the overlay is shown only from `Running` (not
  `Waiting`) → a click on the first running frame reaches a button; caught only if a test presses on that frame
  (N8).
- No existing test changes: `motion_tests.rs:1324` compiles with the tuple return; no test calls `toggle_switch`.

## 4. Findings

1. **[MINOR] N1 — `[workspace.dependencies]` entry without a version.** §2.1 gives
   `soos-brand-reveal = { path = "crates/brand-reveal" }`; every internal entry (`Cargo.toml:117-122`) carries
   `version = "0.1.0"` and `deny.toml:64` denies wildcards. Use `{ path = "crates/brand-reveal", version = "0.1.0" }`
   plus `license.workspace = true` / `publish.workspace = true` in the crate manifest.
2. **[MINOR] N2 — "Built once at the final logo size" needs a reference and a resize rule.** Tiling and GNOME
   window managers often resize the window during the first frames. State that the masks are built on the first
   `Running` frame from that frame's content rect and only mesh-scaled afterwards (no rebuild on resize), and add
   round 1's check "no texture upload after the first `Running` frame" to `reveal_tests.rs`.
3. **[MINOR] N3 — Third launch state for the glint.** With no frame and no camera notice the launch tab shows
   `render_status_banner` (`app.rs:2245-2248`); name it as the glint target, state that the target rect is recorded
   during that frame's render, and that a target change mid-glint (first frame arriving) makes the glint follow the
   current rect.
4. **[MINOR] N4 — `toggle_switch` callers.** Name both callers: `header.rs:429` passes the reveal value,
   `onboarding_view.rs:275` passes `None` (unchanged rendering). State that while `reveal_knob` is `Some` the knob
   position is the reveal value and the spring is kept on its target, so there is no jump at 8.20 s.
5. **[MINOR] N5 — Drawing details still loose.** Add the 7 px glow stroke at 0.16·fade under the 1.6 px core at
   0.9·fade^1.5 (prototype `:583-587`); the centre glow radius is `26·dot` (not a fixed 26 px) and uses additive
   blending (premultiplied colour with zero alpha in egui, or accept normal blending explicitly); "any key" means
   any `Event::Key` press (bare modifiers produce none and do not skip).
6. **[MINOR] N6 — ADR summary wording.** The 2026-12-07 ADR decision text still lists "Refresh turn, load sweep"
   among the start-up details; when PR 2 updates the docs, append the owner answer of 2026-12-08 (GUI: switch and
   glint on the opening tab) so ADR and 12.2 row 13 agree.
7. **[MINOR] N7 — Tip sample distribution.** Near a tip the edge follows `R(1 − √(2δ))`; state the distribution of
   the 16 extra angles (e.g. `δᵢ = 1° · (i/8)²` on each side) so the cusp is not cut by a visible chord.
8. **[MINOR] N8 — Driver API surface.** Name the driver calls (e.g. `begin_frame(ctx, prefs, pending)` = gate,
   overlay, skip detection and event stripping, called first in `ui()`; `paint(ctx)` after `render_tour`) and the
   block-recording helper, so `reveal_tests.rs` and `SoosApp::ui()` use one code path; include a press on the first
   `Running` frame and a press during `Waiting` in the skip tests.

## 5. Verdict

All round 1 BLOCKER and MAJOR findings (F1–F7, F11) are resolved concretely and verified against egui 0.35 and the
V17 prototype; the revision introduces no new blocker. The eight MINOR findings (N1–N8) should be folded into the
tester contract and the implementation; none requires another evaluation round.

VALIDATION_VERDICT: APPROVED
