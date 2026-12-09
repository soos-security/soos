# Architect Spec — Start-Up Brand Reveal (V17) in soos-gui and the soos-remote Web App

- **Issue**: GitHub #709 (GitHub-only feature issue; backlog section "Start-Up Brand Reveal"); owner decisions 1 to 5
  of 2026-12-07 recorded on the issue.
- **ADR**: 2026-12-07 "Start-Up Brand Reveal (V17 "Pinwheel Exit") in soos-gui and the soos-remote Web App",
  amending the 2026-10-13 "Motion System" ADR for this sequence only.
- **Normative behaviour and timeline**: `Docs/UI_MOTION.md` section 12. **Reference implementation**:
  `Docs/prototypes/brand_reveal_prototype.html`, version V17 (`?v=17`).
- **Delivery**: PR 1 docs (`feat/logo-reveal`, this spec), PR 2 `soos-gui`, PR 3 web app. Android: out of scope.
- **Matrix**: BRV1–BRV12 (component `brand-reveal`).

## 1. Scope and non-goals

In scope: the V17 sequence on both surfaces, skip, reduced motion, the start-up details, the docs and the contract
migrations the web version needs. Not in scope: Android (owner decision 5), the lock-screen widget, sound, a
settings toggle (owner decision 3: every launch), any change to PAM, the daemon, IPC, the camera pipeline, the CSP or
the remote routes other than serving one more static asset.

Security invariants touched: none of the PAM/daemon ones. "Security truth first" (`Docs/UI_MOTION.md` section 1.6)
is the binding one: the app is built and its state written under the reveal from the first frame; the reveal never
shows a state that is not true (the start-up details only settle real widgets into their real state).

## 2. PR 2 — `soos-gui`

### 2.1 New crate `crates/brand-reveal` (package `soos-brand-reveal`)

Reason: `crates/gui` is above the 20 000-line split threshold (`AGENTS.md` crate granularity); the timeline and the
geometry are pure and testable without egui. `#![forbid(unsafe_code)]`, workspace lints, no dependency (std only), no
I/O, no Tokio, no egui; added to `test_business_crates_forbid_unsafe_code`; `Docs/BRAND_REVEAL_CRATE.md`; listed in
the workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md`. Only `soos-gui` depends on it.

```rust
pub const REVEAL_TOTAL_S: f32 = 9.5;          // Docs/UI_MOTION.md 12.2, end of step 13
pub const INTRO_SPEED: f32 = 1.25;           // intro timeline speed (steps 1 to 7)
pub const EXIT_START_S: f32 = 6.4;           // wall-clock start of step 8
pub const LOGO_SIDE_FRACTION: f32 = 0.6;     // logo square = 60 % of the window's shorter side
pub const BLOCK_DEPTH_PX: f32 = 90.0;        // step 12
pub const TILT_MAX_Y_DEG: f32 = 11.0;        // step 12
pub const TILT_MAX_X_DEG: f32 = 9.0;         // step 12
pub const ZOOM_MAX: f32 = 40.0;              // step 11, 40^(p^2.1)
pub const RAY_COUNT: usize = 720;            // polar sampling of the star window (no allocation per frame)

pub enum RevealPhase { Waiting, Running, Finished }

pub struct Reveal { /* elapsed: f32, phase: RevealPhase */ }
impl Reveal {
    pub fn new() -> Self;                                  // Waiting
    pub fn start(&mut self);                               // Waiting -> Running (GUI: after MotionPrefs resolve, full motion only)
    pub fn cancel(&mut self);                              // reduced motion: Waiting -> Finished, nothing drawn
    pub fn skip(&mut self);                                // click / tap / key: Running -> Finished at once
    pub fn advance(&mut self, dt: f32);                    // dt clamped like motion::clamp_dt; NaN/negative = 0
    pub fn phase(&self) -> RevealPhase;
    pub fn frame(&self) -> RevealFrame;                    // pure function of elapsed, plain Copy data
}

