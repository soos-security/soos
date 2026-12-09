# Tester Contract — Issue #709 PR 2 (`soos-gui` start-up brand reveal, V17)

- **Spec**: `AI/architect_spec_brand_reveal.md` section 2 (revision 2) and 2.4 (N1–N8); plan APPROVED in
  `AI/plan_evaluator_report.md`. Normative behaviour: `Docs/UI_MOTION.md` section 12 (12.1, 12.2 rows 1–13,
  12.3). Matrix rows BRV2–BRV7.
- **Reference values**: every expected number is computed from the V17 JavaScript of
  `Docs/prototypes/brand_reveal_prototype.html` (`seg`, `inOut`, `outExpo`, `outCubic`, `local()` with
  speed 1.25 and `introWall` 6.4 s, `renderTitle` `out`, `STAR.traced`, `renderPinwheel`, `flowGuiIn`,
  `drawLaser`, `drawPinDot`); the formula is cited next to each golden in the test files.
- **Red stubs** (Phase 4 replaces every body; no test may change): `crates/brand-reveal/src/{lib,timeline,geometry,star}.rs`
  (constants zeroed, functions return 0 / empty / default), `crates/gui/src/reveal.rs` (`RevealDriver` does
  nothing, `phase()` always `Running`, `switch_knob()` `None`, `wordmark_union_mask` all zero),
  `widgets::toggle_switch(.., reveal_knob: Option<f32>)` ignores the new parameter (callers `header.rs`,
  `onboarding_view.rs` pass `None`), `MotionControl::apply` returns `(MotionPrefs, bool)` but the stub value is
  `(REDUCED, true)`.
- **Satisfiability check**: a throw-away reference implementation (prototype formulas, minimal driver with an
  `Order::Tooltip` interactable `Area`, `ctx.input_mut` stripping and a `layer_painter` cover) passed all 57
  crate and GUI tests (GUI suite 10/10 runs); it was removed and the stubs restored.

## Commands

```
nix develop -c env CARGO_TARGET_DIR=<checkout>/target cargo test --locked -p soos-brand-reveal --all-features
nix develop -c env CARGO_TARGET_DIR=<checkout>/target cargo test --locked -p soos-gui --no-default-features --features system-onnxruntime --test reveal_tests
nix develop -c env CARGO_TARGET_DIR=<checkout>/target cargo test --locked -p soos-invariants --all-features brand_reveal
```

(On this NixOS host `-p soos-gui --all-features` cannot link: `download-binaries` and `system-onnxruntime`
together; CI runs the workspace command.)

## `crates/brand-reveal/tests/timeline_tests.rs` (25 tests, 25 Red)

