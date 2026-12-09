//! Start-up brand reveal driver (GitHub #709 PR 2, ADR 2026-12-07, `Docs/UI_MOTION.md` section 12,
//! architect spec `AI/architect_spec_brand_reveal.md` 2.2 and 2.4).
//!
//! The driver owns the pure [`soos_brand_reveal::Reveal`], the two white mask textures and the
//! flattened contours. `SoosApp::ui()` calls [`RevealDriver::begin_frame`] first (input stripping,
//! start or cancel once the motion preference resolves, advance) and [`RevealDriver::paint`]
//! after `render_tour` (overlay on `Order::Tooltip`). It is testable on a bare `egui::Context`
//! with synthetic input.
//!
//! Security truth first (`Docs/UI_MOTION.md` 12.1): the app is built and its state read under the
//! overlay on every frame; the overlay never draws a state (the daemon switch only settles into
//! its real state, [`RevealDriver::switch_knob`]).

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::time::Duration;

use eframe::egui::emath::{Rot2, TSTransform};
use eframe::egui::epaint::{Mesh, Vertex};
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{self, Color32, Event, Pos2, Rect, Shape, Stroke, Vec2};
use soos_brand_reveal::{
    block_settle, depth_scale, flatten, length_at_point, point_at_length, polyline_length,
    ring_angles, star_ring, trace_one_way, trail, unroll, Front, Reveal, BLOCK_DISTANCE_SCALE,
    CENTRE_GLOW_RADIUS_PX, LASER_CONTOURS, LOGO_SIDE_FRACTION, RING_LEN, STAR_CONTOURS, STAR_SIDE,
    STAR_TRAIL_STEP, TRAIL_SAMPLES, WORDMARK_CONTOURS, WORDMARK_SIZE, WORDMARK_UNROLL_END_POINTS,
    WORDMARK_WIDTH_FRACTION, WORD_TRAIL_STEP,
};
pub use soos_brand_reveal::{RevealFrame, RevealPhase};

use crate::brand;
use crate::motion::MotionPrefs;
use crate::theme;

/// Splash colour of the light window theme (`Docs/UI_MOTION.md` 12.1 "Window only").
pub const SPLASH_LIGHT: Color32 = Color32::from_rgb(0x00, 0x47, 0xBB);

/// Hard cap of the overlay in visible wall-clock seconds (unclamped frame time, not summed while
/// paused): reaching it ends the reveal like a skip, so a slow renderer never keeps the overlay
/// up for `9.5 s × (frame time / MAX_STEP_S)` (auditor constraint C4).
pub const REVEAL_HARD_CAP_S: f32 = 12.0;

/// Longest time, seconds, the pointer button of a skip press is held back after the skip when
/// its release is lost (auditor constraint C6).
pub const SKIP_HOLD_MAX_S: f32 = 1.0;

/// Smallest side of a mask texture, physical pixels (auditor constraint C8).
pub const MASK_MIN_SIDE_PX: usize = 8;

/// Largest side of a mask texture, physical pixels, before the `max_texture_side` limit of the
/// renderer (auditor constraint C8).
pub const MASK_MAX_SIDE_PX: usize = 2048;

/// What the overlay needs from the app layout of the current frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RevealLayout {
    /// Main card of the opening tab, or the status banner shown instead (step 13 glint, N3).
    pub glint_target: Option<Rect>,
}

/// Pink of the star (`#E59BDC`).
const PINK: Color32 = theme::PINK;
/// Wordmark white (`#EDF1FF`).
const WHITE_MARK: Color32 = theme::PALE;
/// Tint of the wordmark laser glow and of the centre glow (`rgba(190, 215, 255)`).
const LASER_TINT: [u8; 3] = [190, 215, 255];
/// Tint of the star laser glow (`rgba(244, 184, 236)`).
const STAR_LASER_TINT: [u8; 3] = [244, 184, 236];
/// Width of a laser glow, px (N5).
const LASER_GLOW_W: f32 = 7.0;
/// Width of a laser core and of the contour lines, px (N5).
const LINE_W: f32 = 1.6;
/// Width of the pink rim round the window, px.
const RIM_W: f32 = 2.0;
/// Glint trail: glow width, px.
const GLINT_GLOW_W: f32 = 7.0;
/// Glint trail: core width, px.
const GLINT_CORE_W: f32 = 2.2;
/// Glint trail: distance between two samples, px.
const GLINT_STEP_PX: f32 = 2.4;
/// Corner radius of the glint path round the target card, px.
const GLINT_RADIUS_PX: f32 = 18.0;
/// Segments per quarter circle of the glint path.
const GLINT_CORNER_SEGMENTS: u16 = 8;
/// Points of the glint path: the top centre, four corners of `GLINT_CORNER_SEGMENTS + 1` points
/// and the closing point.
const GLINT_POINTS: usize = 4 * (GLINT_CORNER_SEGMENTS as usize + 1) + 2;
/// Segments of the centre glow fan.
const GLOW_SEGMENTS: u16 = 32;
/// Segments per cubic when the contours are flattened (once).
const SEGMENTS_PER_CUBIC: usize = 16;
/// Repaint period while the window is minimised or occluded (auditor constraint C17).
const PAUSED_REPAINT: Duration = Duration::from_millis(100);
/// Frame time used when neither `stable_dt` nor `predicted_dt` is usable (C5).
const FALLBACK_DT: f32 = 1.0 / 60.0;
/// Skew of the sheen strips (`skewX(−20°)`): `tan(−20°)`.
const SHEEN_SKEW: f32 = -0.363_970_23;

/// Pointer button of a skip press held back until its release (auditor constraint C6).
#[derive(Debug, Clone, Copy)]
struct SkipHold {
    button: egui::PointerButton,
    since: f64,
}

