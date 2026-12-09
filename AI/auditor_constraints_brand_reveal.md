# Audit Constraints — Issue #709 PR 2 (`soos-gui` start-up brand reveal, V17)

- **Phase**: 3 (auditor), branch `feat/gui-brand-reveal`, audited HEAD `9d62c14` (Red contract).
- **Inputs**: `AI/architect_spec_brand_reveal.md` section 2 (revision 2) and 2.4 (N1–N8);
  `AI/plan_evaluator_report.md` (APPROVED, round 2); `AI/tester_contract_brand_reveal.md`;
  `crates/brand-reveal/{src,tests}`, `crates/gui/tests/reveal_tests.rs`,
  `tests/invariants/src/brand_reveal_crate_contract.rs`; code about to change:
  `crates/gui/src/{app.rs,motion.rs,widgets.rs,header.rs,onboarding_view.rs,brand.rs,reveal.rs,main.rs,app/capture.rs}`;
  egui/epaint 0.35.0 sources (`layers.rs`, `input_state/mod.rs`, `data/input/viewport_info.rs`).
- **Scope of the threat model**: no PAM, daemon, IPC, camera or storage change. The binding invariants are
  "security truth first" (`Docs/UI_MOTION.md` 12.1), panic freedom of the GUI process, bounded memory, the idle
  budget (section 9) and the README capture determinism.

## Test integrity check of the Red commit

`git diff --numstat 29de7cc..9d62c14 -- '*test*' tests/`: 7 files, **0 deleted lines**. The only change to an
existing test file is additive (`tests/invariants/src/lib.rs`: `"brand-reveal"` appended to
`test_business_crates_forbid_unsafe_code` — strengthened — and the new module declaration). `motion_tests.rs`,
`motion_flicker_tests.rs`, `responsiveness_tests.rs`, `brand_layout_tests.rs`, `theme_tests.rs`,
`readme_snapshots.rs` and `brand_reveal_spec_contract.rs` are untouched. `MotionControl::apply` now returns a
tuple; its test caller `motion_tests.rs:1324` uses it as a statement and still compiles. **No weakening found.**