| Test | Criterion | Red evidence |
|---|---|---|
| `test_brv2_constants_match_spec` | BRV2, spec 2.1 F13, N5 | `assertion left == right failed: 12.2 End at 9.50 s` (0 vs 9.5) |
| `test_brv2_easings_match_prototype` | BRV2, 2.1 easings | `seg mid: got 0, expected 0.5` |
| `test_brv2_local_time_maps_wall_clock_to_prototype_time` | BRV2, 12.2 intro 1.25× | `local(1): got 0, expected 1.25` |
| `test_brv2_step1_plain_splash_until_0_88` | BRV2, 12.2 row 1 | `the splash cover is up at 0` |
| `test_brv2_step2_wordmark_unroll_0_88_to_2_72` | BRV2, row 2 | `quarter: inOut(0.25): got 0, expected 0.0625` |
| `test_brv2_step3_wordmark_fill_and_line_fade` | BRV2, row 3 | `fill at 2.72: got 0, expected 0.256` |
| `test_brv2_step4_pink_sheen_3_12_to_4_00` | BRV2, row 4 | `sheen mid: got 0, expected 0.5` |
| `test_brv2_step5_star_traced_3_52_to_4_72` | BRV2, row 5 | `star trace mid: got 0, expected 0.5` |
| `test_brv2_step6_star_fill_and_white_sheen` | BRV2, row 6 | `star fill mid: got 0, expected 0.5` |
| `test_brv2_step7_logo_zoom_0_9_to_1` | BRV2, row 7 | `starts at 90 %: got 0, expected 0.9` |
| `test_brv2_step8_wordmark_crt_switch_off` | BRV2, row 8, 2.1 CRT curves | `no CRT before 6.40: got 0, expected 1` |
| `test_brv2_step9_star_winds_back_to_minus_10` | BRV2, row 9 | `wind at 6.64: got 0, expected -5.294925` |
| `test_brv2_step10_star_unfolds_6_85_to_7_20` | BRV2, row 10 | `unfold at 6.92: got 0, expected 0.493068` |
| `test_brv2_step11_spin_zoom_and_window` | BRV2, row 11 (k1, theta, kw margin, edgeA, cover) | `k1 = 1 before 6.85: got 0, expected 1` |
| `test_brv2_centre_glow_6_76_to_7_08` | BRV2, 2.1 centre glow, N5 | `glow at 6.80: got 0, expected 0.382683` |
| `test_brv2_step12_block_settle_and_depth_scale` | BRV2, row 12, 2.1 `block_settle`/`depth_scale` | `centre block at 7.40: got 0, expected 0.875` |
| `test_brv2_depth_scale_bounds_for_any_input` | BRV2, `depth_scale` bounds | `depth_scale(NaN) = 0 out of [0.9433962, 1]` |
| `test_brv2_step13_switch_glint_refresh_sweep` | BRV2, row 13, 2.2 step 13 | `switch at 7.90: got 0, expected 0.011662` |
| `test_brv2_end_state_at_9_5_is_settled` | BRV2, 12.2 End | `t at the end: got 0, expected 9.5` |
| `test_brv2_frame_is_finite_for_any_elapsed` | BRV2, 2.3 "finite for NaN, ±inf" | `frame_at computes the timeline: got 0, expected 0.5` |
| `test_brv2_reveal_starts_waiting_and_does_not_advance` | BRV2, 2.1 `Reveal` | `left == right` failed after `start()` (Waiting vs Running) |
| `test_brv2_advance_clamps_dt` | BRV2, 2.1 `advance` clamp | `dt clamped to 0.05: got 0, expected 0.05` |
| `test_brv2_reveal_finishes_at_the_end` | BRV2, 12.2 End | `still running at 9.45 s` (Waiting vs Running) |
| `test_brv2_skip_and_cancel_are_final` | BRV2, 2.1 `skip`/`cancel`, 12.1 never replayed | `skip ends a running reveal` (Waiting vs Finished) |
| `test_brv3_timeline_per_frame_calls_do_not_allocate` | BRV3, 12.1 "no allocation per frame" (thread-local counting allocator) | `240 frames at 60 Hz = 4 s: got 0, expected 4` |

## `crates/brand-reveal/tests/geometry_tests.rs` (16 tests, 16 Red)

| Test | Criterion | Red evidence |
|---|---|---|
| `test_brv3_geometry_constants_match_prototype` | BRV3, 2.1 F1 (laser contours 0 and 2, steps 5.5 / 0.8, 34 samples, `out` meeting points) | `left == right` failed (`[0.0, 0.0]` vs `[1752.0, 219.0]`) |
| `test_brv3_wordmark_contours_start_at_their_origin_and_close` | BRV3, 2.1 F1 (`OUTER_L` starts at the centre) | `wordmark contour 0 flattens to a polyline` |
| `test_brv3_wordmark_right_half_is_the_half_turn_of_the_left` | BRV3, 2.1 F1 (`SYM` half-turns) | same |
| `test_brv3_wordmark_extent_lengths_and_winding` | BRV3, 2.1 F1; 12.3 geometry (counters wind against the outline) | same |
| `test_brv3_star_contours_start_at_centre_and_are_half_turns` | BRV3, 2.1 star paths | `star contour 0 flattens to a polyline` |
| `test_brv3_flatten_commands_and_segments` | BRV3, 2.1 `flatten` | `M/H/V/L/Z flatten to their corners, closed` (`[]`) |
| `test_brv3_polyline_length_and_point_at_length` | BRV3, 2.1 `polyline_length`/`point_at_length` | `square perimeter: got 0, expected 400` |
| `test_brv3_length_at_point_finds_the_unroll_ends` | BRV3, prototype `lengthAt` | `on the square: got 0, expected 150` |
| `test_brv3_unroll_runs_both_ways_and_meets_at_the_end` | BRV3, 2.1 fronts / `unroll`, 2.3 "unroll lengths" | `front.back: got 0, expected -1` |
| `test_brv3_star_traces_one_way_from_the_centre` | BRV3, 2.1 star one way | `front.back: got 0, expected -1` |
| `test_brv3_trail_samples_behind_the_front` | BRV3, 2.1 `trail`, 12.3 laser | `left: 0, right: 5` |
| `test_brv3_blade_radius_tips_inside_and_outside` | BRV3, F6 `blade_radius` | `R on every tip: got 0, expected 148` |
| `test_brv3_blade_radius_is_half_turn_symmetric_and_clamped` | BRV3, F6 (`a² − 1` clamped) | `quarter-circle rule: got 0, expected 147.92775` |
| `test_brv3_ring_angles_are_uniform_plus_clustered_tips` | BRV3, F6 + N7 (720 + 4 × 16, `±(k/8)²°`) | `left: 0, right: 720` |
| `test_brv3_star_ring_reaches_the_tips_at_any_rotation` | BRV3, F6 (tips exact at any rotation, four-blade rule) | `left: 0, right: 784` |
| `test_brv3_per_frame_geometry_does_not_allocate` | BRV3 "without allocation per frame" | `wordmark contour 0 flattens to a polyline` (setup), then `the ring really was computed` |