/// The two white masks, rasterized once on the first `Running` frame (N2).
struct Masks {
    wordmark: egui::TextureHandle,
    star: egui::TextureHandle,
}

impl std::fmt::Debug for Masks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Masks")
            .field("wordmark", &self.wordmark.id())
            .field("star", &self.star.id())
            .finish()
    }
}

/// One flattened contour with its length.
#[derive(Debug, Clone)]
struct Contour {
    points: Vec<[f32; 2]>,
    length: f32,
}

impl Contour {
    fn new(path: &str) -> Self {
        let points = flatten(path, SEGMENTS_PER_CUBIC);
        let length = polyline_length(&points);
        Self { points, length }
    }
}

/// The flattened brand contours (built once, when the reveal starts).
#[derive(Debug, Clone)]
struct Contours {
    wordmark: [Contour; 4],
    /// Arc length of the meeting point of each wordmark contour (prototype `ltr[i].e`).
    wordmark_ends: [f32; 4],
    star: [Contour; 2],
}

impl Contours {
    fn new() -> Self {
        let wordmark = WORDMARK_CONTOURS.map(Contour::new);
        let mut wordmark_ends = [0.0f32; 4];
        for ((end, contour), point) in wordmark_ends
            .iter_mut()
            .zip(&wordmark)
            .zip(WORDMARK_UNROLL_END_POINTS)
        {
            *end = length_at_point(&contour.points, point);
        }
        Self {
            wordmark,
            wordmark_ends,
            star: STAR_CONTOURS.map(Contour::new),
        }
    }
}

/// Fixed per-frame buffers (no allocation per frame other than the egui shapes, C18).
#[derive(Debug, Clone)]
struct Buffers {
    angles: [f32; RING_LEN],
    angle_count: usize,
    inner: [[f32; 2]; RING_LEN],
    outer: [[f32; 2]; RING_LEN],
    trail: [[f32; 2]; TRAIL_SAMPLES + 1],
    glint: [[f32; 2]; GLINT_POINTS],
}

impl Buffers {
    fn new() -> Self {
        let mut angles = [0.0f32; RING_LEN];
        let angle_count = ring_angles(&mut angles);
        Self {
            angles,
            angle_count,
            inner: [[0.0; 2]; RING_LEN],
            outer: [[0.0; 2]; RING_LEN],
            trail: [[0.0; 2]; TRAIL_SAMPLES + 1],
            glint: [[0.0; 2]; GLINT_POINTS],
        }
    }
}

/// Drives the reveal over egui frames.
#[derive(Debug)]
pub struct RevealDriver {
    reveal: Reveal,
    /// Visible wall-clock time summed while `Running` (hard cap, C4).
    visible_time: f32,
    /// The window is minimised or occluded: no progress, slow repaint (C17).
    paused: bool,
    hold: Option<SkipHold>,
    masks: Option<Masks>,
    contours: Option<Box<Contours>>,
    buffers: Option<Box<Buffers>>,
}

impl Default for RevealDriver {
    fn default() -> Self {
        Self::new()
    }
}

/// Id of the overlay `Area` (and of its layer).
fn overlay_id() -> egui::Id {
    egui::Id::new("soos_reveal_overlay")
}

/// Frame time of this pass (auditor constraint C5): `stable_dt`, else `predicted_dt`, else
/// 1/60 s; never NaN or negative.
fn frame_dt(input: &egui::InputState) -> f32 {
    [input.stable_dt, input.predicted_dt]
        .into_iter()
        .find(|dt| dt.is_finite() && *dt > 0.0)
        .unwrap_or(FALLBACK_DT)
}

/// The event is a skip trigger: any pointer-button press or key press (repeats included).
fn is_skip_trigger(event: &Event) -> bool {
    matches!(
        event,
        Event::PointerButton { pressed: true, .. } | Event::Key { pressed: true, .. }
    )
}

/// The event is held back from the app while the reveal is not finished (auditor constraint C7).
fn is_stripped(event: &Event) -> bool {
    matches!(
        event,
        Event::Key { .. }
            | Event::Text(_)
            | Event::PointerButton { .. }
            | Event::Paste(_)
            | Event::Copy
            | Event::Cut
            | Event::Ime(_)
    )
}

impl RevealDriver {
    /// A driver in `Waiting`: only the static splash cover until the preference resolves.
    pub fn new() -> Self {
        Self {
            reveal: Reveal::new(),
            visible_time: 0.0,
            paused: false,
            hold: None,
            masks: None,
            contours: None,
            buffers: None,
        }
    }

    /// First call of `SoosApp::ui()`: strips key, text and pointer-button events while the reveal
    /// is not finished (and until the button of a skip press is released), skips on a click, a
    /// tap or any key press, starts on resolved full motion, cancels on reduced motion, and
    /// advances by the frame time (paused while the window is minimised).
    pub fn begin_frame(&mut self, ctx: &egui::Context, prefs: MotionPrefs, pending: bool) {
        if self.reveal.phase() == RevealPhase::Finished {
            self.hold_pass(ctx);
            return;
        }

        // Strip the input the app must not see, and look for a skip trigger.
        let (skip, held) = ctx.input_mut(|i| {
            let mut skip = false;
            let mut held: Option<egui::PointerButton> = None;
            for event in &i.events {
                if is_skip_trigger(event) {
                    skip = true;
                }
                if let Event::PointerButton {
                    button, pressed, ..
                } = event
                {
                    if *pressed {
                        held = Some(*button);
                    } else if held == Some(*button) {
                        // Pressed and released in the same pass: nothing left to hold.
                        held = None;
                    }
                }
            }
            i.events.retain(|e| !is_stripped(e));
            let since = i.time;
            (skip, held.map(|button| SkipHold { button, since }))
        });
        if skip {
            self.hold = held;
            match self.reveal.phase() {
                RevealPhase::Waiting => self.reveal.cancel(),
                _ => self.reveal.skip(),
            }
            self.finish();
            return;
        }

        let (visible, dt) = ctx.input(|i| (i.viewport().visible() != Some(false), frame_dt(i)));
        self.paused = !visible;

        if self.reveal.phase() == RevealPhase::Waiting {
            if pending {
                return;
            }
            if prefs.reduced {
                self.reveal.cancel();
                self.finish();
                return;
            }
            self.reveal.start();
            self.contours = Some(Box::new(Contours::new()));
            self.buffers = Some(Box::new(Buffers::new()));
            // The first Running frame shows t = 0; the next passes advance.
            return;
        }

        if self.paused {
            self.reveal.advance(0.0);
            return;
        }
        self.reveal.advance(dt);
        self.visible_time += dt;
        if self.visible_time >= REVEAL_HARD_CAP_S {
            self.reveal.skip();
        }
        if self.reveal.phase() == RevealPhase::Finished {
            self.finish();
        }
    }