Red confirmed for `soos-brand-reveal` (`cargo test -p soos-brand-reveal`: geometry/timeline tests fail on their
assertions, crate builds). The GUI suite was not rebuilt by the auditor (the tester's evidence is accepted).

## Checklist results (greps on the affected files)

| # | Item | Result |
|---|---|---|
| 1 | Panic paths (`unwrap/expect/panic!/todo!/unimplemented!/unreachable!`) in `crates/brand-reveal/src`, `crates/gui/src/{reveal,widgets,header,motion,app}.rs` | 0 hits (stubs and current code clean) |
| 2 | `unsafe` | none; `#![forbid(unsafe_code)]` in `crates/brand-reveal/src/lib.rs:14` and `crates/gui/src/lib.rs:10` |
| 3 | Output isolation (`println!/eprintln!/dbg!`) | 0 hits |
| 4 | Bounded I/O / loops | no I/O in scope; unbounded-duration risks found in the driver design (C4, C5, C6) |
| 5 | Arithmetic and numerics | f32 everywhere; non-finite handling specified for the crate, missing for the GUI glue (C8, C9, C10) |
| 6 | Filesystem | not touched |
| 7 | Secrets and privacy | the step 12 transform touches the live video texture range (scale only); no logging specified (C16) |
| 8 | Fail-closed | not applicable (no PAM path); truth-first equivalents in C12–C14 |
| 9 | Supply chain | no external dependency; `Cargo.lock` adds only `soos-brand-reveal` (path, `version = "0.1.0"`, N1 satisfied) |
| 10 | CI/workflow | not touched |

## Audit Constraints — Issue #709 PR 2

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | **Zero panic paths.** No `unwrap`/`expect`/`panic!`/`unreachable!`; no direct indexing or slicing (`get`/`get_mut`/iterators/`zip`); integer arithmetic `checked_*`/`saturating_*` (workspace `indexing_slicing`, `arithmetic_side_effects` = errors under `-D warnings`). Every `as` cast from `f32` to `usize`/`u32` is preceded by a finite check and a clamp to the target range. | `crates/brand-reveal/src/*`, `crates/gui/src/reveal.rs`, the new code in `app.rs`, `widgets.rs`, `header.rs` | `cargo clippy --workspace --all-targets --all-features -- -D warnings`; grep checklist item 1 |
| C2 | **`transform_range` can never panic.** egui slices `self.0[start.0..end.0]` (`layers.rs:179`). Apply a block transform only when `start <= end <= list.next_idx()` read inside the same `graphics_mut` closure on the **same `LayerId`** the range was recorded on, and only when every component of the `TSTransform` is finite and the scale lies in `[depth_scale(0), 1]`; otherwise do nothing. | `reveal::transform_block` (new, T7) and its callers in `SoosApp::ui()` | T7; review |
| C3 | **Step 12 runs only while `Running`.** Shape ranges are neither recorded nor transformed in `Waiting` or `Finished` (README captures and every post-reveal frame untouched). Scale = `depth_scale(block_settle(t, d))`, `d = |block centre − window centre| / (BLOCK_DISTANCE_SCALE · window width)`, uniform about the window centre; a non-finite or non-positive window or block rect yields no transform. | `reveal::block_transform` (new, T7), `SoosApp::ui()` | T7; `readme_snapshots.rs` unmodified and green |
| C4 | **The overlay always ends — slow frames.** The 0.05 s `advance` clamp makes the reveal last `9.5 s × (frame time / 0.05)` on a slow renderer (190 frames: 47 s at 4 fps, longer under llvmpipe). Add a driver hard cap `REVEAL_HARD_CAP_S = 12.0` of **visible** wall-clock time (the unclamped frame `dt`, see C5, summed only while not paused); reaching it calls `skip()` (same end path as a skip: no overlay, textures freed, no repaint). | `RevealDriver::begin_frame` | T2(a) |
| C5 | **The overlay always ends — stalled clock.** Frame `dt` = `input.stable_dt` when finite and `> 0`, else `input.predicted_dt` when finite and `> 0`, else `1/60`; never NaN/negative into `Reveal::advance` or the hard-cap sum. (`stable_dt` is 0 when `RawInput.time` does not move.) | `RevealDriver::begin_frame` | T2(b) |
| C6 | **Skip-press hold is bounded.** After a pointer skip, only `PointerButton` events of that button are stripped, and only until the first of: its release, `Event::PointerGone`, `Event::WindowFocused(false)`, `!input.pointer.button_down(button)` on a later frame, or `SKIP_HOLD_MAX_S = 1.0` s. Key, text and other buttons are never stripped once `Finished`. A lost release can therefore never disable the pointer for the rest of the session. | `RevealDriver::begin_frame` | T1 |
| C7 | **Stripped event set.** While not `Finished` strip `Event::Key`, `Text`, `PointerButton`, `Paste`, `Copy`, `Cut`, `Ime` (a `Ctrl+V` must not paste into a field focused by a pre-reveal Tab, evaluator residual); keep `PointerMoved`, `PointerGone`, `WindowFocused`, `Screenshot`, `MouseWheel` (harmless, overlay holds hover). Skip triggers: `PointerButton { pressed: true }` (any button) and `Key { pressed: true }` (repeats included); bare modifier changes, releases and hover never skip. | `RevealDriver::begin_frame` | `reveal_tests.rs` BRV5 (existing); review for `Paste/Copy/Cut/Ime` |
| C8 | **Mask textures are bounded and never zero-sized.** Each mask side in physical pixels = `clamp(round(logo px), MASK_MIN_SIDE_PX = 8, min(MASK_MAX_SIDE_PX = 2048, input.max_texture_side))`, computed from a finite logo size (non-finite or `<= 0` → `MASK_MIN_SIDE_PX`). Prevents a wgpu zero-dimension texture panic on a 0/1 px first frame (tiling WMs) and a 240 MB allocation on an 8K × 3 ppp window. `wordmark_union_mask` is only called with clamped sizes. | `RevealDriver` mask creation (first `Running` frame, N2) | T3 |
| C9 | **Every overlay vertex is finite.** No division by a window dimension, contour length, glint perimeter or block distance without a `> 0`/finite guard; a non-finite `content_rect` skips painting for that frame (the cover of the previous frame is not required; the `Area` still holds the pointer). A degenerate glint target (zero size, NaN) draws no glint. | `RevealDriver::paint` | T4 |
| C10 | **Crate per-frame functions are total.** `unroll`, `trace_one_way`, `trail`, `point_at_length`, `star_ring`, `blade_radius` return finite values for `length <= 0`, NaN/±inf inputs and empty polylines (`rem_euclid(0.0)` is NaN); `trail` and `star_ring` never write past `out` and return `<= out.len()` for any `n`; `flatten` clamps `segments_per_cubic` to `[1, 256]` (bounded allocation). | `crates/brand-reveal/src/{geometry,star}.rs` | T6; existing geometry tests |
| C11 | **Textures are freed on every end path** (natural end, skip, hard cap, cancel after upload is impossible by construction) in the very pass that reaches `Finished`: the driver drops both `TextureHandle`s there; no texture is created in `Waiting`, after `Finished`, or on a resize (N2). | `RevealDriver::paint` / end path | `test_brv6_no_texture_upload_after_the_first_running_frame` (natural end); T5 (skip) |
| C12 | **Truth first — switch.** `toggle_switch(.., reveal_knob)`: `None` = unchanged rendering; `Some(k)` with `k` NaN or `<= 0` = no knob; `k` clamped to `[0, 1]`; a knob is drawn only for `position == Some(_)` and only on the side of `position` (strictly on that half of the track for every `k`); `position == None` never gains a knob; the spring target stays the real `position`. The header passes `RevealDriver::switch_knob()` (which is `None` once `Finished`); every other caller passes `None`. A daemon state change during the reveal is drawn on its new real side at once. | `widgets::toggle_switch`, `header.rs`, `app.rs::render_header` | `test_brv2_gui_toggle_switch_undetermined_then_real`, `test_brv2_gui_driver_switch_knob_follows_step_13`; T8 |
| C13 | **No existing call site or derive changes.** Keep `header::daemon_panel(ui, rect, &DaemonSwitch)` and `DaemonSwitch`'s fields/derives (`PartialEq, Eq`, used by `motion_tests.rs:920-1044`, `theme_tests.rs`); route the reveal knob through a new function (e.g. `daemon_panel_with_reveal(ui, rect, switch, reveal_knob)`) that `daemon_panel` delegates to with `None`. No existing test file is edited. | `header.rs` | `git diff 9d62c14.. -- crates/gui/tests tests/` shows only additions; full gate |
| C14 | **Truth first — overlay.** The app (state reads, banners, tour, header) is built every frame underneath exactly as without the reveal; the driver never skips, delays or reorders `handle_*_outcomes`, the camera poll or `render_tour`; `begin_frame` runs after `self.motion.apply(&ctx)` and before any other work in `SoosApp::ui()`; `paint` runs after `render_tour`. The overlay `Area` exists from the first `Waiting` frame and only while not `Finished`. | `app.rs::SoosApp::ui` | BRV5 tests (control clicks after the end); review |
| C15 | **README capture determinism.** `capture_app` builds `reveal: RevealDriver::new()`; with `MotionControl::fixed(REDUCED)` the driver `cancel()`s in `begin_frame` of the first pass, before any paint: no cover, no `Area`, no texture, no range recorded, no repaint. Committed `Docs/assets/screenshots/gui-*.png` stay byte-identical. | `app/capture.rs`, `RevealDriver::begin_frame` | `cargo test -p soos-gui --no-default-features --features system-onnxruntime,readme-capture --test readme_snapshots` green, no asset regenerated |
| C16 | **Privacy and logs.** The driver never reads back, copies or logs shape/texture content (the step 12 range contains the live video texture: transform only). No per-frame log; at most one `tracing::debug!` on the end path, with no word rejected by the invariant log-keyword audit (e.g. avoid "frame"). | `reveal.rs`, `app.rs` | invariants suite; grep `tracing::` in `reveal.rs` |
| C17 | **Repaint budget.** `request_repaint()` every pass while `Waiting` or `Running` and visible; while paused (`ViewportInfo::visible() == Some(false)`: minimised or occluded) `advance(0.0)`, no hard-cap accrual and `request_repaint_after(≥ 100 ms)` instead of continuous repaint; nothing at all once `Finished` (including the pass that finishes). | `RevealDriver::{begin_frame, paint}` | `test_brv6_repaint_while_running_and_never_after_finished`, `test_brv6_reveal_pauses_while_minimised`; T2(c) |
| C18 | **Per-frame allocation bounded.** Contours flattened once (driver construction or first `Running` frame) with a constant segment count; ring angles, ring points and trail samples in driver-owned fixed buffers (`[_; RING_LEN]`, `[_; TRAIL_SAMPLES + 1]`); the only per-frame allocations are the egui `Shape` vectors themselves, bounded by constants (contours × trails, `RING_LEN`), independent of elapsed time; no `format!`/`String` per pass. The pure crate stays allocation-free per frame (existing BRV3 counting-allocator tests). | `reveal.rs` | `test_brv3_*_do_not_allocate`; review |
| C19 | **Splash colour.** `soos-gui` is light-only (`theme.rs:313` `ThemePreference::Light`): the cover is `SPLASH_LIGHT` (`#0047BB`) regardless of `ctx.style().visuals.dark_mode` (the test context defaults to dark). | `reveal.rs` | `test_brv4_static_cover_while_pending` |
| C20 | **Crate rules.** `soos-brand-reveal`: std only, no I/O, no `std::time`/`Instant` (time comes from the caller), `#![forbid(unsafe_code)]`, `publish.workspace = true`, only `soos-gui` depends on it; `cargo deny --locked check` green. | `crates/brand-reveal`, `Cargo.toml` | `brand_reveal_crate_contract` (BRV7); `cargo deny` |

## Additional tests required (tester round; the developer must not start before they are committed Red)

The auditor skill does not authorize writing tests; the tester adds these to the named files with the exact
semantics below. Constants named here (`REVEAL_HARD_CAP_S`, `SKIP_HOLD_MAX_S`, `MASK_MIN_SIDE_PX`,
`MASK_MAX_SIDE_PX`) and the step 12 helpers are new public items of `crates/gui/src/reveal.rs` (stubbed by the
tester with wrong values). All GUI tests drive the existing `Harness` (add a variant whose frame `dt`, `time` and
`RawInput.max_texture_side` / `screen_rect` are parameters).

- **T1 — skip-press hold is bounded (C6)**, `reveal_tests.rs::test_brv5_skip_press_hold_is_bounded`.
  Each case: start the reveal, run 20 frames, press on the button centre (skip, `Finished`), **no release**, then:
  (a) one frame with `Event::PointerGone`; (b) one frame with `Event::WindowFocused(false)`; (c) frames with no
  events for `SKIP_HOLD_MAX_S + 0.1` s at 60 Hz, then a lone release (may or may not click: not asserted). In each
  case a following full click (move, press, release) on the button gives `clicks == 1`. Plus (d): during the hold
  (before any release), focus the button and send `Enter` press/release: `clicks == 1` (keys are not held).
  Also assert `SKIP_HOLD_MAX_S == 1.0`.
- **T2 — the overlay always ends (C4, C5, C17)**, `reveal_tests.rs::test_brv6_reveal_ends_on_slow_or_stalled_clocks`.
  (a) frames 0.25 s apart (`time` += 0.25, `predicted_dt` 0.25): `Finished` after at most
  `ceil(REVEAL_HARD_CAP_S / 0.25) + 2` = 50 frames and at least 40 frames (without the cap: 190); then no repaint
  request and no cover. Assert `REVEAL_HARD_CAP_S == 12.0`. (b) `RawInput.time = Some(1.0)` on every frame
  (stalled clock), `predicted_dt = 1/60`: `Finished` within 600 frames. (c) minimised for 120 frames at 60 Hz:
  every minimised frame's `repaint_delay >= 100 ms` and the reveal does not finish during them (no hard-cap
  accrual), then it resumes and finishes.
