# UI Motion — `soos-gui` and `soos-remote`

Normative motion specification for the desktop GUI (`crates/gui`, egui 0.35) and the phone web app
(`crates/remote/assets`). ADR "[2026-10-13] Motion System for soos-gui and soos-remote" in
`AI/DECISIONS.md`; GitHub #377 (PR 1 of #358); architect spec `AI/architect_spec_ui_motion.md`; tester
contract `AI/tester_contract_motion.md`; static invariants `tests/invariants/src/ui_motion_spec_contract.rs`
(matrix UIM1–UIM6).

**Amended on 2026-12-25** for the desktop app by ADR "[2026-12-25] New Interface of the soos App" (GitHub #920):
section 13 replaces, in `soos-gui` only, principles 1 and 2 of section 1 where it says so, the star of section 5, rows
G2, G3, G4 and G8 of section 7, the idle rule of section 9 and the start-up of section 12 from 8.0 s on. Everything
else applies unchanged, and the older text stays as the history of the web app and of the shared tokens.

This document is a specification. The motion lands in two pull requests: `feat/remote-motion`
(`style.css`, class hooks in `app.js`) and `feat/gui-motion` (GitHub #438: `theme.rs` tokens, `motion.rs`,
`motion/portal.rs`, animated widgets; walkthrough 234). A third, `test/ui-motion-owner-check`, records the
owner's device checks.

## 1. Direction

The owner's direction (2026-10-12): keep the soos brand (blue band, cards, pink star, big numerals)
and bring it to Notion/Linear-class polish with fluid, organic motion, without "AI slop".

Principles:

1. **Motion explains state; it never decorates.** Every animation answers "what changed, and where did
   it come from?". Nothing moves while the user is idle.
2. **Stay within the brand** (ADR 2026-10-06): flat colour blocks, 2 px borders, 20 px cards, system
   fonts. **Never**: gradients (except the existing `html` band split), glassmorphism, blur, glow,
   decorative or new shadows, neon accents, emoji icons, confetti, parallax, particles, web fonts,
   animation libraries, sound, haptics, bounce on everything.
3. **Compositor-friendly.** Animate `transform` (`translate`, `scale`, `rotate`) and `opacity`, plus
   colour cross-fades between existing role tokens. Never `transition: all`, never `width`, `height`,
   `top`, `left`, `margin`, `padding`. `box-shadow` is transitioned only where it already draws the
   2 px inset outline of secondary buttons; no new `box-shadow` is added.
4. **Fast in, faster out.** Exits run at 0.7 × the matching entry duration. Whole sections that are
   hidden disappear **instantly** (a hidden section never fades out while still showing stale content).
5. **One signature move**: the pink star (section 5).
6. **Security truth first.** Text, `aria-live` regions, `.state-*` classes, `data-state` and `disabled`
   are written synchronously, before or independently of any animation. Animation follows the
   confirmed state and never leads it; there is no optimistic "Unlocked". Animations never shorten,
   auto-confirm or hide a confirmation, and focus rings appear and disappear instantly.

## 2. Tokens

One set of names: kebab case in CSS (`style.css` `:root`), `SCREAMING_SNAKE` in
`crates/gui/src/theme.rs`, the same values (CSS durations in `ms`, Rust durations as `f32` seconds,
Rust easings as `[f32; 4]` cubic-bezier control points). `theme.rs` stays the single source of the
values once the GUI pull request adds them; the web mirrors them, as it already does for colours.

| CSS | Rust | Value | Use |
|---|---|---|---|
| `--t-fast` | `T_FAST` | `120ms` | hover, press-in, input border focus, control colours (unchanged) |
| `--t-short` | `T_SHORT` | `180ms` | switch track colour, small fades, banners in, button swaps |
| `--t-medium` | `T_MEDIUM` | `260ms` | section and card enter, tab indicator, state word, list items |
| `--t-long` | `T_LONG` | `380ms` | camera full-screen View Transition, status tile colour morph |
| `--t-spring` | `T_SPRING` | `400ms` | the duration paired with `--ease-spring` (spring settle time) |
| `--t-short-exit` | `T_SHORT_EXIT` | `126ms` | 0.7 × `--t-short` |
| `--t-medium-exit` | `T_MEDIUM_EXIT` | `182ms` | 0.7 × `--t-medium` |
| `--t-long-exit` | `T_LONG_EXIT` | `266ms` | 0.7 × `--t-long` (camera full screen closing) |
| `--t-stagger` | `T_STAGGER` | `30ms` | delay per list item; at most `STAGGER_MAX_ITEMS` = 6 items (≤ 150 ms of delay) |
| `--t-pending` | `T_PENDING` | `1200ms` | one quarter turn of the pending star |
| `--ease-standard` | `EASE_STANDARD` | `cubic-bezier(0.2, 0, 0, 1)` | default; colour cross-fades; tab indicator |
| `--ease-enter` | `EASE_ENTER` | `cubic-bezier(0.16, 1, 0.3, 1)` | elements appearing |
| `--ease-exit` | `EASE_EXIT` | `cubic-bezier(0.4, 0, 1, 1)` | elements leaving |
| `--press-scale` | `PRESS_SCALE` | `0.98` | pressed buttons (the existing value; #358 suggested 0.97) |
| `--rise` | `RISE_PX` | `6px` | cards and sections entering (translate from below) |
| `--slide` | `SLIDE_PX` | `8px` | banners entering |
| `--star-turn` | `STAR_TURN_DEG` | `45deg` | the signature star turn |

`--ease-spring` (section 3) is a curve, not a duration: it is always paired with `--t-spring`.

## 3. Spring

Owner decision (2026-10-13): light overshoot, **at most 4 %**.

| Parameter | Value | Note |
|---|---|---|
| `SPRING_STIFFNESS` | `400.0` | k, on a normalized unit span |
| `SPRING_DAMPING` | `30.0` | c |
| `SPRING_MASS` | `1.0` | m |
| natural frequency | 20 rad/s | ωn = √(k/m) |
| damping ratio | 0.75 | ζ = c / (2√(km)) |
| overshoot | 2.84 % | exp(−ζπ / √(1−ζ²)), peak at about 237 ms |
| settle time | 400 ms | within 0.1 % of the target from then on = `T_SPRING` |

Step response from rest (unit step): `x(t) = 1 − e^(−ζωn·t) · (cos ωd·t + (ζωn/ωd) · sin ωd·t)`, with
ωd = ωn·√(1−ζ²) ≈ 13.229 rad/s. The 1.16-point margin to the 4 % bound absorbs sampling and rounding.

**CSS.** `--ease-spring` is `x(t)` sampled over `T_SPRING` and simplified to 22 stops (maximum error
below 0.005, peak 1.0271):

```css
linear(0, 0.0063 1.5%, 0.0263 3%, 0.0595 4.8%, 0.1065 6.6%, 0.1522 8.2%, 0.2104 10%, 0.4504 16.9%, 0.5562 20.1%, 0.6552 23.4%, 0.7391 26.6%, 0.8083 29.6%, 0.8658 32.8%, 0.9136 35.9%, 0.9524 39.3%, 0.9829 42.9%, 1.0052 46.8%, 1.0197 51%, 1.0271 55.9%, 1.0269 63.8%, 1.0085 84.4%, 1)
```

Fallback for engines without `linear()`: `cubic-bezier(0.37, 0.73, 0.1, 1.15)` (least-squares fit, peak
about 1.030, maximum error about 0.04). `style.css` declares the fallback once in a top-level `:root`
and the `linear()` value once inside `@supports (transition-timing-function: linear(0, 1))` in a
`:root` rule (one at-rule level, parseable by the brand contract). A custom property is not validated
where it is declared, so without the `@supports` gate an engine that does not know `linear()` would
drop the whole `transition` declaration; with it, that engine gets the fallback. A spring curve is used
on `transform` only, never on `opacity` or colour.

**GUI.** `motion.rs` advances `(value, velocity)` toward the target with the **closed-form** solution of
the same damped oscillator over each frame's `dt` (exact and frame-rate independent; no Euler drift):

- `dt` comes from egui's `stable_dt`, is clamped to `[0, MAX_MOTION_DT]` (0.05 s); `NaN` or negative is
  0, `+inf` is 0.05 s. A long stall therefore never makes a value jump.
- A non-finite target is ignored; a non-finite state snaps to the target. Output is always finite.
- `settled()` holds when |target − value| ≤ `SPRING_SETTLE_EPSILON` (0.001) × span and |velocity| ≤
  `SPRING_SETTLE_VELOCITY` (0.1) × span per second; span is |target − value| at the last retarget (a
  zero span is settled at once). A settled spring snaps exactly to its target.
- Retargeting mid-flight keeps the velocity, so a switch toggled twice reverses smoothly. Retargeting
  to the target it already has is a no-op, so a widget that retargets every frame still settles and
  stops repainting.
- At 30, 60 and 144 Hz the state settles within 450 ms with an overshoot of at most 4 % (checked by
  `test_uim_s3_spring_and_easing_mathematics` now and by `motion_tests.rs` later).

## 4. Choreography

- **Order**: state text first (same frame), then colour (`--t-short`/`--t-medium`, standard easing),
  then position or rotation (`--ease-enter` or the spring). Nothing waits for an animation to finish.
- **Distance**: small. Entries rise `--rise` (6 px) or slide `--slide` (8 px); nothing crosses the screen.
- **Stagger**: lists and card groups enter `--t-stagger` (30 ms) apart, at most 6 items; items beyond
  the sixth enter with the sixth. First render only, never on refresh polls.
- **Exits**: transient elements (banners, button swaps) leave at 0.7 × entry with `--ease-exit`; whole
  sections hide instantly.
- **Concurrency**: one animation per property per element. A new state interrupts the running
  transition from its current value (CSS transitions and the GUI spring both do this).
- **Loops**: only the pending star (section 5), and only while a request is in flight.

## 5. Signature move: the pink star

- **Angle**: the star (web `.stat-star`, GUI `brand::paint_star`) is at 0° in every state except a
  **confirmed** state that lowers protection (web: `unlocked`; GUI: daemon `Inactive`), where it is
  turned `--star-turn` (45°). It moves between the two on the spring (`--t-spring`, `--ease-spring`).
  The state angle uses the CSS `rotate` property and the pending loop animates `transform`, so the two
  compose instead of fighting over one property. Web hook: `.stat-tile[data-state="unlocked"] .stat-star` — the `data-state` attribute
  `app.js` already sets synchronously. No new `:has()` selector is added: RXB-S7 pins exactly five.
- **Pending**: while an action waits for its answer, the star turns a quarter turn per `--t-pending`
  (1.2 s, standard easing): a calm tick, not a spinner. It replaces `egui::Spinner` in
  `camera_status.rs` and in the former header. Web: the loop is scoped to `.is-pending`, set when `app.js` sets
  `lockRequestedAt` / `unlockRequestedAt` (for unlock, after the passkey assertion, never during
  `window.confirm` or the passkey sheet) and cleared with it, so it lasts at most `LOCK_CONFIRM_UI_MS` /
  `UNLOCK_CONFIRM_UI_MS` = 5000 ms, within WCAG 2.2.2's 5 s limit.
- **Meaning**: the star is decorative (`aria-hidden`). The words remain the only statement of the state.
- **Reduced motion**: the star sits at its final angle at once and the pending loop does not run.

## 6. Web components (`feat/remote-motion`)

> **The phone page has its own choreography since GitHub #921: section 14.** The table below is what the page did
> before. What it says about truth, tokens, View Transitions and missing browser features still holds.

All motion lives in `style.css`. `app.js` may only toggle classes and call a feature-detected
`document.startViewTransition`; no `.animate(`, no Web Animations API (its CSP status under
`style-src-attr` is unclear), no `requestAnimationFrame` style writes, no `.style.`, no `cssText`, no
animation library, no new asset, no CSP change, no new element id.

| # | Component | Motion | Hook |
|---|---|---|---|
| W1 | Status tile | state word re-enters (opacity 0.4 → 1 and 4 px rise, `--t-medium`, `--ease-enter`) when the `.state-*` class changes (one keyframe name per state class, so an identical class rewrite on a poll replays nothing); dot and tile colours cross-fade `--t-medium`; star turn (section 5) | existing `.state-*`, `data-state` |
| W2 | `Lock now` / `Unlock now` | press-in `scale(var(--press-scale))` in `--t-fast` standard; release on the spring; background and outline colours `--t-fast`; `.is-pending` shows a 16 px star after the label (CSS `clip-path: path()` of the star mark, `currentColor`), so the label never moves | new `is-pending` on `#lock` / `#unlock` and `.stat-tile` |
| W3 | Unlock confirmation | none: the confirmation is the native `window.confirm`, which cannot be animated and stays native; the #358 dialog item does not apply | — |
| W4 | Sections and cards revealed from `[hidden]` (login, alerts, notifications, enroll, camera) | `@starting-style` entry: opacity 0 and `translateY(var(--rise))` → rest, `--t-medium`, `--ease-enter`; hiding is instant | existing `[hidden]` |
| W5 | Banners | coverage banner enters with `--slide` and a fade (`--t-short`); `.alerts-attention` cross-fades the summary to the danger banner (`--t-medium`) and nudges it once (two cycles of ±3 px `translateX`, `--t-medium` each, never infinite) | existing `.alerts-attention`, `[hidden]` |
| W6 | Alert history and device lists | staggered fade-up of the first 6 items, first render only | new `stagger-once` on the list, set for the first render after its section becomes visible and removed on the next render |
| W7 | Notifications card ("notifications toggle") | the card keeps **no switch** (brand ADR); the Enable/Disable button swap fades in the newly shown button (`--t-short`); `#push-state` text changes at once | existing `[hidden]` |
| W8 | Camera full screen | CSS overlay path only (no element fullscreen, e.g. iPhone): the class change runs inside `document.startViewTransition`; `::view-transition-group(camera-stage)` grows over `--t-long` (`html.camera-lock`) and shrinks back over `--t-long-exit` (`html:not(.camera-lock)`), standard easing. Browsers with element fullscreen keep their own animation (no View Transition, so `requestFullscreen` stays in the tap's activation) | existing `camera-full`, `camera-lock` |
| W9 | Enrollment code input | border colour `--t-fast`; the focus ring itself appears instantly | — |

View Transition guard (W8), as one helper in `app.js`:

```js
// Presentation only. The caller writes `cameraFull` first; `apply` reads the CURRENT flag
// (never a captured argument), so a quick exit and re-entry cannot leave a stale overlay.
function withViewTransition(apply) {
  const reduce = typeof window.matchMedia === "function"
    && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (reduce || typeof document.startViewTransition !== "function") {
    apply();
    return;
  }
  try {
    const transition = document.startViewTransition(apply);
    // A skipped transition rejects these promises: never leave them unhandled.
    [transition.ready, transition.updateCallbackDone, transition.finished].forEach(function (p) {
      if (p && typeof p.catch === "function") {
        p.catch(function () {});
      }
    });
  } catch (_) {
    apply();
  }
}
```

An exit caused by the view ending (`endCameraView`, an error, a stall) applies the classes directly,
without a transition.

**Implementation** (`feat/remote-motion`, GitHub #433; spec `AI/architect_spec_remote_motion.md`;
invariants `tests/invariants/src/remote_motion_contract.rs`, matrix RMO1–RMO13). W1 uses one keyframe
per state class (`soos-state-locked` … `soos-state-unknown`, a single `from` step, so the muted states
end at their own 0.7 opacity). W2 and the tile star share `soos-pending-turn`; `app.js` sets
`is-pending` through one helper, `syncPending()`, called after every write of `lockRequestedAt` /
`unlockRequestedAt`. W4, W5, W7 and the tour card share the single `@starting-style` block; the revealed
cards declare no rest `transform`, which would make them the containing block of the fixed full-screen
camera stage. W6 delays items 2–5 by 1–4 × `--t-stagger` and the sixth onwards by 5 ×. W8:
`applyCameraFull()` writes the classes from the current flag; the tap, the close button and Escape
animate the overlay exit (`exitCameraFullscreen(true)`), the view ending and the browser's own
fullscreen exit do not.

The camera snapshot a View Transition takes is the browser's own rendering of the already visible
page, unreadable by script and discarded after the transition: no frame is captured, blurred, cached,
stored or logged for an effect. The battery is a text line (there is no level bar to animate) and the
page has no loading skeleton: neither gets motion.

**Progressive enhancement** (ADR 2026-10-13 "Browser Support Policy for the `soos-remote` Web App":
feature detection only, no polyfill, no User-Agent logic). Every motion feature falls back to today's
instant change:

| Feature | Without it |
|---|---|
| `linear()` | `--ease-spring` keeps the `cubic-bezier` fallback (`@supports` gate) |
| `@starting-style` (not yet Baseline widely available) | sections and items appear instantly |
| View Transitions (`startViewTransition`) | the overlay switches instantly (`withViewTransition` calls `apply()`) |
| `clip-path: path()` | the pending star in the button is not drawn; the button stays disabled with its label |
| `transition-behavior: allow-discrete` | not used: exits are instant by design |

## 7. GUI components (`feat/gui-motion`)

| # | Component | Motion |
|---|---|---|
| G1 | `motion.rs` | pure helpers: `SpringState` (section 3), `cubic_bezier(points, t)` (t clamped; f(0) = 0, f(1) = 1), `MotionPrefs`, `resolve_motion_prefs`; state stored as `Copy` data in egui temp storage |
| G2 | Header daemon switch | thumb on the spring (retargetable), track colour cross-fade `T_SHORT` standard (replaces the fixed 0.15 s); busy: the pending star replaces the `egui::Spinner`; the authorization text stays visible |
| G3 | Tabs | a pill indicator slides between tabs (`T_MEDIUM`, `EASE_STANDARD`); labels change colour `T_FAST` |
| G4 | Cards and stat tiles | on a mode or tab change, cards fade in and rise `RISE_PX` (`T_MEDIUM`, `EASE_ENTER`), staggered `T_STAGGER`, at most 6; a stat tile whose caption or em dash / value presence changes fades its value in over `T_SHORT`, but only when the previous content had been on screen for at least 2 × `T_SHORT`: a change during a running fade never restarts it and a change sooner after a fade is drawn at once, so a caption flickering with face detection is fully opaque at most `T_SHORT` after the first change (`motion::fade_in_on_stable_change`); live numeric updates under the same caption are drawn at once (never counted up, never faded at camera rate) |
| G5 | Banners | enter with a fade and `SLIDE_PX` (`T_SHORT`, `EASE_ENTER`), leave in `T_SHORT_EXIT` (`EASE_EXIT`); a kind change cross-fades the colours; nothing auto-dismisses (there is no toast component and none is added) |
| G6 | Progress bar | the fill eases toward its target in `T_MEDIUM` with `EASE_STANDARD` (replaces the fixed 0.25 s) |
| G7 | Camera status card (`camera_status.rs`) | a new banner state is drawn on the frame it arrives (security truth first: the previous text is never kept on screen); an Info state fades in over `T_SHORT`, its title colour cross-fading from the previous severity's colour, while a Warning or Error is drawn at full opacity in its own colour on that frame (a problem is never faded in); the pending star replaces the spinner of Info states |
| G8 | Star tiles | turn 45° with the spring when the confirmed daemon state changes (section 5) |
| G9 | Face overlay | **no motion**: boxes, landmarks and the live/spoof colours (`FACE_LIVE`, `FACE_SPOOF`) are drawn from the latest detection on the same frame, never interpolated |
| G10 | egui windows and popups | the built-in fade with `Style::animation_time` = `T_SHORT`; their existing shadows are unchanged and no shadow is added |

## 8. Reduced motion

Reduced motion is mandatory on both surfaces (WCAG 2.2 SC 2.3.3; Apple HIG "make motion optional").

**Web** — the user's `prefers-reduced-motion` setting:

- The single `@media (prefers-reduced-motion: reduce)` block of `style.css` (S48 still finds exactly
  one) sets `animation: none !important` on every element, removes every transform transition and
  stagger delay, and keeps only opacity and colour cross-fades of at most `--t-fast`. The only literal
  duration allowed outside `:root` is `0s` inside that block.
- `@starting-style` entries keep only the opacity fade; the star sits at its final angle; the pending
  loop does not run; `startViewTransition` is skipped (`withViewTransition`).
- As implemented (`feat/remote-motion`), the universal rule of that block is `transition: none
  !important; animation: none !important;`: no fade remains at all, the strict end of the `--t-fast`
  ceiling above (the feature-tour invariant PTR-S8 pins `transition: none !important`).

**GUI** — owner decision 4 (2026-10-13). `MotionPrefs { reduced: bool }` is resolved in this order:

1. `--reduce-motion` (a `soos-gui` command-line switch) → reduced;
2. `SOOS_REDUCE_MOTION`: `1` → reduced, `0` → full motion (overrides the desktop), any other value
   (or more than 8 bytes) is ignored;
3. the XDG desktop portal, `org.freedesktop.portal.Settings.ReadOne` (fallback `Read` for portal
   version 1): `org.freedesktop.appearance` / `reduced-motion` (`u32`: 1 = reduce, 0 = no preference),
   then `org.gnome.desktop.interface` / `enable-animations` (`false` → reduced);
4. default: full motion.

The portal is read **once at start-up** on a background thread through zbus (the workspace builds zbus
with its `tokio` feature, so that thread runs its own current-thread runtime; the UI thread never
does), under one overall deadline of **200 ms** (`PORTAL_READ_DEADLINE_MS`). No session bus, no portal,
an error, an unexpected type, the deadline, or a disconnected channel (the reader thread ended or
panicked) means "no preference" (full motion), with no retry. Because the workspace zbus has no
blocking API, `feat/gui-motion` adds `zbus` and `tokio` as direct dependencies of `soos-gui` (both
already in `Cargo.lock`; no new crate enters the lockfile). This widens the "two crates only" D-Bus rule to
a read-only session-bus portal exception for `soos-gui` (one connection on the reader thread, only
`org.freedesktop.portal.Settings.ReadOne` / `Read` on `org.freedesktop.portal.Desktop` for the two keys
above, no object server, no well-known name, no signal match); `feat/gui-motion` migrates the PAU17
invariant (`presence_unlock_contract::test_pau_zbus_is_used_only_by_the_daemon`) as recorded in the ADR
and `AI/tester_contract_motion.md`. The UI
thread only polls a channel (`try_recv`) and never blocks. Until the answer arrives (at most 200 ms)
the GUI treats motion as reduced, so a user who asked for reduced motion never sees a first animation.
A desktop setting changed while the GUI runs applies at the next launch (a live `SettingChanged`
subscription is a follow-up).

When reduced: every motion helper returns its target on the first frame, `Style::animation_time` is 0,
the pending star is static, and colour changes are instant.

## 9. egui repaint and CPU budget

- **Idle = zero motion repaints.** Once every animation has settled, motion code requests no repaint;
  frames come only from the existing camera and poll cadences. `crates/gui/tests/it/responsiveness_tests.rs`
  stays green unmodified.
- **Interactive transitions** call `request_repaint()` once per frame only while unsettled
  (display rate, vsync-capped), and stop on the frame they settle.
- **Ambient loop** (the pending star) uses `request_repaint_after` with 33 ms (`AMBIENT_REPAINT_MS`,
  at most 30 Hz).
- **Per frame**: O(1) work per animated widget, no allocation in `motion.rs`, no blocking I/O, no
  process spawn, no lock held across a frame.
- Tests never assert wall-clock CPU time (CI runners vary); the frame-time check (no visible dropped
  frame at 60 Hz during the tab and state-tile transitions, GNOME Wayland and X11) is an owner row.

## 10. Out of scope

- The GUI **dark variant** (owner decision 5): out of scope, a separate issue later. The web app's
  existing dark variant uses the same motion unchanged.
- New features, routes, settings, components or data (no toast system, no custom confirmation dialog).
- Any change to PAM, the daemon, IPC, the camera pipeline or the CSP.
- Native apps, the lock-screen widget, README imagery, sound and haptics.
- A visual-regression harness and the `crate:remote` label (decided in the later pull requests).

## 11. Prototype and owner approval

`Docs/prototypes/ui_motion_prototype.html` is a static, self-contained page (inline CSS and script, no
network request, no image, no font file, brand colours from `crates/gui/src/theme.rs` only, the star
and wordmark vectors already published in `crates/remote/assets/index.html`, a flat camera
placeholder). Open it in any browser (`xdg-open Docs/prototypes/ui_motion_prototype.html`). It shows
the token sheet with the three spring curves, a phone mock of the web app (W1–W8) and a desktop mock of
the GUI (G2–G8, the GUI spring run by the same closed-form equations as `motion.rs`), with a
**Reduce motion** toggle (initialised from `prefers-reduced-motion`) and a **Slow ×4** review toggle.
Prototype-only liberties (inline `<style>`/`<script>`, a script spring writing `transform`) are not
allowed in the product, where the CSP and the rules of section 6 apply.

Owner decision 3: the owner approves this prototype (matrix row **UIM7**) before `feat/remote-motion`
and `feat/gui-motion` merge.

## 12. Start-up brand reveal (ADR 2026-12-07)

> **`soos-gui` only since GitHub #921.** The phone page starts with the curtain of section 14.2; the rules of 12.1 on
> truth, skipping, reduced motion and the 12 s cap are kept there.

ADR "[2026-12-07] Start-Up Brand Reveal (V17 "Pinwheel Exit") in soos-gui and the soos-remote Web App" in
`AI/DECISIONS.md` (GitHub #709, owner decisions 1 to 5 of 2026-12-07); architect spec
`AI/architect_spec_brand_reveal.md`; prototype `Docs/prototypes/brand_reveal_prototype.html` (opens on V17;
`?v=17&clean=1` hides the review controls, `?t=<seconds>` freezes one instant, `?dark=1` shows the app's dark
theme); matrix BRV1–BRV12. This section is the only exception to principles 1 and 2 of section 1 and to the
distance rule of section 4: the glow trails, the two sheens (gradients), the 2D canvas, the window-crossing zoom
and the 3D tilt below are allowed **inside the reveal only**. Every other rule of this document still applies.

### 12.1 Behaviour

- **When**: once per launch of `soos-gui` and once per load of the web app, before the first interaction;
  never replayed during a session. On the web, `reveal.js` runs once per load: a page restored from the
  back-forward cache replays nothing (no `pageshow` handler), and `pagehide` ends a running reveal.
- **Skip**: a click, a tap or any key ends the reveal on that frame and shows the settled app (no fade); on the
  web, the page becoming hidden (`visibilitychange`) ends it the same way.
- **Truth first**: the app is built and its state written underneath from the first frame; the reveal is an
  `aria-hidden` overlay that captures pointer input only to skip. It never delays, hides or replaces a security
  state, a banner or a confirmation; a state change during the reveal is already in the app it opens onto.
- **Reduced motion**: with `prefers-reduced-motion: reduce` (web) or a reduced `MotionPrefs` (GUI, section 8)
  the reveal does not run at all. The GUI starts it only once the preference is resolved (at most 200 ms after
  start), never on a provisional "full motion".
- **Budget**: the reveal repaints every display frame while it runs and stops on its last frame; afterwards the
  idle and per-frame rules of section 9 apply unchanged. No allocation per frame in the GUI timeline. The GUI
  pauses the reveal while its window is minimised or occluded (repaint at most every 100 ms) and ends it like a
  skip after 12 s of visible wall-clock time, so a slow or stalled renderer never keeps the overlay up.
- **Window only**: everything is drawn inside the app window, clipped to its rounded corners. The splash colour is
  the window's own theme: `#0047BB` (light), `#101820` (dark).

### 12.2 Timeline

Times are wall-clock seconds from the start. The intro (steps 1 to 7) plays its timeline at 1.25× speed; the
values below are already wall-clock. `ease` is the cubic in-out curve, `expo` the exponential out curve, `cubic`
the cubic out curve.

| Step | From | To | What |
|---|---|---|---|
| 1 | 0.00 | 0.88 | Plain splash colour (the laser tips are invisible; tracing starts from the wordmark centre) |
| 2 | 0.88 | 2.72 | Wordmark contours unroll both ways from the centre (`ease`), each front leaving a short neon trail |
| 3 | 2.40 | 3.20 | Wordmark fill fades in (`ease`); the contour lines fade out 2.72–3.36 |
| 4 | 3.12 | 4.00 | Pink sheen crosses the wordmark left to right |
| 5 | 3.52 | 4.72 | Star contours traced from the centre (`ease`), pink trails |
| 6 | 4.48 | 5.20 | Star fill fades in; white sheen crosses the star 5.04–5.76 |
| 7 | 0.00 | 5.92 | Whole logo eases from 90 % to 100 % size (`cubic`) |
| 8 | 6.40 | 6.86 | Wordmark switches off: height to 1.2 % (`ease`, 0–0.28 s), then width to 0 (0.24–0.46 s) |
| 9 | 6.58 | 6.85 | Star winds back to −10° (`cubic`) |
| 10 | 6.85 | 7.20 | Star unfolds its two missing blades from the centre (`cubic`): four blades, equal rims |
| 11 | 6.85 | 8.00 | Star turns to +125° (`ease`) while scaling 1 → 40 (`40^(p^2.1)`); the window onto the app grows inside it from 0 and trails the star by a constant margin (thin rim, 2 px pink curved edges only, fading 7.25–7.70) |
| 12 | 6.85 | ≈8.6 | App cards settle: each card block starts 90 px deep, tilted towards the window centre (up to 11° about Y, 9° about X), and comes forward flat (`cubic`), outer blocks last; no in-plane rotation, brand marks keep their proportions (they scale only uniformly, with their block). `soos-gui` has no perspective on live widgets: the depth is a uniform scale `1500 / (1500 + 90·k)` about the window centre (owner answer Q1) |
| 13 | 7.85 | 9.30 | Start-up details: the daemon switch, drawn undetermined (no knob) until 7.85, eases into its real state — never "on" when the daemon is not active, never "off" when it is (7.85–8.20); a laser glint runs round the main card of the opening screen (8.15–9.30); where the opening screen has them, Refresh turns once (8.00–8.65) and a load sweep crosses the first table row (8.25–8.95). `soos-gui` opens on Live Model Diagnostic: switch and glint only (owner answer of 2026-12-08). The web app: status-tile glint and state-line sweep only (owner answer Q2) |
| — | 9.50 | — | End: the app is settled; nothing moves any more |

### 12.3 Drawing rules

- **Geometry**: the wordmark and the star are the published brand vectors (the unions "S + O" and "O + S" of the
  wordmark, so no inner seam is traced); the logo occupies 60 % of the window's shorter side.
- **Laser**: contour lines 1.6 px; trails of 34 samples behind each front, a 1.6 px white core (opacity up to
  0.9) over a 7 px glow (`rgba(190, 215, 255, 0.16)` on the wordmark, `rgba(244, 184, 236, …)` on the star).
- **Window**: the four-blade star cut-out reveals the real app; only its curved edges carry the pink rim, the
  straight edges through the centre never draw a line; cut-outs are filled and stroked so no hairline survives.
- **3D**: perspective 1500 px about the window centre; only `translateZ`, `rotateX`, `rotateY` on whole blocks.

## 13. The new interface of `soos-gui` (ADR 2026-12-25)

ADR "[2026-12-25] New Interface of the soos App" in `AI/DECISIONS.md` (GitHub #920); the look is in
`Docs/UI_DESIGN.md`; prototype `Docs/prototypes/desktop_interface_prototype.html`; matrix DUI1 to DUI128. The drawings
are in `soos-scene` (`Docs/SCENE_CRATE.md`), the shell in `crates/gui/src/interface/`.

### 13.1 What stays above everything

1. **Truth first** (section 1, principle 6) is unchanged. A state is written before any movement starts and no movement
   leads it.
2. **A warning does not move.** Notices, the "service paused" sentence over the picture and the message of a camera
   problem are drawn whole, at their place, on the first frame, also in the middle of a change of page or of the
   start-up. Nothing fades them in and nothing covers them. A tile that holds a warning or a refusal (a value in the
   amber or in the wine colour) stands whole with it: `Page::tile_that`. When another section of Settings opens, a group
   that holds a warning is there at once and at its place, and the section that leaves is not drawn over it; the page of
   the tour with the switches does the same. The note beside a setting that is closed says why its switch does not
   answer; it belongs to its row and moves with it.
3. **The picture and the face never move.** The camera picture keeps its place when the page changes between Live and
   Enrollment; the box, the points and the colours over a face are the ones of the frame on screen (row G9).
4. **Reduced motion** removes every movement of this section: no start-up, a still cascade, a plain change of page,
   pipes and relief in their final state.

### 13.2 Movements

| # | Event | Movement |
|---|---|---|
| N1 | At rest | the light of the cascade runs slowly down the bands, for ever; the glass of the tiles follows it. The two waves share no short period, so no loop shows |
| N2 | Change of page ("Fondu") | 0.28 s. Over `x` from 0 to 1: the old text leaves over 0 to 0.34, the new glass arrives over 0 to 0.6, the new text over 0.30 to 1, the old glass leaves over 0.55 to 1. The glass never disappears. The picture and the avatar, shared by Live and Enrollment, do not move. A second change during the first starts from what is on screen |
| N3 | Tab | the pill of the opened tab fades in at its place (0.2 s); it does not slide |
| N4 | Section of Settings | the marker slides to the section (0.36 s); the old page leaves in 0.17 s over 18 design pixels; after 0.06 s the title, then each group as one block, arrive in 0.38 s, 0.038 s apart, over 26 design pixels, in the direction of the list, curve `cubic-bezier(0.22, 1, 0.36, 1)` |
| N5 | Switch, button, menu, dialog | `T_SHORT`, `T_FAST` and the easings of section 2 |
| N6 | Message | shown for 3.6 s after an action really succeeded, then it leaves. A failure is a notice, never a message |
| N7 | Score relief | one point every 220 ms, 64 points; the figure is refreshed every 330 ms at most and is held while the reading moves by less than 0.8 point; when the face goes, everything goes at once; when no new reading has come for 1 s, the score goes as well and the tile says so |
| N8 | Pipes of the enrolment | one pipe stands up per sample the session holds, on a spring; four samples that come together stand up 0.09 s apart |
| N9 | Avatar | follows the measured pose with `1 - exp(-16 dt)`; its eyes do not move |

How the rows of section 7 stand in the new interface:

| Row | Now |
|---|---|
| G2 | the knob of every switch rides the spring and the colour of its track crosses in `T_SHORT` (`interface/controls.rs`). The switch of the bar became the menu of the service; while an administrator prompt is open, a dialog says so beside the pending star (`interface/dialogs.rs`) |
| G3 | replaced by N3 |
| G4 | the cards arrive with N2. The words of the score fade in over `T_SHORT` when the tile begins to speak of something else (another person, no face), with `motion::fade_in_on_stable_change`, so a face that comes and goes at the rate of the camera never leaves them faint. "Refused" is a warning: it never fades |
| G5 | a notice stands at once and leaves at once (13.1, rule 2) |
| G6 | replaced by N8 |
| G7 | unchanged, but for the pending star, which the card (`interface/feed.rs`) does not draw: it fades in over `T_SHORT` only for a camera on its way; a problem, and a card with a way out, stand whole on their first frame |
| G8 | the star tile is gone; the state of the service is the colour of the line under the logo, written whole on the first frame that knows it |
| G9, G10 | unchanged |

Rows N1 and N6 are the two exceptions to section 1, principle 1 ("nothing moves while the user is idle"), and to row
G5 ("nothing auto-dismisses"). Gradients, glass and the soft shadow of a tile are the exception to principle 2; the
other prohibitions of that principle stay: no neon, no emoji, no confetti, no parallax, no particle, no animation
library, no sound, no haptics.

**The drawn phone** rises and leaves in 0.7 s on `cubic-bezier(.22,1,.36,1)`, 0.07 s after the pointer arrives and 0.28 s
after it leaves, so that a pointer that only crosses it moves nothing. With reduced motion it is there at once.

### 13.3 Start-up, "Orgue"

Steps 1 to 11 of section 12.2 are unchanged up to 8.0 s: the wordmark, the star and its opening. Steps 12 and 13 are
replaced, in `soos-gui`, by:

| Time (s) | What happens |
|---|---|
| 6.5 + 0.03 x (6 - band) | behind the star, the light pours down each band of the cascade in 1 s, the centre column first |
| 7.6 to 8.4 | seven organ pipes of light rise, mirrored, each at its own moment and height |
| 7.95 to 9.35 | the sky glides to its colours at rest |
| 8.35 to 9.15 | the pipes melt into the bands |
| 8.48 + 0.24 d | each tile arrives in 1.25 s, glass first, then its text; `d` is the distance of its middle to the middle of the window, divided by half its width |
| 8.6 | the bar comes down in 1.1 s |
| 9.4 to 9.9 | the status line draws itself in the colour of the real state |
| 10.0 | the start-up is over. Its last picture is the first one of the page: nothing jumps |

- **A warning ends it.** The start-up ends at once, like a skip, when the camera is being viewed remotely, the alarm
  went off, the developer store is in use, the camera has a problem or an action failed, whether this is known before
  the first frame or in the middle. A service that is stopped does not end it: its sentence over the picture stands
  whole from the first frame of the page, and the status line has its colour.
- Everything of section 12.1 stays: once per launch, any click or key skips it and is not given to the page, reduced
  motion never starts it, 12 s of visible time at most, no texture left behind. "Play now" in Settings plays it again
  and is the only way to see it twice; while a notice is on screen or the camera has a problem it would end at once,
  so the row says which one instead of the button. The preference "Opening animation" turns it off.
- The first-run tour waits for its end.

### 13.4 Repaint budget

- The cascade is the one thing that moves at rest: at most 20 pictures per second, asked with `request_repaint_after`,
  only while the window has the focus and is visible. Without the focus, minimised or covered, it stands still.
- On Live and Enrollment the pictures of the camera carry it; no other frame is asked for.
- On Profiles and Settings the analysis stops and the camera is not asked for pictures, so its light goes off.
- Every other movement asks for frames only until it has arrived, as in section 9.
- A drawing allocates nothing after its first frame (tested in `soos-scene`).

## 14. The phone page (GitHub #921)

ADR "[2026-12-25] New Interface of the Phone Page" in `AI/DECISIONS.md`; spec `AI/architect_spec_phone_interface.md`
(formulas in its Annex B); prototype `Docs/prototypes/phone_app_prototype.html`; matrix PHI1–PHI11 and BRV8–BRV11. It
replaces, for the web app only, the choreography of section 6 (W1 to W7 and W9) and the reveal of section 12.

### 14.1 What stays above everything

1. **Truth first** (section 1, principle 6). The state, its colour and `disabled` are written before any movement, and no
   movement leads them: the bands of the monitor move after the PC has answered.
2. **At rest nothing moves.** No frame is asked for, no timer beyond the one of each second. The cascade of the
   background is a still picture once the start-up is over.
3. **One file draws.** `scene.js` holds every drawing, every frame and every style written by script, in two marked
   parts. `app.js` has no `.style.`, `.animate(` or `requestAnimationFrame`: it writes data attributes and classes, and
   calls the few functions of `window.soosScene`. The Content Security Policy is unchanged.
4. **Reduced motion** removes every movement: no start-up, plain changes, every drawing still there, still. A change to
   reduced motion during the start-up ends it at once.
5. **A missing piece never blocks.** Without the animation interface, without a canvas or without its memory the page is
   the same page, plain.

### 14.2 The curtain

Every load starts with it, over the screen that comes first (PC, sign in, link). Seconds:

| From | To | What |
|---|---|---|
| 0.15 | 0.60 | the logo fades in, at 42 % of the height and 1.58 times its size. It is the logo of the header: nothing is swapped |
| 0.20 | 1.45 | the light climbs in the shut bands, from the centre outwards, 0.06 later for each band |
| 1.05 | 2.60 | the bands fall into the curves of the cascade |
| 1.10 | 2.25 | the logo flies to its place |
| 1.85 | ≈ 3.5 | the tiles appear, glass first, their text 0.22 later, 0.15 apart; the bar follows the last tile |
| 2.40 | 3.00 | the line under the logo |

A touch, a key or the wheel ends it, and that gesture reaches nothing under it: not a button, not the tour that opens
afterwards. A modifier alone does not skip, and a shortcut keeps its own action. One clock drives everything and a slow
frame counts for 0.12 s at most: a stall delays the end, never cuts it. `REVEAL_HARD_CAP_S` (12 s) ends it on the real
clock. It never plays with reduced motion, on a hidden page or on a return from the history, and it removes everything
that it added. When the answer of the PC changes the screen under it, it ends at once.

### 14.3 Movements

| # | Event | Movement |
|---|---|---|
| P1 | Change of tab | the text leaves in 100 ms, the glass plates glide to their new size in 340 ms, the new text arrives, 170 ms. The glass never disappears |
| P2 | Locked, unlocked | the bands of the monitor shut or fall open in 900 ms (cubic in and out); the padlock fades in over `--t-line` after `--t-padlock` and leaves at once |
| P3 | A row of Protect | opens and closes in 340 ms, its arrow turns in 300 ms. One is open at a time |
| P4 | A sheet | rises in 400 ms, its veil in 300 ms. Its button answers once it stands still and 0.5 s after it opened, only to a press that starts on it |
| P5 | The reach (volume) | the arcs follow the finger, `1 - e^(-26 dt)`. While the PC rings they follow the tone that it plays, cycle of 460 ms, each arc 46 ms after the one before |
| P6 | First picture of the camera | the two halves of the bands part in 800 ms |
| P7 | Attempts of Activity | each band rises in 700 ms |
| P8 | Waiting for the PC or for the passkey | a part of a thin bar goes back and forth, `--t-waiting` each way, 5 s at most for the PC |
| P9 | Message at the bottom | appears in `--t-choice`, stays 2.4 s |
| P10 | Press of a button, choice of a duration, colour of the line under the logo | `--t-fast`, `--t-choice`, `--t-line` |

### 14.4 Tokens of the page

| CSS | Value | Use |
|---|---|---|
| `--t-choice` | `200ms` | choice of a duration, message at the bottom |
| `--t-line` | `300ms` | line under the logo, arrow of a row, padlock |
| `--t-padlock` | `250ms` | wait of the padlock, so that the bands have moved first |
| `--t-waiting` | `1300ms` | one way of the waiting mark |
| `--ease-phone` | `cubic-bezier(0.22, 1, 0.36, 1)` | every movement of the page, unless said otherwise |

They belong to the phone: `theme.rs` has no copy. The tokens of section 2 keep their names and values on both sides.

### 14.5 Exceptions to section 1

The cascade, the monitor and the battery are gradients; a tile, the bar and a sheet have one soft shadow each. The glass
is a flat transparent colour: no blur and no filter, so that scrolling stays smooth. Nothing else of the list of
principle 2 is allowed.