    /// The end path shared by the natural end, a skip, the hard cap and a cancel: both masks are
    /// freed in this very pass, nothing is painted or repainted afterwards (C11, C17).
    fn finish(&mut self) {
        self.masks = None;
        self.contours = None;
        self.buffers = None;
        self.paused = false;
        tracing::debug!("start-up brand reveal ended");
    }

    /// After the end: holds back only the button of a skip press until its release, the pointer
    /// leaving, the window losing the focus, the button no longer down, or `SKIP_HOLD_MAX_S` of
    /// input time (C6). Keys, text and other buttons are never held.
    fn hold_pass(&mut self, ctx: &egui::Context) {
        let Some(hold) = self.hold else {
            return;
        };
        let keep = ctx.input_mut(|i| {
            let ended_by_event = i
                .events
                .iter()
                .any(|e| matches!(e, Event::PointerGone | Event::WindowFocused(false)));
            let elapsed = i.time - hold.since;
            if ended_by_event || elapsed.is_nan() || elapsed >= f64::from(SKIP_HOLD_MAX_S) {
                return false;
            }
            let mut seen = false;
            let mut released = false;
            i.events.retain(|e| match e {
                Event::PointerButton {
                    button, pressed, ..
                } if *button == hold.button => {
                    seen = true;
                    if !*pressed {
                        released = true;
                    }
                    false
                }
                _ => true,
            });
            !(released || (!seen && !i.pointer.button_down(hold.button)))
        });
        if !keep {
            self.hold = None;
        }
    }

    /// Paints the overlay after the app and the tour (`Order::Tooltip`), requests the next frame
    /// while not finished, and frees the mask textures once finished.
    pub fn paint(&mut self, ctx: &egui::Context, layout: &RevealLayout) {
        let phase = self.reveal.phase();
        if phase == RevealPhase::Finished {
            self.masks = None;
            return;
        }

        // The overlay holds the pointer: nothing under it is hovered or pressed.
        let window = ctx.content_rect();
        let usable = rect_is_usable(window);
        let hold_rect = if usable {
            window
        } else {
            Rect::from_min_size(Pos2::ZERO, Vec2::ZERO)
        };
        let id = overlay_id();
        egui::Area::new(id)
            .order(egui::Order::Tooltip)
            .fixed_pos(hold_rect.min)
            .interactable(true)
            .show(ctx, |ui| {
                let _ = ui.allocate_exact_size(hold_rect.size(), egui::Sense::click_and_drag());
            });

        if self.paused {
            ctx.request_repaint_after(PAUSED_REPAINT);
        } else {
            ctx.request_repaint();
        }

        if !usable {
            return;
        }
        let painter = ctx
            .layer_painter(egui::LayerId::new(egui::Order::Tooltip, id))
            .with_clip_rect(window);
        if phase == RevealPhase::Waiting {
            painter.rect_filled(window, 0.0, SPLASH_LIGHT);
            return;
        }

        let side = window.width().min(window.height()) * LOGO_SIDE_FRACTION;
        if self.masks.is_none() {
            self.masks = Some(create_masks(ctx, side));
        }
        let frame = self.reveal.frame();
        let (Some(masks), Some(contours), Some(buffers)) = (
            self.masks.as_ref(),
            self.contours.as_deref(),
            self.buffers.as_deref_mut(),
        ) else {
            return;
        };
        let scene = Scene {
            window,
            centre: window.center(),
            logo: side * frame.logo_zoom,
            frame,
        };
        paint_running(&painter, &scene, masks, contours, buffers, layout);
    }

    /// Current phase.
    pub fn phase(&self) -> RevealPhase {
        self.reveal.phase()
    }

    /// Values of the current instant.
    pub fn frame(&self) -> RevealFrame {
        self.reveal.frame()
    }

    /// Value for `widgets::toggle_switch(.., reveal_knob)` of the header daemon switch: `Some(k)`
    /// while the reveal is not finished (0 = undetermined, no knob; 1 = real state), `None` once
    /// finished.
    pub fn switch_knob(&self) -> Option<f32> {
        match self.reveal.phase() {
            RevealPhase::Finished => None,
            _ => Some(self.reveal.frame().switch_knob),
        }
    }
}

/// A rect with finite corners and a positive size.
fn rect_is_usable(rect: Rect) -> bool {
    rect_is_finite(rect) && rect.width() > 0.0 && rect.height() > 0.0
}

/// A rect with finite corners.
fn rect_is_finite(rect: Rect) -> bool {
    rect.min.x.is_finite()
        && rect.min.y.is_finite()
        && rect.max.x.is_finite()
        && rect.max.y.is_finite()
}

/// A small count as `f32` (exact for every value used here).
fn count_f32(n: usize) -> f32 {
    f32::from(u16::try_from(n).unwrap_or(u16::MAX))
}