- **T3 — mask sizes are bounded (C8)**, `reveal_tests.rs::test_brv6_mask_textures_are_bounded_and_never_empty`.
  For each window, run until the first `Running` frame and through the whole reveal without panic: (a) 1 × 1;
  (b) 2 × 800; (c) 7680 × 4320 with `RawInput.max_texture_side = Some(512)`. Every `textures_delta.set` user image
  has both sides in `[MASK_MIN_SIDE_PX, 512]` for (c) and `>= MASK_MIN_SIDE_PX` for (a)/(b); exactly two masks are
  uploaded and freed at the end. Assert `MASK_MIN_SIDE_PX == 8`, `MASK_MAX_SIDE_PX == 2048`.
- **T4 — overlay output is finite (C9)**, `reveal_tests.rs::test_brv2_overlay_shapes_are_finite_for_any_layout`.
  Run full reveals with `RevealLayout { glint_target }` = `Some(Rect::from_min_size((300, 200), (500, 300)))`,
  `Some(Rect::from_min_size((300, 200), (0, 0)))`, `Some(Rect::from_min_max((NaN, 0), (100, NaN)))`, `None`, at
  window 1120 × 780 and 1 × 1: no panic, and every coordinate of every output shape (walk `Shape::Vec`; `Mesh`
  vertex positions, `Path` points, `LineSegment`, `Rect` rect, `Circle` centre/radius, `ClippedShape::clip_rect`)
  is finite.