## `crates/gui/tests/reveal_tests.rs` (16 tests, 16 Red)

| Test | Criterion | Red evidence |
|---|---|---|
| `test_brv4_motion_control_apply_reports_the_preference_and_pending` | BRV4, 2.2 F8 | `left: (REDUCED, true), right: (FULL, false)` |
| `test_brv4_static_cover_while_pending` | BRV4, 2.2 F8/F9 (static splash from the first frame, provisional full motion ignored) | `waits while pending` (Running vs Waiting) |
| `test_brv4_never_started_when_reduced` | BRV4, 12.1 reduced motion | `cancelled at once` (Running vs Finished) |
| `test_brv4_started_on_full_motion` | BRV4 | `left: Running, right: Waiting` (stub never waits) |
| `test_brv5_click_skips_and_is_not_delivered_to_a_button` | BRV5, 2.2 F3 | `a click ends the reveal on that frame` |
| `test_brv5_press_during_waiting_skips_and_is_not_delivered` | BRV5, N8 | `a press while pending never reaches the button` (1 vs 0) |
| `test_brv5_press_on_first_running_frame_skips` | BRV5, N8 | `a press on the first Running frame skips` |
| `test_brv5_key_skips_and_is_not_delivered_to_a_focused_button` | BRV5, F3, N5 "any key" | `any key skips` |
| `test_brv5_escape_and_click_do_not_reach_the_tour_modal` | BRV5, F3 (tour `Modal` stays open and unseen) | `Escape skips` |
| `test_brv5_bare_modifiers_hover_and_key_releases_do_not_skip` | BRV5, N5 | `a key press skips` (Running vs Finished) |
| `test_brv6_repaint_while_running_and_never_after_finished` | BRV6, 2.2 F10 | `a running reveal repaints every frame (frame 1)` (MAX vs 0 ns) |
| `test_brv6_no_texture_upload_after_the_first_running_frame` | BRV6, N2, F5 (two masks, freed at the end) | `the two white masks are rasterized on the first Running frame (N2): []` |
| `test_brv6_reveal_pauses_while_minimised` | BRV6, F10 | `resumes once shown again: 0 -> 0` |
| `test_brv2_gui_toggle_switch_undetermined_then_real` | BRV2 row 13, F7, N4 | `reveal_knob 0 draws the switch undetermined` |
| `test_brv2_gui_driver_switch_knob_follows_step_13` | BRV2 row 13 on the GUI | `undetermined from the start` (None vs Some(0.0)) |
| `test_brv3_union_mask_matches_brand_wordmark_iou` | BRV3, 2.1 Fills (IoU ≥ 0.99; holes filled give 0.705) | `union contours vs WORDMARK scaled per axis: IoU 0.0000 < 0.99` |

Every BRV5 test ends with a harness control (after the reveal the same click / Enter / Escape reaches the
button or closes the tour), and BRV6 starts with an idle-window control (`repaint_delay == MAX`).

## `tests/invariants/src/brand_reveal_crate_contract.rs` (6 tests: 2 Red, 4 green by construction)