/// Side of a mask texture in physical pixels for a logical length `points` (auditor constraint
/// C8): rounded and clamped to `[MASK_MIN_SIDE_PX, min(MASK_MAX_SIDE_PX, max_texture_side)]`.
fn mask_side(points: f32, pixels_per_point: f32, max_texture_side: usize) -> usize {
    let upper = MASK_MAX_SIDE_PX.min(max_texture_side).max(MASK_MIN_SIDE_PX);
    let px = points * pixels_per_point;
    if !px.is_finite() || px <= 0.0 {
        return MASK_MIN_SIDE_PX;
    }
    let clamped = px
        .round()
        .clamp(count_f32(MASK_MIN_SIDE_PX), count_f32(upper));
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "finite, rounded and clamped to [MASK_MIN_SIDE_PX, MASK_MAX_SIDE_PX] just above"
    )]
    let side = clamped as usize;
    side.clamp(MASK_MIN_SIDE_PX, upper)
}

/// Rasterizes the two white masks at the full logo size of this frame (N2, C8).
fn create_masks(ctx: &egui::Context, side: f32) -> Masks {
    let ppp = ctx.pixels_per_point();
    let max_side = ctx.input(|i| i.max_texture_side);
    let word_w = side * WORDMARK_WIDTH_FRACTION;
    let word_h = word_w * WORDMARK_SIZE[1] / WORDMARK_SIZE[0];
    let (ww, wh) = (
        mask_side(word_w, ppp, max_side),
        mask_side(word_h, ppp, max_side),
    );
    let star_px = mask_side(side, ppp, max_side);

    let wordmark = brand::mask_to_color_image(&wordmark_union_mask(ww, wh), ww, wh, Color32::WHITE);
    let star = brand::mask_to_color_image(&star_mask(star_px), star_px, star_px, Color32::WHITE);
    Masks {
        wordmark: ctx.load_texture(
            "soos_reveal_wordmark_mask",
            wordmark,
            egui::TextureOptions::LINEAR,
        ),
        star: ctx.load_texture("soos_reveal_star_mask", star, egui::TextureOptions::LINEAR),
    }
}

/// Converts a polyline in `view` units into mask pixels (`out_w × out_h`), per axis.
fn to_mask_space(points: &[[f32; 2]], view: [f32; 2], out_w: usize, out_h: usize) -> Vec<Pos2> {
    let sx = count_f32(out_w) / view[0];
    let sy = count_f32(out_h) / view[1];
    points
        .iter()
        .map(|p| Pos2::new(p[0] * sx, p[1] * sy))
        .collect()
}

/// Coverage mask (`width × height`, row-major, 0..=255) of the wordmark union contours
/// (`soos_brand_reveal::WORDMARK_CONTOURS`) stretched over the whole mask, the fill the overlay
/// uses (architect spec 2.1 "Fills").
pub fn wordmark_union_mask(width: usize, height: usize) -> Vec<u8> {
    let contours = WORDMARK_CONTOURS.map(|path| flatten(path, SEGMENTS_PER_CUBIC));
    // "S + O" and "O + S": each an outer contour and its counter (opposite winding, nonzero).
    let shapes: Vec<Vec<Vec<Pos2>>> = contours
        .chunks(2)
        .map(|pair| {
            pair.iter()
                .map(|p| to_mask_space(p, WORDMARK_SIZE, width, height))
                .collect()
        })
        .collect();
    let view = Vec2::new(count_f32(width), count_f32(height));
    brand::rasterize(&shapes, view, width, height)
}

/// Coverage mask of the two star blades over a `side × side` square.
fn star_mask(side: usize) -> Vec<u8> {
    let shapes: Vec<Vec<Vec<Pos2>>> = STAR_CONTOURS
        .iter()
        .map(|path| {
            vec![to_mask_space(
                &flatten(path, SEGMENTS_PER_CUBIC),
                [STAR_SIDE, STAR_SIDE],
                side,
                side,
            )]
        })
        .collect();
    let view = Vec2::splat(count_f32(side));
    brand::rasterize(&shapes, view, side, side)
}

// ---------------------------------------------------------------------------------------------
// Step 12: affine depth scale of the card blocks
// ---------------------------------------------------------------------------------------------

/// Step 12 transform of one card block (architect spec 2.2 "Step 12", auditor constraints C2 and
/// C3): `Some` only while `Running`, a uniform scale `depth_scale(block_settle(frame.t, d))`
/// about the window centre with `d = |block centre − window centre| / (BLOCK_DISTANCE_SCALE ·
/// window width)`; `None` in `Waiting` and `Finished`, or for a non-finite or non-positive
/// `window` or `block`.
pub fn block_transform(
    phase: RevealPhase,
    frame: &RevealFrame,
    window: Rect,
    block: Rect,
) -> Option<TSTransform> {
    if phase != RevealPhase::Running || !rect_is_usable(window) || !rect_is_usable(block) {
        return None;
    }
    let centre = window.center();
    let d = block.center().distance(centre) / (BLOCK_DISTANCE_SCALE * window.width());
    let scale = depth_scale(block_settle(frame.t, d));
    let transform = TSTransform::new(
        Vec2::new(centre.x * (1.0 - scale), centre.y * (1.0 - scale)),
        scale,
    );
    transform_is_valid(transform).then_some(transform)
}

/// Every component finite and the scale within `[depth_scale(0), 1]` (C2).
fn transform_is_valid(transform: TSTransform) -> bool {
    let s = transform.scaling;
    transform.translation.x.is_finite()
        && transform.translation.y.is_finite()
        && s.is_finite()
        && s >= depth_scale(0.0) - 1e-6
        && s <= 1.0 + 1e-6
}