- **T5 — a skip frees the masks (C11)**, `reveal_tests.rs::test_brv6_skip_frees_both_masks`. Start, record the two
  mask ids uploaded on the first `Running` frame, run to `t ≈ 3 s`, press `Key::A`: both ids appear in
  `textures_delta.free` of that frame or the next one, no user texture is uploaded afterwards (30 frames).
- **T6 — crate functions are total (C10)**, `crates/brand-reveal/tests/geometry_tests.rs::test_brv3_degenerate_inputs_stay_finite`.
  `unroll(0.0, 0.0, 0.0, 0.5)`, `unroll(NaN, 0, 100, 0.5)`, `unroll(400, NaN, 100, 0.5)`, `unroll(400, 0, 100, NaN)`,
  `trace_one_way(0.0, 0.5)`, `trace_one_way(NaN, 0.5)`: every `Front` field finite. `trail(&[], ..)`,
  `trail(square, NaN, ..)`, `trail(square, 150, -1, 12, step, 4, ..)` for `step` in `{0, NaN, inf}`,
  `trail(square, .., n = usize::MAX, out of len 3)` → returns `<= out.len()` and every written point finite.
  `star_ring(angles, NaN, inf, NaN, [0, 0], out)` → written points finite. `flatten(STAR_CONTOURS[0], 0)` equals
  `flatten(.., 1)`; `flatten(STAR_CONTOURS[0], usize::MAX).len() <= flatten(.., 256).len()`.
