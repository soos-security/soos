# `soos-brand-reveal` Crate — Start-Up Brand Reveal Timeline and Geometry

## 1. Purpose

`soos-brand-reveal` (`crates/brand-reveal`) holds the pure timeline and geometry of the start-up brand reveal of
`soos-gui`: the V17 "Pinwheel Exit" sequence chosen by the owner (GitHub #709, ADR 2026-12-07 "Start-Up Brand Reveal
(V17 "Pinwheel Exit") in soos-gui and the soos-remote Web App"). The normative behaviour is `Docs/UI_MOTION.md`
section 12; the reference implementation is the V17 JavaScript of `Docs/prototypes/brand_reveal_prototype.html`
(`?v=17`); the architect spec is `AI/architect_spec_brand_reveal.md` section 2.

The crate was split out of `soos-gui` because that crate is above the 20 000-line threshold of `AGENTS.md` "Crate
Granularity": the timeline and the geometry are pure and are tested without egui.

It is a business crate: `#![forbid(unsafe_code)]`, workspace lints, `std` only (no dependency of any kind), no I/O,
no clock (time always comes from the caller), no Tokio, no egui, no logging. Only `soos-gui` depends on it
(`tests/invariants/src/brand_reveal_crate_contract.rs`, matrix BRV7).

## 2. Public API

### 2.1 Timeline (`src/timeline.rs`)

| Item | Behaviour |
|---|---|
| `REVEAL_TOTAL_S` 9.5, `INTRO_SPEED` 1.25, `EXIT_START_S` 6.4, `MAX_STEP_S` 0.05 | wall-clock length, intro speed-up (prototype local time `t · 1.25` before 6.4 s, then `t − 6.4 + 8`), exit start, largest `advance` step |
| `LOGO_SIDE_FRACTION` 0.6, `WORDMARK_WIDTH_FRACTION` 1752/2000, `INTRO_ZOOM_FROM` 0.9, `ZOOM_MAX` 40 | logo square (60 % of the window's shorter side), wordmark width in the square, step 7 zoom, step 11 star scale |
| `BLOCK_DEPTH_PX` 90, `PERSPECTIVE_PX` 1500, `BLOCK_DISTANCE_SCALE` 680/1120 | step 12 depth, perspective and block distance normalisation |
| `TRAIL_SAMPLES` 34, `CENTRE_GLOW_RADIUS_PX` 26 | laser trail samples, centre glow radius |
| `seg`, `ease`, `expo`, `cubic`, `local_time` | the prototype's `seg`, `inOut`, `outExpo`, `outCubic` and `local`; NaN-safe |
| `RevealPhase` (`Waiting`, `Running`, `Finished`) | state of the reveal; `Finished` is never left (never replayed) |
| `Reveal` | `new` (Waiting), `start` (Waiting → Running), `cancel` (Waiting → Finished, reduced motion), `skip` (Running → Finished), `advance(dt)` (dt clamped to `[0, MAX_STEP_S]`, NaN or negative = 0, +inf = `MAX_STEP_S`; reaching 9.5 s finishes), `phase`, `frame` |
| `RevealFrame` | every animated value of one instant (plain `Copy` data): logo zoom, wordmark unroll, fill, lines and sheen, star trace, lines, fill and sheen, CRT scales, wind-back, spin angle, star, unfold and window scales, rim opacity, centre glow, cover, switch knob, glint, Refresh turn and row sweep |
| `frame_at(t)` | the frame at wall-clock `t`; NaN and −inf read as 0, +inf as 9.5; every field finite |
| `block_settle(t, d)` | step 12 settle of a block at normalised distance `d`: 0 = deep, 1 = flat, `cubic` from 6.85 s to `7.95 + 0.55 d` s |
| `depth_scale(settle)` | uniform depth scale `1500 / (1500 + 90 · (1 − settle))`, in `[1500/1590, 1]` for any input |

### 2.2 Geometry (`src/geometry.rs`)

| Item | Behaviour |
|---|---|
| `WORDMARK_SIZE` [1752, 219], `WORDMARK_CENTRE` (876, 109.5), `STAR_SIDE` 296, `Front` | the prototype's view boxes and centre; a front is a point on a contour with its arc length |
| `WORDMARK_CONTOURS` | the V17 union contours `OUTER_L`, `HOLE_L` and their half-turns (prototype `SYM`): "S + O" and "O + S" without an inner seam; the outer contours start at the centre `(876, 109.5)` |
| `STAR_CONTOURS` | the two star blades, both starting at the centre `(148, 148)` |
| `WORDMARK_UNROLL_END_POINTS`, `LASER_CONTOURS`, `WORD_TRAIL_STEP` 5.5, `STAR_TRAIL_STEP` 0.8 | the `out` title mode meeting points, the contours that carry laser trails (0 and 2), the trail sample steps |
| `flatten(path, segments_per_cubic)` | absolute SVG path data (`M`, `L`, `H`, `V`, `C`, `Z`) to one closed polyline; segments clamped to `[1, 256]`; malformed data gives an empty polyline; the only allocating function |
| `polyline_length`, `point_at_length`, `length_at_point` | arc length, point at an arc length (clamped, finite for any input), arc length of the nearest point (prototype `lengthAt`) |
| `unroll(L, start, end, q)` | the two fronts of a contour unrolling both ways from `start` until they meet at `end` (prototype `unroll`) |
| `trace_one_way(L, q)` | the single front of a star blade |
| `trail(polyline, at, back, travelled, step, n, out)` | the `n + 1` trail samples behind a front (prototype `drawLaser`) into a caller buffer; never writes past it |

### 2.3 Star window (`src/star.rs`)

| Item | Behaviour |
|---|---|
| `blade_radius(θ, R)` | distance from the centre to the edge of the two-blade logo star: `R · (a − √max(a² − 1, 0))`, `a = abs(cos θ − sin θ)` inside a blade quadrant, 0 outside |
| `RING_UNIFORM_ANGLES` 720, `RING_TIP_ANGLES` 16, `RING_LEN` 784 | sizes of a ring buffer |
| `ring_angles(out)` | the `RING_LEN` = 784 local angles of a ring: 720 uniform angles plus 16 per tip clustered at `±(k/8)²°`, so the tips are reached exactly at any rotation |
| `star_ring(angles, main_r, unfold_r, rotation, centre, out)` | one ring point per angle, radius `max(blade_radius(θ, main_r), blade_radius(θ − π/2, unfold_r))`: the pink star (two blades plus the two unfolded ones), the window and the rim of steps 10 and 11 |

Every per-frame function (`Reveal::advance`, `Reveal::frame`, `frame_at`, `block_settle`, `depth_scale`,
`point_at_length`, `unroll`, `trace_one_way`, `trail`, `blade_radius`, `ring_angles`, `star_ring`) is total (finite
output for NaN, ±inf, zero lengths and empty polylines) and allocation-free.

## 3. Use in `soos-gui`

`crates/gui/src/reveal.rs` (`RevealDriver`) owns a `Reveal`, flattens the contours once when the reveal starts,
rasterizes two white mask textures (the wordmark union and the star) once on the first `Running` frame and tints them
with vertex colours, and paints the overlay on `Order::Tooltip` after the app and the first-run tour. It strips the
input the app must not see while the reveal is up, skips on a click, a tap or any key, waits for the motion preference
(static splash while pending), never starts under reduced motion, pauses while the window is minimised and ends at a
12 s visible-time cap. Step 12 scales the recorded header and card shape ranges of the opening tab with
`depth_scale(block_settle(t, d))` about the window centre, only while running; step 13 draws the header daemon switch
undetermined, then settles it into its real state, and runs the glint round the main card. The timeline's Refresh
turn and row sweep (`RevealFrame::refresh_turn_deg`, `row_sweep`) are not used by `soos-gui`: they belong to the
Profiles tab, and the GUI always opens on Live Model Diagnostic (owner answer of 2026-12-08). See `Docs/UI_MOTION.md`
section 12 and `AI/auditor_constraints_brand_reveal.md` (C1–C20).

## 4. Tests

- `crates/brand-reveal/tests/timeline_tests.rs`: constants, easings, every step boundary of `Docs/UI_MOTION.md` 12.2
  and mid-step values from the prototype formulas, finiteness for any time, the state machine, no allocation per
  frame.
- `crates/brand-reveal/tests/geometry_tests.rs`: union and star contours (starts, closure, half-turns, lengths,
  winding), flattening, unroll and trail lengths, blade radius and rings, degenerate inputs, no allocation per frame.
- `crates/gui/tests/it/reveal_tests.rs`: the `soos-gui` driver on a bare `egui::Context` (pending cover, reduced motion,
  skip without delivery, bounded skip hold, repaint budget, mask bounds, finite overlay, step 12 and 13 helpers,
  union mask versus the brand wordmark).
- `tests/invariants/src/brand_reveal_crate_contract.rs`: the crate rules (BRV7).

## 5. Verification Matrix Mapping

`BRV2` (timeline), `BRV3` (geometry), `BRV4`–`BRV6` (the `soos-gui` driver), `BRV7` (crate rules).