/// Applies `transform` to the shapes `start..end` of `layer` (auditor constraint C2): only when
/// `start <= end <= next_idx()` of that layer, read in the same `graphics_mut` call, every
/// component of `transform` is finite and its scale lies in `[depth_scale(0), 1]`; otherwise it
/// does nothing (never panics).
pub fn transform_block(
    ctx: &egui::Context,
    layer: egui::LayerId,
    start: ShapeIdx,
    end: ShapeIdx,
    transform: TSTransform,
) {
    if !transform_is_valid(transform) {
        return;
    }
    ctx.graphics_mut(|g| {
        if let Some(list) = g.get_mut(layer) {
            if start.0 <= end.0 && end.0 <= list.next_idx().0 {
                list.transform_range(start, end, transform);
            }
        }
    });
}

/// Index of the next shape painted on `layer` (start or end of a step 12 range).
pub fn next_shape_idx(ctx: &egui::Context, layer: egui::LayerId) -> ShapeIdx {
    ctx.graphics(|g| {
        g.get(layer)
            .map_or(ShapeIdx(0), egui::layers::PaintList::next_idx)
    })
}

// ---------------------------------------------------------------------------------------------
// Overlay painting
// ---------------------------------------------------------------------------------------------

/// Geometry of one `Running` frame.
#[derive(Debug, Clone, Copy)]
struct Scene {
    window: Rect,
    centre: Pos2,
    /// Current side of the logo square, px (step 7 zoom applied).
    logo: f32,
    frame: RevealFrame,
}

impl Scene {
    /// The spin has started (step 10): the ring geometry replaces the logo star.
    fn spinning(&self) -> bool {
        self.frame.star_scale > 1.0
            || self.frame.unfold_scale > 0.0
            || self.frame.window_scale > 0.0
    }

    /// Wordmark rectangle (CRT scale applied about the logo centre).
    fn wordmark_rect(&self) -> Rect {
        let w = self.logo * WORDMARK_WIDTH_FRACTION;
        let h = w * WORDMARK_SIZE[1] / WORDMARK_SIZE[0];
        Rect::from_center_size(
            self.centre,
            Vec2::new(
                w * self.frame.wordmark_scale_x.max(0.0),
                h * self.frame.wordmark_scale_y.max(0.0),
            ),
        )
    }

    /// Maps a wordmark contour point into the window.
    fn word_point(&self, p: [f32; 2]) -> Pos2 {
        let r = self.wordmark_rect();
        Pos2::new(
            r.min.x + p[0] / WORDMARK_SIZE[0] * r.width(),
            r.min.y + p[1] / WORDMARK_SIZE[1] * r.height(),
        )
    }

    /// Rotation of the logo star before the spin (step 9 wind-back), radians.
    fn star_rotation(&self) -> f32 {
        self.frame.star_wind_deg.to_radians()
    }

    /// Maps a star contour point into the window (wind-back rotation applied).
    fn star_point(&self, p: [f32; 2]) -> Pos2 {
        let unit = self.logo / STAR_SIDE;
        let local = Vec2::new(
            (p[0] - STAR_SIDE / 2.0) * unit,
            (p[1] - STAR_SIDE / 2.0) * unit,
        );
        along(self.centre, rotated(local, self.star_rotation()), 1.0)
    }
}

/// Additive colour (premultiplied with zero alpha): `rgb · alpha` added to what is below.
fn additive(rgb: [u8; 3], alpha: f32) -> Color32 {
    let a = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let [r, g, b] = rgb.map(|c| unit_byte(f32::from(c) / 255.0 * a));
    Color32::from_rgba_premultiplied(r, g, b, 0)
}

/// A value 0..1 as a byte (non-finite = 0).
fn unit_byte(x: f32) -> u8 {
    let v = if x.is_finite() {
        (x.clamp(0.0, 1.0) * 255.0).round()
    } else {
        0.0
    };
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "finite, rounded and clamped to [0, 255] just above"
    )]
    let byte = v as u8;
    byte
}

/// `color` with its opacity multiplied by `alpha` (clamped to 0..1, non-finite = transparent).
fn faded(color: Color32, alpha: f32) -> Color32 {
    if alpha.is_finite() {
        color.gamma_multiply(alpha.clamp(0.0, 1.0))
    } else {
        Color32::TRANSPARENT
    }
}

/// `origin + dir · k`, component by component.
fn along(origin: Pos2, dir: Vec2, k: f32) -> Pos2 {
    Pos2::new(origin.x + dir.x * k, origin.y + dir.y * k)
}

/// `v` turned by `angle` radians (y-down: clockwise on screen).
fn rotated(v: Vec2, angle: f32) -> Vec2 {
    let (sin, cos) = angle.sin_cos();
    Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
}

fn to_pos(p: [f32; 2]) -> Pos2 {
    Pos2::new(p[0], p[1])
}

fn paint_running(
    painter: &egui::Painter,
    scene: &Scene,
    masks: &Masks,
    contours: &Contours,
    buffers: &mut Buffers,
    layout: &RevealLayout,
) {
    let fr = scene.frame;
    if fr.cover {
        if scene.spinning() {
            paint_star_window(painter, scene, buffers);
        } else {
            painter.rect_filled(scene.window, 0.0, SPLASH_LIGHT);
            paint_logo_star(painter, scene, masks, contours);
        }
        if fr.wordmark_visible {
            paint_wordmark(painter, scene, masks, contours);
        }
        paint_lasers(painter, scene, contours, buffers);
    }
    paint_centre_glow(painter, scene);
    if let Some(target) = layout.glint_target {
        paint_glint(painter, target, fr.glint, buffers);
    }
}

/// A textured quad of the whole mask, tinted with `color`, turned by `angle` about its centre.
fn mask_quad(texture: egui::TextureId, rect: Rect, color: Color32, angle: f32) -> Shape {
    let mut mesh = Mesh::with_texture(texture);
    mesh.add_rect_with_uv(
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        color,
    );
    if angle != 0.0 && angle.is_finite() {
        mesh.rotate(Rot2::from_angle(angle), rect.center());
    }
    Shape::mesh(mesh)
}

