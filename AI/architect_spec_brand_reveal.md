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

## 2. PR 2 — `soos-gui` (revision 2, after `AI/plan_evaluator_report.md` round 1: F1–F14)

### 2.1 New crate `crates/brand-reveal` (package `soos-brand-reveal`)

Reason: `crates/gui` is above the 20 000-line split threshold (`AGENTS.md` crate granularity); the timeline and the
geometry are pure and testable without egui. `#![forbid(unsafe_code)]`, workspace lints, no dependency (std only), no
I/O, no Tokio, no egui. Registration (F14): `[workspace.members]`, `[workspace.dependencies]`
(`soos-brand-reveal = { path = "crates/brand-reveal" }`), `test_business_crates_forbid_unsafe_code`,
`Docs/BRAND_REVEAL_CRATE.md` indexed in `Docs/README.md`, the workspace trees of `AGENTS.md` and
`AI/ARCHITECTURE.md`, the crate table of `.agents/skills/dev-workflow/references/project-facts.md`, and the
`cargo build --timings` critical path before/after in the PR body. Only `soos-gui` depends on it. `nix/package.nix`
already takes all of `crates/`.

**Geometry (F1).** The crate owns the V17 contours, copied from the prototype, in their own units:

- Wordmark (1752 × 219): `OUTER_L`, `HOLE_L` and their half-turns (`SYM` of the prototype: the unions "S + O" and
  "O + S", no inner seam). `OUTER_L` starts at the centre `(876, 109.5)`.
- Star (296 × 296): `M148 148V0C148 81.7381 214.262 148 296 148Z` and
  `M148 148V296C148 214.262 81.7381 148 0 148Z` (both start at the centre; the second is the half-turn of the first).
- `flatten(path, segments_per_cubic) -> Vec<[f32; 2]>` (allocation only at construction), `polyline_length`,
  `point_at_length` and `trail(polyline, at, back, travelled, step, n, out: &mut [[f32; 2]])` (fixed output buffer).
- Fronts (V17 `out` mode, as in the prototype): every wordmark contour unrolls both ways from its path start to a fixed
  meeting point (`unroll`): `OUTER_L` from the centre to `(0, 164.25)`, `HOLE_L` from `(821.25, 164.25)` to
  `(199.03, 54.75)`, and the half-turns of both; laser trails only on the two outer contours (indices 0 and 2); the star contours unroll one way from the
  centre. Trail: 34 samples, step 5.5 wordmark units / 0.8 star units.
- Fills: the GUI rasterizes the same union contours (not `brand::WORDMARK`), so outline and fill never disagree; a test
  checks the union mask against the `WORDMARK` mask scaled per axis (x × 514/1752, y × 64/219), IoU ≥ 0.99.

**Timeline.** Constants (F13): `REVEAL_TOTAL_S = 9.5`, `INTRO_SPEED = 1.25`, `EXIT_START_S = 6.4`,
`LOGO_SIDE_FRACTION = 0.6` (logo square side), `WORDMARK_WIDTH_FRACTION = 0.876` of the square (1752/2000), the star
fills the square, `INTRO_ZOOM_FROM = 0.9`, `BLOCK_DEPTH_PX = 90`, `PERSPECTIVE_PX = 1500`, `ZOOM_MAX = 40`,
`TRAIL_SAMPLES = 34`. Easings are the prototype's: `ease` (cubic in-out), `expo` (exponential out), `cubic` (cubic
out). Every step of `Docs/UI_MOTION.md` 12.2 is one function of wall-clock `t`, including the V17 items the first
revision missed: the CRT curves `sy = lerp(1, 0.012, ease(seg(u, 0, 0.28)))`, `sx = 1 − seg(u, 0.24, 0.46)^2.2`,
and the centre glow `dot = sin(π · seg(u, 0.36, 0.68))` (radius 26 px, white to `rgba(190, 215, 255)`), with
`u = t − EXIT_START_S`.