| Test | Criterion | Red evidence |
|---|---|---|
| `test_brv7_docs_page_exists_and_is_indexed` | BRV7, F14 | `Docs/BRAND_REVEAL_CRATE.md must exist` |
| `test_brv7_workspace_trees_and_project_facts_list_the_crate` | BRV7, F14 | `AGENTS.md workspace tree must list crates/brand-reveal` |
| `test_brv7_crate_registered_in_the_workspace` | BRV7, N1 | green: registered by the tester so the tests build |
| `test_brv7_forbids_unsafe_and_uses_workspace_lints` | BRV7 | green: stub carries the attribute; list entry added (below) |
| `test_brv7_std_only_no_io` | BRV7 (std only, no I/O/Tokio/egui) | green: guard for Phase 4 |
| `test_brv7_only_gui_depends_on_brand_reveal` | BRV7 | green: guard for Phase 4 |

Also Red until the trees are updated: the existing
`maintainer_hygiene_contract::test_workspace_maps_list_every_member_and_real_tests_dirs` (`AGENTS.md workspace
tree must list Cargo member 'crates/brand-reveal'`).

### Migrated existing tests

| Test | Old assertion | New assertion | Mandating line |
|---|---|---|---|
| `tests/invariants/src/lib.rs::test_business_crates_forbid_unsafe_code` | 16 business crates | adds `"brand-reveal"` (strengthened) | spec 2.1 F14, BRV7 |

No existing assertion was relaxed; `motion_tests.rs`, `motion_flicker_tests.rs`, `responsiveness_tests.rs`,
`brand_layout_tests.rs` and the README capture stay unmodified and green with the stubs (whole `soos-gui` suite:
only `reveal_tests` fails).

### Flakiness check

`reveal_tests` run 10× against the throw-away reference implementation: 10/10 green (no wall clock: time comes
from `RawInput.time`).

## Decisions taken where the spec is silent (for the developer and the reviewer)

1. `RevealFrame` fields, `frame_at`, `local_time`, `seg`/`ease`/`expo`/`cubic`, `unroll` → `[Front; 2]`,
   `trace_one_way`, `length_at_point`, `WORDMARK_UNROLL_END_POINTS`, `LASER_CONTOURS`, `*_TRAIL_STEP`,
   `ring_angles`, `star_ring`, `RevealLayout`, `RevealDriver::{phase, frame, switch_knob}`,
   `wordmark_union_mask`, `SPLASH_LIGHT` are tester-named API (the spec gives no signature).
2. Unroll origin follows the V17 prototype (`out` mode: path start = length 0, meeting points
   `(0, 164.25)`, `(199.03, 54.75)` and their half-turns), not the spec wording "point nearest the centre".
3. A press while `Waiting` ends the reveal: it never starts once the preference resolves.
4. `frame_at(NaN | −inf | <0)` = `frame_at(0)`, `frame_at(+inf | >9.5)` = `frame_at(9.5)`.
5. `ring_angles` keeps the duplicates of the ±1° offsets (on the 0.5° grid): 784 sorted, non-decreasing.
6. `reveal_knob`: `Some(0)` = undetermined (no knob), `Some(1)` = the normal knob, a knob is never on the side
   opposite to the real state, and an unknown state never gains one; the driver returns `None` once finished.
7. The pending cover must be visible on the very first frame (no one-frame flash of the app): an `Area`'s
   sizing pass is invisible, so paint it with a layer painter.

## Auditor round — tests T1–T8 (`AI/auditor_constraints_brand_reveal.md`, Clearance BLOCKED → tests added)

Added only (`git diff --numstat 9d62c14`: 0 deleted lines in every test file). New public stub items in
`crates/gui/src/reveal.rs` (wrong values): `REVEAL_HARD_CAP_S = 0.0`, `SKIP_HOLD_MAX_S = 0.0`,
`MASK_MIN_SIDE_PX = 0`, `MASK_MAX_SIDE_PX = 0`, `block_transform(..) -> Some(TSTransform::IDENTITY)`,
`transform_block(..)` (does nothing). No crate API was added (T6 uses the existing functions). The GUI harness
gains a parameterised `Harness::step_with(FrameIn, events)` (input time, `predicted_dt`, `max_texture_side`,
`RevealLayout`) in a new `impl` block; the existing `step` is untouched.