/// One sheen strip of the prototype, in its mark's own units.
#[derive(Debug, Clone, Copy)]
struct Sheen {
    /// Left edge at `y = 0`, mark units.
    x: f32,
    /// Strip width, mark units.
    width: f32,
    /// Top and bottom, mark units.
    y: [f32; 2],
    /// Colour at the middle of the strip (transparent at both edges).
    color: Color32,
}

/// A sheen strip (`skewX(−20°)`) whose vertex alpha carries the `0 → peak → 0` gradient,
/// textured with the mark's mask so it stays inside the mark.
fn sheen_strip(
    texture: egui::TextureId,
    mark: Rect,
    view: [f32; 2],
    sheen: Sheen,
    angle: f32,
) -> Shape {
    let mut mesh = Mesh::with_texture(texture);
    for (k, color) in [
        (0.0, Color32::TRANSPARENT),
        (0.5, sheen.color),
        (1.0, Color32::TRANSPARENT),
    ] {
        for yy in sheen.y {
            let xx = sheen.x + sheen.width * k + SHEEN_SKEW * yy;
            let u = xx / view[0];
            let v = yy / view[1];
            mesh.vertices.push(Vertex {
                pos: Pos2::new(
                    mark.min.x + u * mark.width(),
                    mark.min.y + v * mark.height(),
                ),
                uv: Pos2::new(u, v),
                color,
            });
        }
    }
    // Columns 0-1 and 1-2, two triangles each (vertex = column · 2 + row).
    for (a, b, c) in [(0, 1, 2), (1, 3, 2), (2, 3, 4), (3, 5, 4)] {
        mesh.add_triangle(a, b, c);
    }
    if angle != 0.0 && angle.is_finite() {
        mesh.rotate(Rot2::from_angle(angle), mark.center());
    }
    Shape::mesh(mesh)
}

/// Steps 5 and 6 (and 9 before the spin): the traced, filled and sheened logo star.
fn paint_logo_star(painter: &egui::Painter, scene: &Scene, masks: &Masks, contours: &Contours) {
    let fr = scene.frame;
    let rect = Rect::from_center_size(scene.centre, Vec2::splat(scene.logo));
    let angle = scene.star_rotation();
    if fr.star_fill > 0.0 {
        painter.add(mask_quad(
            masks.star.id(),
            rect,
            faded(PINK, fr.star_fill),
            angle,
        ));
    }
    if fr.star_sheen > 0.0 && fr.star_sheen < 1.0 {
        // `#starSheen`: x = lerp(−120, 420, ss), 80 wide, y −20..316, white .75 at the middle.
        let sheen = Sheen {
            x: -120.0 + 540.0 * fr.star_sheen,
            width: 80.0,
            y: [-20.0, 316.0],
            color: faded(Color32::WHITE, 0.75),
        };
        painter.with_clip_rect(rect).add(sheen_strip(
            masks.star.id(),
            rect,
            [STAR_SIDE, STAR_SIDE],
            sheen,
            angle,
        ));
    }
    if fr.star_lines > 0.0 && fr.star_trace > 0.0 {
        let stroke = Stroke::new(LINE_W, faded(PINK, fr.star_lines));
        for contour in &contours.star {
            let front = trace_one_way(contour.length, fr.star_trace);
            let mut points = Vec::new();
            arc_points(
                &contour.points,
                contour.length,
                0.0,
                front.at,
                &mut points,
                |p| scene.star_point(p),
            );
            if points.len() >= 2 {
                painter.add(Shape::line(points, stroke));
            }
        }
    }
}

/// Steps 2 to 4 and 8: the unrolled, filled and sheened wordmark (CRT scale in the exit).
fn paint_wordmark(painter: &egui::Painter, scene: &Scene, masks: &Masks, contours: &Contours) {
    let fr = scene.frame;
    let rect = scene.wordmark_rect();
    if !rect_is_finite(rect) {
        return;
    }
    if fr.word_fill > 0.0 {
        painter.add(mask_quad(
            masks.wordmark.id(),
            rect,
            faded(WHITE_MARK, fr.word_fill),
            0.0,
        ));
    }
    if fr.word_sheen > 0.0 && fr.word_sheen < 1.0 && rect_is_usable(rect) {
        // `#sheenEl`: x = lerp(−300, 2100, sw), 360 wide, y −40..260, pink .85 at the middle.
        let sheen = Sheen {
            x: -300.0 + 2400.0 * fr.word_sheen,
            width: 360.0,
            y: [-40.0, 260.0],
            color: faded(PINK, 0.85),
        };
        painter.with_clip_rect(rect).add(sheen_strip(
            masks.wordmark.id(),
            rect,
            WORDMARK_SIZE,
            sheen,
            0.0,
        ));
    }
    if fr.word_lines > 0.0 && fr.word_trace > 0.0 {
        let stroke = Stroke::new(LINE_W, faded(WHITE_MARK, fr.word_lines));
        for (contour, end) in contours.wordmark.iter().zip(contours.wordmark_ends) {
            let [forward, backward] = unroll(contour.length, 0.0, end, fr.word_trace);
            let mut points = Vec::new();
            arc_points(
                &contour.points,
                contour.length,
                backward.at,
                forward.travelled + backward.travelled,
                &mut points,
                |p| scene.word_point(p),
            );
            if points.len() >= 2 {
                painter.add(Shape::line(points, stroke));
            }
        }
    }
}