- **T7 — step 12 helpers (C2, C3)**, `reveal_tests.rs::test_brv2_step12_block_transform_and_guarded_range`.
  API: `pub fn block_transform(phase: RevealPhase, frame: &RevealFrame, window: Rect, block: Rect) -> Option<emath::TSTransform>`
  and `pub fn transform_block(ctx: &egui::Context, layer: egui::LayerId, start: egui::layers::ShapeIdx, end: egui::layers::ShapeIdx, transform: emath::TSTransform)`.
  Assertions: `None` for `Waiting` and `Finished` at any `t`; `Running` at `frame_at(7.4)`, window `(0,0)-(1120,780)`:
  a block centred on the window centre gets scale `depth_scale(block_settle(7.4, 0.0))` and maps the window centre
  to itself (1e-4); a block centred 340 px right of the centre gets `depth_scale(block_settle(7.4, 340 / (0.607 · 1120)))`;
  at `frame_at(9.5)` scale is 1; NaN/zero-width window or NaN block → `None`. `transform_block` on a layer holding
  3 shapes: `(start 2, end 1)`, `(start 0, end 99)` and a NaN-scale transform leave the shapes unchanged without
  panic; `(0, 3)` with a valid transform scales all three.
- **T8 — reveal knob sanitised (C12)**, `reveal_tests.rs::test_brv2_gui_toggle_switch_reveal_knob_is_sanitised`.
  With the existing `knobs()` helper: `Some(f32::NAN)` and `Some(-1.0)` → no knob for `Some(true)` and
  `Some(false)`; `Some(5.0)` → exactly one knob at the normal position (< 0.5 px) for both states;
  `Some(f32::INFINITY)` → same as `Some(1.0)`.