```rust
pub enum RevealPhase { Waiting, Running, Finished }   // derive Clone, Copy, PartialEq, Eq, Debug
pub struct Reveal { /* elapsed: f32, phase */ }
impl Reveal {
    pub fn new() -> Self;                 // Waiting
    pub fn start(&mut self);              // Waiting -> Running
    pub fn cancel(&mut self);             // Waiting -> Finished (reduced motion)
    pub fn skip(&mut self);               // Running -> Finished
    pub fn advance(&mut self, dt: f32);   // clamped to [0, 0.05]; NaN/negative = 0; inf = 0.05
    pub fn phase(&self) -> RevealPhase;
    pub fn frame(&self) -> RevealFrame;   // pure function of elapsed, plain Copy data
}
pub fn block_settle(t: f32, distance_norm: f32) -> f32;   // 0 = deep, 1 = flat; start 6.85, end 7.95 + 0.55·d
pub fn depth_scale(settle: f32) -> f32;                   // 1500 / (1500 + 90·(1 − settle))
```

**Star window (F6).** The window, cover and rim are polar rings computed in the star's own (turning) frame on a fixed
set of local angles: 720 uniform angles plus 16 extra angles within ±1° of each of the four tips, so the tips are
reached exactly and their length does not flicker as the star turns; the ring is rotated afterwards.
`blade_radius(θ) = R · (a − √(max(a² − 1, 0)))`, `a = cos θ − sin θ` in the blade quadrant, 0 elsewhere. Fixed-size
buffers owned by the caller; no allocation per frame.

### 2.2 `soos-gui` integration

- `crates/gui/src/reveal.rs`: a `RevealDriver` that owns the `Reveal`, the two white mask textures and the flattened
  contours, and is testable with a bare `egui::Context` and synthetic input (F11). `SoosApp` holds one.
- **Pending preference (F8, F9)**: `MotionControl::apply` returns `(MotionPrefs, bool /* pending */)` (no allocation;
  `motion_tests.rs` and GMO10 unaffected). While pending (at most 200 ms) the driver paints only the static splash
  colour over the window (no motion), then `start()` on full motion or `cancel()` on reduced motion, which removes
  the cover at once.
- **Input (F3)**: while the driver is not `Finished` (and until the button of a skip press is released), the top of
  `SoosApp::ui()` strips key, text and pointer-button events with `ctx.input_mut` before any widget, the
  `CentralPanel` or `render_tour` runs, and an interactable `egui::Area` on `Order::Tooltip` covering the screen
  holds the pointer. A click, a tap or any key calls `skip()`. The first-run tour `Modal` (`Order::Foreground`) is
  therefore never closed or marked seen by a skip.
- **Painting**: the overlay is painted on an `Area` on `Order::Tooltip` after the app: cover ring, pink rim, contour
  polylines (`Shape::line`, 1.6 px), trails (34 segments), fills and sheens from the two white mask textures built
  once at the final logo size and tinted with vertex colours (F5); sizes during steps 7–8 come from mesh positions,
  never from a re-rasterization; sheens are slanted strips (−20°) whose vertex alpha carries the gradient. Both
  textures are freed when the reveal finishes.