/// Pushes the polyline points from arc length `from` over `len` (wrapping round the closed
/// contour) into `out`, mapped by `map`.
fn arc_points(
    polyline: &[[f32; 2]],
    total: f32,
    from: f32,
    len: f32,
    out: &mut Vec<Pos2>,
    map: impl Fn([f32; 2]) -> Pos2,
) {
    if !(total.is_finite() && total > 0.0 && len.is_finite() && len > 0.0 && from.is_finite()) {
        return;
    }
    let start = from.rem_euclid(total);
    let end = start + len.min(total);
    out.push(map(point_at_length(polyline, start)));
    let mut walked = 0.0f32;
    for _lap in 0..2 {
        for w in polyline.windows(2) {
            let [a, b] = w else { continue };
            walked += ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            if walked > start && walked < end {
                out.push(map(*b));
            }
        }
    }
    let last = if end >= total { end - total } else { end };
    out.push(map(point_at_length(polyline, last)));
}

/// Laser trails of the tracing fronts (steps 2 and 5, `drawLaser`, N5).
fn paint_lasers(
    painter: &egui::Painter,
    scene: &Scene,
    contours: &Contours,
    buffers: &mut Buffers,
) {
    let fr = scene.frame;
    if fr.word_trace > 0.0 && fr.word_trace < 1.0 && fr.wordmark_visible {
        for index in LASER_CONTOURS {
            let (Some(contour), Some(end)) = (
                contours.wordmark.get(index),
                contours.wordmark_ends.get(index),
            ) else {
                continue;
            };
            for front in unroll(contour.length, 0.0, *end, fr.word_trace) {
                let n = trail(
                    &contour.points,
                    front.at,
                    front.back,
                    front.travelled,
                    WORD_TRAIL_STEP,
                    TRAIL_SAMPLES,
                    &mut buffers.trail,
                );
                paint_trail(
                    painter,
                    buffers.trail.get(..n).unwrap_or(&[]),
                    |p| scene.word_point(p),
                    LASER_TINT,
                );
            }
        }
    }
    if fr.star_trace > 0.0 && fr.star_trace < 1.0 && !scene.spinning() {
        for contour in &contours.star {
            let Front {
                at,
                back,
                travelled,
            } = trace_one_way(contour.length, fr.star_trace);
            let n = trail(
                &contour.points,
                at,
                back,
                travelled,
                STAR_TRAIL_STEP,
                TRAIL_SAMPLES,
                &mut buffers.trail,
            );
            paint_trail(
                painter,
                buffers.trail.get(..n).unwrap_or(&[]),
                |p| scene.star_point(p),
                STAR_LASER_TINT,
            );
        }
    }
}

/// One laser trail: a 7 px additive glow under a 1.6 px white core, both fading along the trail.
fn paint_trail(
    painter: &egui::Painter,
    samples: &[[f32; 2]],
    map: impl Fn([f32; 2]) -> Pos2,
    tint: [u8; 3],
) {
    let segments = count_f32(samples.len().saturating_sub(1).max(1));
    for (j, pair) in samples.windows(2).enumerate() {
        let [a, b] = pair else { continue };
        let fade = 1.0 - count_f32(j) / segments;
        let (pa, pb) = (map(*a), map(*b));
        painter.line_segment(
            [pa, pb],
            Stroke::new(LASER_GLOW_W, additive(tint, 0.16 * fade)),
        );
        painter.line_segment(
            [pa, pb],
            Stroke::new(LINE_W, additive([255, 255, 255], 0.9 * fade.powf(1.5))),
        );
    }
}

/// Centre glow (`drawPinDot`, N5): radius `26 · dot`, white to `rgba(190, 215, 255)`, additive.
fn paint_centre_glow(painter: &egui::Painter, scene: &Scene) {
    let dot = scene.frame.centre_glow;
    if !(dot > 0.0 && dot.is_finite()) {
        return;
    }
    let radius = CENTRE_GLOW_RADIUS_PX * dot;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(scene.centre, additive([255, 255, 255], dot));
    let inner = additive(LASER_TINT, 0.5 * dot);
    let outer = additive(LASER_TINT, 0.0);
    let step = TAU / f32::from(GLOW_SEGMENTS);
    for k in 0..GLOW_SEGMENTS {
        let dir = Vec2::angled(step * f32::from(k));
        mesh.colored_vertex(along(scene.centre, dir, radius * 0.3), inner);
        mesh.colored_vertex(along(scene.centre, dir, radius), outer);
    }
    fan_indices(&mut mesh, u32::from(GLOW_SEGMENTS));
    painter.add(Shape::mesh(mesh));
}

/// Triangle indices of the centre glow: a fan round vertex 0, then a ring strip.
#[allow(
    clippy::arithmetic_side_effects,
    reason = "indices bounded by 1 + 2 · GLOW_SEGMENTS, far below u32::MAX"
)]
fn fan_indices(mesh: &mut Mesh, segments: u32) {
    for k in 0..segments {
        let next = if k + 1 == segments { 0 } else { k + 1 };
        let (ia, oa) = (1 + 2 * k, 2 + 2 * k);
        let (ib, ob) = (1 + 2 * next, 2 + 2 * next);
        mesh.add_triangle(0, ia, ib);
        mesh.add_triangle(ia, oa, ib);
        mesh.add_triangle(ib, oa, ob);
    }
}