Recommended, not required (cosmetic, owner check BRV12): the N3 glint follows a moving `glint_target` (a shape
within 2 px of the new rect's perimeter during 8.15–9.30 s after the rect moves); the GUI step 12 visual
correctness on the real tabs (covered by C3 plus the owner check).

## Pre-existing violations found (not introduced by this change)

None in the audited files (checklist items 1–3 clean on `app.rs`, `motion.rs`, `widgets.rs`, `header.rs`,
`reveal.rs`, `crates/brand-reveal/src`).

## Commands for the developer (NixOS host)

```
nix develop -c env CARGO_TARGET_DIR=/home/belzebuth/Documents/soos/target cargo test --locked -p soos-brand-reveal --all-features
nix develop -c env CARGO_TARGET_DIR=/home/belzebuth/Documents/soos/target cargo test --locked -p soos-gui --no-default-features --features system-onnxruntime --test reveal_tests
nix develop -c env CARGO_TARGET_DIR=/home/belzebuth/Documents/soos/target cargo test --locked -p soos-gui --no-default-features --features system-onnxruntime,readme-capture --test readme_snapshots
nix develop -c env CARGO_TARGET_DIR=/home/belzebuth/Documents/soos/target cargo test --locked -p soos-invariants --all-features brand_reveal
```

### Clearance: BLOCKED: C4, C5, C6, C8, C9, C10, C11, C12 (skip path), C2/C3 (Running path) — missing tests T1–T8

Tester-only round: no spec change and no architect round are needed. The plan, the Red contract and the existing
tests are sound and unweakened. Once T1–T8 are committed Red with the semantics above (and their satisfiability
checked against a throw-away implementation, as for the first round), this audit is **CLEARED** without a new
audit pass, and the developer implements against C1–C20.

## Resolution (coordinator, 2026-12-09)

Per the condition stated above (T1–T8 committed as Red tests and confirmed satisfiable, no new audit pass), the audit
is cleared. The tester added T1–T8 (`AI/tester_contract_brand_reveal.md`), all failing on assertions against the stubs
and all passing with a throwaway reference implementation (42/42 crate tests, 23/23 `reveal_tests`, 10/10 runs).
Two semantics were adjusted to egui 0.35 facts, recorded in the tester contract: T3(c) uses `max_texture_side = 1024`
(egui panics below 1024 in `epaint` `texture_atlas.rs`), and T2(c) asserts a minimised repaint delay of at least
`100 ms − predicted_dt` and exempts the first minimised pass (egui reports `request_repaint_after(d)` as
`d − predicted_dt`). Neither weakens a constraint: C8 and C17 still bound the masks and the repaint cadence.

Clearance: CLEARED