| T | Test (path::name) | Auditor constraint | Red evidence (failure message) |
|---|---|---|---|
| T1 | `crates/gui/tests/reveal_tests.rs::test_brv5_skip_press_hold_is_bounded` | C6 (+ C7 keys / other buttons never held once `Finished`) | `the press skips the reveal` (Running vs Finished) |
| T2 | `reveal_tests.rs::test_brv6_reveal_ends_on_slow_or_stalled_clocks` | C4, C5, C17 | `(a) the reveal ends` (Running vs Finished) |
| T3 | `reveal_tests.rs::test_brv6_mask_textures_are_bounded_and_never_empty` | C8, C11 | `[1.0 1.0]: the reveal ends` (Running vs Finished) |
| T4 | `reveal_tests.rs::test_brv2_overlay_shapes_are_finite_for_any_layout` | C9 | `window [1120.0 780.0], glint target Some(..): harness control, the overlay is painted` |
| T5 | `reveal_tests.rs::test_brv6_skip_frees_both_masks` | C11 (skip path) | `the two masks are uploaded on the first Running frame` (0 vs 2) |
| T6 | `crates/brand-reveal/tests/geometry_tests.rs::test_brv3_degenerate_inputs_stay_finite` | C10 | `trail(square, NaN, -1, 12): n + 1 samples` (0 vs 5) |
| T7 | `reveal_tests.rs::test_brv2_step12_block_transform_and_guarded_range` | C2, C3 | `Waiting at 0: no step 12 transform` |
| T8 | `reveal_tests.rs::test_brv2_gui_toggle_switch_reveal_knob_is_sanitised` | C12 | `reveal_knob NaN (state true): no knob, got [[[140.3 103.0] - [173.0 125.0]]]` |

### Deviations from the auditor's literal T semantics (egui facts, found by the satisfiability run)

1. **T3 (c)** uses `max_texture_side = Some(1024)` (sides in `[8, 1024]`), not 512: egui 0.35 itself panics
   below 1024 (`epaint texture_atlas.rs:83` "Tiny texture atlas") before any driver code runs. The renderer
   limit under `MASK_MAX_SIDE_PX` (2592 px logo → 1024) is still exercised.
2. **T2 (c)** asserts `repaint_delay >= 100 ms − predicted_dt` and exempts the first minimised pass: egui
   reports `request_repaint_after(d)` as `d − predicted_dt`, and the pass right after a `request_repaint()`
   always reports zero (egui's "outstanding" second pass, `context.rs:109-140`). A continuous repaint while
   minimised still fails the test from the second pass on.
3. **Strengthened, consistent with C6/C7**: T1 also asserts the hold ends on the **input clock** (case c':
   two frames 0.6 s apart end it; after `Finished` nothing repaints, so a frame-dt sum would hold for ~60
   events), a lone release at 0.5 s is still stripped, and a secondary button is never held. Because egui
   computes pointer clicks in `begin_pass` before `begin_frame` can strip events, T1 checks the hold through the
   harness `leaked` counter (stripped vs delivered button events), plus click counts. T2 (c) adds 15 s of
   minimised 4 Hz frames (more than `REVEAL_HARD_CAP_S`) to prove no hard-cap accrual. T7 adds the
   out-of-range-scale, infinite-translation, other-layer and zero-size-block cases of C2/C3. T8 adds `−inf`.
4. **T4** checks shape coordinates finite and clip rects NaN-free (egui may legitimately use infinite clip
   rects, e.g. `Rect::EVERYTHING`).

### Satisfiability (round 2)

A throw-away reference implementation (prototype timeline and geometry; driver with an `Order::Tooltip`
interactable `Area`, layer-painter cover, `input_mut` stripping, skip hold on `input.time`, clamped mask
sizes, hard cap, `stable_dt → predicted_dt → 1/60` fallback, `request_repaint_after(100 ms)` while hidden,
guarded `transform_range`; sanitised `reveal_knob`) passed every test: `soos-brand-reveal` 42/42 (17 geometry +
25 timeline), `reveal_tests` 23/23, 10/10 consecutive runs. It was removed and the stubs restored byte for byte
(`git diff` of `crates/*/src` = only the new stub items above). With the stubs: T1–T8 fail on their assertions;
`cargo fmt --check` and `cargo clippy -p soos-brand-reveal -p soos-gui --all-targets -D warnings` are clean.