#[derive(Clone, Copy)]
pub struct RevealFrame {
    pub logo_scale: f32,                // step 7
    pub word_trace: f32, pub word_fill: f32, pub word_lines: f32, pub word_sheen: Option<f32>,
    pub star_trace: f32, pub star_fill: f32, pub star_lines: f32, pub star_sheen: Option<f32>,
    pub crt: (f32, f32),                // step 8 (x, y) scale; (0, 0) hides the wordmark
    pub star_angle_deg: f32,            // steps 9 and 11
    pub star_unfold: f32,               // step 10, 0..=1 scale of the two extra blades
    pub star_zoom: f32,                 // k1
    pub window_zoom: f32,               // kw = min(k1 * cubic(...), k1 - 0.05) >= 0
    pub rim_alpha: f32,                 // step 11 edge fade
    pub cover_alpha: f32,               // 1 until the window covers the screen, then 0
    pub block_depth: f32,               // step 12 progress per block is derived by `block_settle(distance)`
    pub switch_on: f32, pub refresh_turn: f32, pub card_glint: Option<f32>, pub row_sweep: Option<f32>,
}

pub fn block_settle(elapsed_s: f32, distance_norm: f32) -> f32;           // 0 = deep/tilted, 1 = flat
pub fn blade_radius(theta: f32) -> f32;     // two-blade star, unit square, closed form below
pub fn star_radius(theta: f32, unfold: f32) -> f32; // max of the logo blades and the rotated blades * unfold
pub fn unroll(length: f32, start: f32, end: f32, progress: f32) -> [(f32, f32); 2]; // dash ranges, both directions
```

Blade radius (centre at the origin, square half-side `R`, screen `y` down, blade in the quadrant `x >= 0, y <= 0`):
the blade is that quadrant minus the disc of radius `R` centred on the outer corner `(R, -R)`. For a ray of direction
`d = (cos θ, sin θ)` inside the quadrant, `r(θ) = R · (a − √(a² − 1))` with `a = cos θ − sin θ`; outside the blade
quadrants `r = 0`. On the axes `a = 1` gives `r = R` (the tips). The window, the cover and the rim are polar rings
sampled on `RAY_COUNT` fixed rays (a `[f32; RAY_COUNT]` buffer owned by the caller), so no polygon clipping, no
allocation per frame, and the straight edges through the centre never become drawn lines.

### 2.2 `soos-gui` integration

- New module `crates/gui/src/reveal.rs` (painting only) and a `reveal: soos_brand_reveal::Reveal` field in `SoosApp`.
- `ui()` (`crates/gui/src/app.rs`): the app renders exactly as today first; then, while `Running`, the reveal paints
  on a foreground layer over the whole viewport: cover (polar ring from the window radius to beyond the corners, splash
  colour), pink rim ring, contour polylines (brand polylines from `brand::wordmark_polylines` / `brand::star_polylines`
  truncated with `unroll`), trails (34 segments), fills (the existing cached alpha-mask textures with opacity), sheens
  (the same mask texture drawn as a mesh split into vertical strips whose vertex colours carry the gradient).
- Start: when `MotionControl` stops reporting pending: full motion → `start()`; reduced → `cancel()`.
- Skip: any pointer press or key press while `Running` → `skip()`; the event is consumed (it does not reach the app).
- Repaint: `request_repaint()` every frame while `Running`; none once `Finished`. `--readme-capture` scenes construct
  the app with the reveal `Finished` so committed screenshots do not change.
- Step 12 in egui: egui has no perspective. Each card block (the main card, the right-hand cards, the header items) is
  painted on its own layer and settled with an affine `TSTransform` (depth as a scale towards the window centre,
  derived from the same perspective math) — owner question Q1.
- Step 13: the daemon switch thumb eases from "off" to the **real** state (it never shows "on" if the daemon is not
  active), Refresh turns once, the glint runs round the main card, the sweep crosses the first profile row only if one
  exists.

### 2.3 Tests (PR 2)

`crates/brand-reveal/tests/` — timeline matches `Docs/UI_MOTION.md` 12.2 at the step boundaries; `frame()` finite for
all `elapsed` including NaN/inf; `advance` monotonic and clamped; `skip` and `cancel` end at once; `blade_radius`
tips equal `R`, zero outside the blades, symmetric under the half-turn; `unroll` covers exactly `progress · length`
and meets at `end`. `crates/gui/tests/reveal_tests.rs` — not started while motion is pending; never started when
reduced; a click or key skips and is not delivered to the app; no repaint request after `Finished`; readme capture
builds with `Finished`. `responsiveness_tests.rs`, `motion_tests.rs`, `motion_flicker_tests.rs` stay green
unmodified (GMO10 is untouched: the timeline lives outside `motion.rs`).

## 3. PR 3 — web app (`crates/remote/assets`)

- Owner decision 4: copy of V17. New asset `reveal.js` (the V17 engine trimmed to the reveal: no version rail, no GUI
  mock), loaded by `<script src="reveal.js" defer>` before `app.js`; same-origin, so the CSP is unchanged. It creates
  its overlay (one `<canvas>`, one inline `<svg>`) without element ids, `aria-hidden="true"`, and removes it at the
  end. CSSOM writes (`element.style.*`) and SVG presentation attributes are used only by `reveal.js`; `app.js` keeps
  every rule of `Docs/UI_MOTION.md` section 6.
- Mapping of the prototype's GUI mock to the web app: the "window" is the viewport; step 12 settles the visible
  top-level cards (`.card`, status tile) with the V17 3D tilt; step 13 runs the glint round the status tile and the
  sweep across the state line; nothing in step 13 writes or implies a state.
- Reduced motion (`prefers-reduced-motion: reduce`): `reveal.js` returns before creating anything. Skip on
  `pointerdown`, `keydown`, and on `visibilitychange` to hidden.
- Served like the other assets (`include_bytes!`, `Cache-Control: no-store`); route `GET /reveal.js`.
- Contract migrations, recorded in the PR body and `AI/tester_contract_brand_reveal.md`: asset count 11 → 12
  (`remote_motion_contract` RMO-S12, `remote_brand_contract` S54), one script tag → two (S49), the reveal-only
  exception to the `.style.` / `requestAnimationFrame` bans (scoped to `reveal.js`), gradients and glow allowed in
  `reveal.js` only (RMO-S6 scope), `remote_tour_contract` and `remote_cross_browser_contract` asset lists. Each
  migration keeps the original check for `app.js`, `style.css` and `index.html`.
- Tests: new invariant module `tests/invariants/src/remote_brand_reveal_contract.rs` (asset served and embedded, no
  id created, `aria-hidden`, reduced-motion early return, skip listeners, no network call, no storage API) and a
  Playwright spec `tests/browser/specs/reveal.spec.mjs` (runs and ends, tap skips, reduced motion shows nothing, no
  console error) in the three engines.

## 4. Matrix (component `brand-reveal`)

| ID | Criterion | PR |
|---|---|---|
| BRV1 | ADR, `Docs/UI_MOTION.md` section 12 and the self-contained prototype exist and agree | 1 |
| BRV2 | Timeline constants and step boundaries match section 12.2 | 2 |
| BRV3 | Star geometry: blade radius, unfold, window and rim rings without allocation per frame | 2 |
| BRV4 | GUI starts only after the motion preference resolves; never when reduced | 2 |
| BRV5 | GUI skip on click or key, event consumed | 2 |
| BRV6 | GUI idle budget: no repaint after the end; existing motion tests unmodified | 2 |
| BRV7 | `soos-brand-reveal` crate rules (forbid unsafe, no dependency, docs page, trees) | 2 |
| BRV8 | Web asset served and embedded; CSP unchanged; recorded contract migrations | 3 |
| BRV9 | Web reduced motion: nothing created | 3 |
| BRV10 | Web skip on tap, key and page hide | 3 |
| BRV11 | Web truth first: overlay `aria-hidden`, app state written underneath, no state implied by step 13 | 3 |
| BRV12 | Owner check on the desktop (GNOME Wayland/X11) and on an iPhone, light and dark | owner |

## 5. Open questions for the owner

- **Q1** (GUI step 12): egui cannot draw a true perspective tilt of live widgets. Proposed: the same timing with an
  affine depth scale per block (no keystone). The alternative (render each card to a texture and warp it) costs a
  render target per card and is not proposed.
- **Q2** (web step 13): the web app has no daemon switch or Refresh button; proposed mapping is the status-tile glint
  and the state-line sweep only.