/// Steps 10 and 11: the blue cover with the pink four-blade star cut through it, and the window
/// onto the app cut through the star (polar rings, F6).
fn paint_star_window(painter: &egui::Painter, scene: &Scene, buffers: &mut Buffers) {
    let fr = scene.frame;
    let half = scene.logo / 2.0;
    let rotation = fr.star_angle_deg.to_radians();
    let centre = [scene.centre.x, scene.centre.y];
    let count = buffers.angle_count.min(RING_LEN);
    let angles = buffers.angles.get(..count).unwrap_or(&[]);
    let far = scene.window.size().length() / 2.0 + 2.0;

    // Pink star (outer: the two logo blades and the two unfolded ones) and window (inner).
    let n_outer = star_ring(
        angles,
        half * fr.star_scale,
        half * fr.unfold_scale,
        rotation,
        centre,
        &mut buffers.outer,
    );
    let n_inner = star_ring(
        angles,
        half * fr.window_scale,
        half * fr.window_scale,
        rotation,
        centre,
        &mut buffers.inner,
    );
    let n = n_outer.min(n_inner);
    let outer = buffers.outer.get(..n).unwrap_or(&[]);
    let inner = buffers.inner.get(..n).unwrap_or(&[]);

    // Blue cover: from the pink star out past the window corners.
    let mut cover = Mesh::default();
    for (theta, p) in angles.iter().zip(outer) {
        let r = scene.centre.distance(to_pos(*p));
        let dir = Vec2::angled(theta + rotation);
        cover.colored_vertex(to_pos(*p), SPLASH_LIGHT);
        cover.colored_vertex(along(scene.centre, dir, r.max(far)), SPLASH_LIGHT);
    }
    strip_indices(&mut cover, n);
    painter.add(Shape::mesh(cover));

    // Pink band between the window and the star.
    let mut pink = Mesh::default();
    for (a, b) in inner.iter().zip(outer) {
        pink.colored_vertex(to_pos(*a), PINK);
        pink.colored_vertex(to_pos(*b), PINK);
    }
    strip_indices(&mut pink, n);
    painter.add(Shape::mesh(pink));

    // Pink rim round the window, fading out (`edgeA`).
    if fr.window_scale > 0.0 && fr.rim_alpha > 0.0 {
        let points: Vec<Pos2> = inner.iter().map(|p| to_pos(*p)).collect();
        painter.add(Shape::closed_line(
            points,
            Stroke::new(RIM_W, faded(PINK, 0.9 * fr.rim_alpha)),
        ));
    }
}

/// Triangle indices of a closed strip of `n` (inner, outer) vertex pairs.
#[allow(
    clippy::arithmetic_side_effects,
    reason = "indices bounded by 2 · RING_LEN, far below u32::MAX"
)]
fn strip_indices(mesh: &mut Mesh, n: usize) {
    let n = u32::try_from(n).unwrap_or(0);
    for k in 0..n {
        let next = if k + 1 == n { 0 } else { k + 1 };
        let (a, b) = (2 * k, 2 * k + 1);
        let (c, d) = (2 * next, 2 * next + 1);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(b, d, c);
    }
}

/// Step 13 glint round the main card (N3): two fronts leave the top centre both ways and meet
/// at the bottom centre; the target is read every frame, so the glint follows it.
fn paint_glint(painter: &egui::Painter, target: Rect, q: f32, buffers: &mut Buffers) {
    if !(q > 0.0 && q < 1.0 && rect_is_usable(target)) {
        return;
    }
    let written = rounded_rect_path(target, &mut buffers.glint);
    let Some(path) = buffers.glint.get(..written) else {
        return;
    };
    let length = polyline_length(path);
    if !(length.is_finite() && length > 0.0) {
        return;
    }
    let half = q * length / 2.0;
    let fronts = [
        Front {
            at: half,
            back: -1.0,
            travelled: half,
        },
        Front {
            at: (-half).rem_euclid(length),
            back: 1.0,
            travelled: half,
        },
    ];
    for front in fronts {
        let n = trail(
            path,
            front.at,
            front.back,
            front.travelled,
            GLINT_STEP_PX,
            TRAIL_SAMPLES,
            &mut buffers.trail,
        );
        let points = buffers.trail.get(..n).unwrap_or(&[]);
        let segments = count_f32(n.saturating_sub(1).max(1));
        for (j, pair) in points.windows(2).enumerate() {
            let [a, b] = pair else { continue };
            let fade = 1.0 - count_f32(j) / segments;
            let seg = [to_pos(*a), to_pos(*b)];
            // On the pale app: a blue glow under a bright blue core (`drawGuiFx`, `onPale`).
            painter.line_segment(
                seg,
                Stroke::new(
                    GLINT_GLOW_W,
                    Color32::from_rgba_unmultiplied(0, 71, 187, unit_byte(0.12 * fade)),
                ),
            );
            painter.line_segment(
                seg,
                Stroke::new(
                    GLINT_CORE_W,
                    Color32::from_rgba_unmultiplied(70, 140, 255, unit_byte(0.95 * fade.powf(1.5))),
                ),
            );
        }
    }
}

/// Writes the closed rounded-rectangle path of `rect`, starting at the top centre and running
/// clockwise (prototype `rr`), into `out`; returns how many points were written.
fn rounded_rect_path(rect: Rect, out: &mut [[f32; 2]; GLINT_POINTS]) -> usize {
    let r = GLINT_RADIUS_PX
        .min(rect.width() / 2.0)
        .min(rect.height() / 2.0)
        .max(0.0);
    // Corner centres and the start angle of each quarter (clockwise in a y-down frame).
    let corners = [
        (Pos2::new(rect.max.x - r, rect.min.y + r), -FRAC_PI_2),
        (Pos2::new(rect.max.x - r, rect.max.y - r), 0.0),
        (Pos2::new(rect.min.x + r, rect.max.y - r), FRAC_PI_2),
        (Pos2::new(rect.min.x + r, rect.min.y + r), PI),
    ];
    let start = [rect.center().x, rect.min.y];
    let segments = f32::from(GLINT_CORNER_SEGMENTS);
    let corner_points = corners.into_iter().flat_map(|(c, a0)| {
        (0..=GLINT_CORNER_SEGMENTS).map(move |k| {
            let a = a0 + FRAC_PI_2 * f32::from(k) / segments;
            [c.x + r * a.cos(), c.y + r * a.sin()]
        })
    });
    let points = std::iter::once(start)
        .chain(corner_points)
        .chain(std::iter::once(start));
    let mut written = 0usize;
    for (slot, p) in out.iter_mut().zip(points) {
        *slot = p;
        written = written.saturating_add(1);
    }
    written
}