- **Step 12 (F4, owner Q1)**: no extra layers. While `Running`, `SoosApp::ui()` records the shape index range of each
  card block of the opening tab and of each header item, and applies `ctx.graphics_mut(...).transform_range` with
  `depth_scale(block_settle(t, d))` about the window centre (uniform scale: brand marks keep their proportions and
  scale with their block, owner answer of 2026-12-08). `d` is the block centre's distance from the window centre
  divided by 0.607 × the window width (the prototype's 680 / 1120). Nothing is recorded or transformed once
  `Finished`, so the README captures are unchanged.
- **Step 13 (F2, F7; owner answer of 2026-12-08)**: the GUI opens on the Live Model Diagnostic tab, so step 13 is the
  daemon switch and the glint round the main card of that tab (the video panel, or the "Camera unavailable" card).
  Until 7.85 s the switch is drawn **undetermined** (track only, no knob), then its knob eases into the **real** state
  (new `toggle_switch` parameter `reveal_knob: Option<f32>`); it is never drawn "off" for an active daemon. The
  Refresh turn and the row sweep run only if the app opens on the Profiles tab.
- **Budget (F10)**: `request_repaint()` every frame while not `Finished`; nothing afterwards (no overlay, no layer, no
  repaint). The reveal pauses (`advance(0.0)`) while the window is minimised or hidden.

### 2.3 Tests (PR 2)

- `crates/brand-reveal/tests/timeline_tests.rs`: every step boundary of 12.2 **and** mid-step values computed from the
  prototype formulas (F12); `frame()` finite for any `elapsed` (NaN, ±inf); `advance` clamping; `skip`/`cancel`.
- `crates/brand-reveal/tests/geometry_tests.rs`: union contours start at the centre and close; trail and unroll
  lengths; `blade_radius` = R on the tips, 0 outside, half-turn symmetric, `a² − 1` clamped; ring tips reached
  exactly at any rotation; `depth_scale` bounds.
- `crates/gui/tests/reveal_tests.rs` (driver on a bare `egui::Context`): static cover while pending; never started
  when reduced; started on full motion; a click and a key skip and are **not** delivered to a `Button` or to a `Modal`
  underneath (the tour stays open and unseen); no repaint request after `Finished`; switch undetermined then real;
  union mask vs `WORDMARK` mask IoU ≥ 0.99.
- `responsiveness_tests.rs`, `motion_tests.rs`, `motion_flicker_tests.rs`, `brand_layout_tests.rs` and the README
  capture comparison stay green unmodified.

### 2.4 Round 2 refinements (plan evaluation round 2: APPROVED with N1–N8)

- **N1**: `[workspace.dependencies]` entry `soos-brand-reveal = { path = "crates/brand-reveal", version = "0.1.0" }`
  (`deny.toml` `wildcards = "deny"`).
- **N2**: the two white masks are rasterized on the first `Running` frame at the logo size of that frame (100 % of
  the logo square); later frames and window resizes only scale the meshes. Test: no texture upload after the first
  `Running` frame.
- **N3**: glint target = the main card of the opening tab, or the status banner of `render_status_banner` when it is
  shown instead; the driver records the target rect every frame and the glint follows it if it moves.
- **N4**: `toggle_switch` (`widgets.rs`) gains `reveal_knob: Option<f32>`; both callers (`header.rs`,
  `onboarding_view.rs`) pass `None` except the header switch during the reveal; the spring keeps its real target, so
  the knob does not jump when the reveal hands over at 8.20 s.
- **N5**: trails are a 7 px glow (`rgba(190, 215, 255, 0.16 · fade)`, star: `rgba(244, 184, 236, …)`) under a
  1.6 px white core (`0.9 · fade^1.5`); the centre glow radius is `26 · dot` px, additive blending; "any key" means any
  `Event::Key` press (bare modifiers do not skip).
- **N7**: the 16 extra angles per tip are clustered towards the tip (offsets `±(k/8)² °`, k = 1..8).
- **N8**: `RevealDriver::begin_frame(ctx, prefs, pending)` is the first call of `SoosApp::ui()` (input stripping,
  start/cancel, advance); `RevealDriver::paint(ctx, layout)` runs after `render_tour`. Skip tests press during
  `Waiting` and on the first `Running` frame.

## 3. PR 3 — web app (`crates/remote/assets`) (revision 2, after `AI/plan_evaluator_report.md` round 1: F1–F13)

Owner decision 4: a copy of V17 — the same sequence, timing, colours, laser trails, sheens, CRT switch-off, unfolding
star window and 3D settle — drawn on one `<canvas>`; owner answer Q2: step 13 = status-tile glint and state-line
sweep. The geometry and the timeline are the ones of `crates/brand-reveal` (PR 2), copied into `reveal.js` verbatim.

### 3.1 Loading and overlay (F1, F11, F12, F9)

- `index.html` gains exactly one tag, `<script src="reveal.js"></script>` (classic, not `defer`), as the **first child
  of `<body>`**, so the overlay exists before `app.js` (end of `<body>`) builds or paints anything. `style.css` is not
  changed. The CSP is unchanged (`script-src 'self'`).
- `reveal.js` returns at once, creating nothing, when: `matchMedia('(prefers-reduced-motion: reduce)').matches`, no
  2D canvas context, no `requestAnimationFrame`, no `Path2D` (feature detection, F5).
- Otherwise it creates one fixed full-viewport `<canvas>` (class `brand-reveal`, no id, `aria-hidden="true"`,
  `z-index` above the camera stage's 100), styled only through CSSOM property writes (`el.style.x = …`, never
  `setAttribute('style')` or `cssText`); `inset: 0` covers the safe areas. Splash colour from
  `prefers-color-scheme`: `#0047BB` light, `#101820` dark (the app's own theme). Re-layout on `resize`.
- Rendering is canvas only (F3): `Path2D` from the union contours, `clip()` for fills and sheens,
  `createLinearGradient` for the sheens, `lighter` compositing for trails; no SVG, no `innerHTML`, no element id.
  Draw order per frame: cover with the star window cut out, pink rim, contour lines, trails, fills, sheens, glow,
  step-13 effects. Backing store: `devicePixelRatio` capped at 2 and at about 4 megapixels (F10).

### 3.2 Input (F2, F13)

- While the overlay exists, window **capture** listeners for `pointerdown`, `pointerup`, `click`, `touchstart`,
  `touchend`, `keydown`, `keyup`, `wheel` call `preventDefault()` and `stopImmediatePropagation()`; the canvas has
  `touch-action: none`. The first `pointerdown`, `touchstart`, `keydown` (not a bare modifier) or `wheel` skips.
- After a skip the canvas is cleared and made transparent but **stays** and keeps swallowing `pointerup`, `click` and
  `keyup` until the gesture ends (the `click`, or 600 ms after the `pointerup`), so iOS never delivers the follow-up
  click to "Lock now" and Escape never reaches the tour (`tourKeydown`). Then everything is removed.

### 3.3 Step 12 on the web (F4)

- Blocks: a fixed selector list snapshotted once at 6.85 s (the visible top-level cards and `.stat-tile`), in document
  order; no `perspective` on an ancestor (it would become the containing block of the fixed camera stage).
- Each block gets `transform: perspective(1500px) translateZ(…) rotateX(…) rotateY(…)` with inline
  `transition: none` while tilted; angles from the block centre normalised by the viewport and clamped to the V17
  maxima (11° Y, 9° X). At the end, per block: clear `transform`, force a reflow, clear `transition` — no inline style
  is left, and the existing `@starting-style`, `.is-pending`, `.stat-star` turn and camera View Transition are untouched.

### 3.4 Fail-safe and lifetime (F5)

- Every frame runs in `try`/`catch`; any exception tears the overlay down at once.
- Time comes from the rAF timestamp / `performance.now()`, never `Date` (the Playwright fixture and the README
  capture freeze `Date`).
- Hard cap: a `setTimeout` of 12 s removes everything even if rAF stalls; `visibilitychange` to hidden, `pagehide` and
  a change of `prefers-reduced-motion` to `reduce` skip.
- Teardown removes the canvas, all listeners, the timers and every inline style it wrote.
- `reveal.js` never reads or writes app state, `Date`, the network, storage APIs, cookies or element ids.

### 3.5 Serving (checked by plan evaluation: fine)

`AssetId::RevealJs` with `include_bytes!` in `crates/remote/src/assets.rs`, route `GET /reveal.js` in
`crates/remote/src/routes.rs` (public like the other assets), `Content-Type: text/javascript`, the existing
`Cache-Control: no-store`; `nix/package.nix` already takes `crates/`. The push-only `sw.js` is unaffected.

### 3.6 Tests and captures stay deterministic (F7)

- `tests/browser/playwright.config.mjs` sets `reducedMotion: "reduce"` for every project, so the existing specs never
  see the reveal; `motion.spec.mjs`'s full-motion cases and the new reveal spec override it with `"no-preference"`.
- `scripts/capture_readme_web.sh` passes `--force-prefers-reduced-motion`, so README web captures never contain the
  reveal; documented in `Docs/README_ASSETS.md` and pinned by an invariant. No test-only branch in production code.

### 3.7 Contract migrations (F6), each keeping the original check for `app.js`, `style.css` and `index.html`

| Contract | File:line (evaluation) | Migration |
|---|---|---|
| RMO-S12 | `remote_motion_contract.rs` | asset set 11 → 12 (`reveal.js`); 30 element ids unchanged; still no `<style`, ` style=`, `view-transition` in `index.html` |
| S49 | `remote_brand_contract.rs` | exactly two `<script src>` tags: `reveal.js` first child of `<body>`, `app.js` last; still no inline script/style/handlers |
| S54 | `remote_brand_contract.rs` | fixed asset set gains `reveal.js` |
| RXB-S8 | `remote_cross_browser_contract.rs:1256` | 11 → 12 files; the scheme-ban list includes `reveal.js` |
| Fixture server | `tests/fixtures/mod.rs:316`, `readme_fixture_tests.rs:108` | serves `reveal.js` |
| RPW-S3 | `remote_playwright_contract.rs:62` | 5 → 6 spec files (`reveal.spec.mjs`) |
| Companion bans | `remote_companion_contract.rs:1073` (+ storage bans) | the `innerHTML`/`eval`/storage bans extend to `reveal.js` |
| Unchanged | RMO-S8, PTR-S9, camera bans | they read `app.js` only and stay as they are; the 2026-10-13 ADR line is not edited (UIM-S1 pins "eleven-file asset set"); the new ADR line records the twelfth file |

### 3.8 Tests (F8)

- New invariant module `tests/invariants/src/remote_brand_reveal_contract.rs`: served and embedded; the
  `crates/brand-reveal` contour strings and timeline constants appear verbatim in `reveal.js`; reduced-motion early
  return before any DOM write; no id, no `innerHTML`, no `Date`, no network, no storage, no `setAttribute("style")`, no
  `cssText`, no app-state access; capture listeners for every skip event; the 12 s hard cap; `aria-hidden`.
- Playwright `tests/browser/specs/reveal.spec.mjs` (chromium, firefox, webkit with touch): overlay present at about
  1 s and gone within 12 s; `#state` text correct while covered; tap and click on an enabled `#lock` during the reveal
  send no `POST /api/lock`; Escape with the tour open leaves it open and unseen; key skip; a MutationObserver sees
  nothing added under reduced motion; no inline style left on cards after the end; no console error.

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

## 5. Owner answers (2026-12-08, #709 comment 7521647813 and the PR 2 plan round)

- **Q1**: accepted — GUI step 12 uses the affine depth scale per card block (same timing, no keystone).
- **Q2**: accepted — web step 13 is only the status-tile glint and the state-line sweep.
- **GUI step 13**: the daemon switch (undetermined, then its real state) and the glint round the main card of the
  opening tab; Refresh and the row sweep only when the app opens on Profiles.
- **Brand marks in step 12**: they scale uniformly with their block (proportions kept).

## 6. Open questions for the owner (answered in section 5)

- **Q1** (GUI step 12): egui cannot draw a true perspective tilt of live widgets. Proposed: the same timing with an
  affine depth scale per block (no keystone). The alternative (render each card to a texture and warp it) costs a
  render target per card and is not proposed.
- **Q2** (web step 13): the web app has no daemon switch or Refresh button; proposed mapping is the status-tile glint
  and the state-line sweep only.
