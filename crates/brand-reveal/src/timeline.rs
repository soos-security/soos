//! Timeline of the reveal (`Docs/UI_MOTION.md` 12.2, architect spec 2.1 "Timeline").
//!
//! Every value is a pure function of wall-clock time `t` (seconds since the start). The intro
//! (steps 1 to 7) plays the prototype's local timeline `INTRO_SPEED` times faster; the exit
//! (steps 8 to 13) runs at wall-clock pace from `EXIT_START_S`, where `u = t − EXIT_START_S`.

use std::f32::consts::PI;

/// Wall-clock length of the whole reveal, seconds (12.2 "End").
pub const REVEAL_TOTAL_S: f32 = 9.5;
/// The intro (steps 1 to 7) plays its local timeline this many times faster than wall clock.
pub const INTRO_SPEED: f32 = 1.25;
/// Wall-clock start of the exit (step 8), seconds: local 8.0 / `INTRO_SPEED`.
pub const EXIT_START_S: f32 = 6.4;
/// Side of the logo square as a fraction of the window's shorter side.
pub const LOGO_SIDE_FRACTION: f32 = 0.6;
/// Wordmark width as a fraction of the logo square (1752 / 2000).
pub const WORDMARK_WIDTH_FRACTION: f32 = 1752.0 / 2000.0;
/// Logo size at the start of step 7, as a fraction of its final size.
pub const INTRO_ZOOM_FROM: f32 = 0.9;
/// Depth of a card block at the start of step 12, px.
pub const BLOCK_DEPTH_PX: f32 = 90.0;
/// Perspective distance of step 12, px.
pub const PERSPECTIVE_PX: f32 = 1500.0;
/// Final star scale of step 11.
pub const ZOOM_MAX: f32 = 40.0;
/// Samples of a laser trail behind each front.
pub const TRAIL_SAMPLES: usize = 34;
/// Largest accepted `Reveal::advance` step, seconds.
pub const MAX_STEP_S: f32 = 0.05;
/// Radius of the centre glow at full strength, px (`26 · dot`).
pub const CENTRE_GLOW_RADIUS_PX: f32 = 26.0;
/// Block distance normalisation of step 12, as a fraction of the window width (680 / 1120).
pub const BLOCK_DISTANCE_SCALE: f32 = 680.0 / 1120.0;

/// Prototype local time at which the exit starts (`outro`).
const LOCAL_EXIT: f32 = 8.0;
/// Prototype local length of the intro zoom (`intro`).
const LOCAL_INTRO_ZOOM: f32 = 7.4;
/// Gap the four-blade window keeps behind the pink star (`k1 − .05`).
const WINDOW_MARGIN: f32 = 0.05;

/// Phase of the reveal state machine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RevealPhase {
    /// Created; the motion preference is not resolved yet (static splash cover only).
    Waiting,
    /// Playing.
    Running,
    /// Ended, skipped or cancelled; never replayed.
    Finished,
}

/// Every animated value of one instant, plain `Copy` data (prototype names in brackets).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct RevealFrame {
    /// Wall-clock seconds since the start, clamped to `[0, REVEAL_TOTAL_S]`.
    pub t: f32,
    /// Step 7: logo scale, `INTRO_ZOOM_FROM` to 1 (`cubic`) [`zoom`].
    pub logo_zoom: f32,
    /// Step 2: wordmark unroll progress 0..1 (`ease`) [`titleQ`].
    pub word_trace: f32,
    /// Step 3: wordmark fill opacity (`ease`) [`#fill` opacity].
    pub word_fill: f32,
    /// Step 3: wordmark contour line opacity [`#line` opacity].
    pub word_lines: f32,
    /// Step 4: pink sheen position 0..1 (`ease`); drawn only strictly between 0 and 1.
    pub word_sheen: f32,
    /// Step 5: star trace progress 0..1 (`ease`) [`starD`].
    pub star_trace: f32,
    /// Step 5: star contour line opacity [`#starLine` opacity].
    pub star_lines: f32,
    /// Step 6: star fill opacity (`ease`) [`#starFill` opacity].
    pub star_fill: f32,
    /// Step 6: white star sheen position 0..1 (`ease`); drawn only strictly between 0 and 1.
    pub star_sheen: f32,
    /// Step 8: CRT horizontal scale of the wordmark [`sx`].
    pub wordmark_scale_x: f32,
    /// Step 8: CRT vertical scale of the wordmark [`sy`].
    pub wordmark_scale_y: f32,
    /// The wordmark is drawn (false from local exit time 0.46 s).
    pub wordmark_visible: bool,
    /// Step 9: star wind-back, degrees [`wind`].
    pub star_wind_deg: f32,
    /// Steps 9 and 11: star rotation, degrees [`theta`].
    pub star_angle_deg: f32,
    /// Step 11: scale of the logo star (1 until the zoom) [`k1`].
    pub star_scale: f32,
    /// Step 10: scale of the two unfolded blades (0 before the unfold) [`k90`].
    pub unfold_scale: f32,
    /// Step 11: scale of the four-blade window onto the app (0 before it opens) [`kw`].
    pub window_scale: f32,
    /// Step 11: opacity factor of the pink rim [`edgeA`].
    pub rim_alpha: f32,
    /// Centre glow strength 0..1 [`dot`].
    pub centre_glow: f32,
    /// The splash cover is drawn (false once the zoom is done, [`pin.done`]).
    pub cover: bool,
    /// Step 13: daemon switch knob progress; 0 = undetermined (no knob) until 7.85 s, then eases
    /// (`ease`) to 1 = the real state at 8.20 s [`--k`].
    pub switch_knob: f32,
    /// Step 13: glint position round the main card 0..1 (`ease`); drawn strictly between 0 and 1.
    pub glint: f32,
    /// Step 13: Refresh turn, degrees (Profiles tab only).
    pub refresh_turn_deg: f32,
    /// Step 13: row sweep position 0..1 (`ease`) (Profiles tab only).
    pub row_sweep: f32,
}

/// The reveal state machine; `frame()` is a pure function of the elapsed time.
#[derive(Clone, Copy, Debug)]
pub struct Reveal {
    elapsed: f32,
    phase: RevealPhase,
}

impl Default for Reveal {
    fn default() -> Self {
        Self::new()
    }
}

impl Reveal {
    /// A new reveal in `Waiting`, elapsed 0.
    pub fn new() -> Self {
        Self {
            elapsed: 0.0,
            phase: RevealPhase::Waiting,
        }
    }

    /// `Waiting` -> `Running`; no effect in any other phase (never replayed).
    pub fn start(&mut self) {
        if self.phase == RevealPhase::Waiting {
            self.phase = RevealPhase::Running;
        }
    }

    /// `Waiting` -> `Finished` (reduced motion).
    pub fn cancel(&mut self) {
        if self.phase == RevealPhase::Waiting {
            self.phase = RevealPhase::Finished;
        }
    }

    /// `Running` -> `Finished`.
    pub fn skip(&mut self) {
        if self.phase == RevealPhase::Running {
            self.phase = RevealPhase::Finished;
        }
    }

    /// Advances a running reveal by `dt` clamped to `[0, MAX_STEP_S]` (NaN or negative = 0,
    /// +inf = `MAX_STEP_S`); reaching `REVEAL_TOTAL_S` finishes it.
    pub fn advance(&mut self, dt: f32) {
        if self.phase != RevealPhase::Running {
            return;
        }
        let step = if dt.is_nan() {
            0.0
        } else {
            dt.clamp(0.0, MAX_STEP_S)
        };
        self.elapsed = (self.elapsed + step).min(REVEAL_TOTAL_S);
        if self.elapsed >= REVEAL_TOTAL_S {
            self.elapsed = REVEAL_TOTAL_S;
            self.phase = RevealPhase::Finished;
        }
    }

    /// Current phase.
    pub fn phase(&self) -> RevealPhase {
        self.phase
    }

    /// Values at the current elapsed time (`frame_at(elapsed)`).
    pub fn frame(&self) -> RevealFrame {
        frame_at(self.elapsed)
    }
}

/// `x` clamped to `[0, 1]`, NaN read as 0.
fn unit(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// `clamp((t − a) / (b − a), 0, 1)` [`seg`].
pub fn seg(t: f32, a: f32, b: f32) -> f32 {
    unit((t - a) / (b - a))
}

/// Cubic in-out easing [`inOut`].
pub fn ease(x: f32) -> f32 {
    let x = unit(x);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (2.0 - 2.0 * x).powi(3) / 2.0
    }
}

/// Exponential-out easing [`outExpo`].
pub fn expo(x: f32) -> f32 {
    let x = unit(x);
    if x >= 1.0 {
        1.0
    } else {
        1.0 - 2.0f32.powf(-10.0 * x)
    }
}

/// Cubic-out easing [`outCubic`].
pub fn cubic(x: f32) -> f32 {
    let x = unit(x);
    1.0 - (1.0 - x).powi(3)
}

/// Prototype local time of wall-clock `t` [`local`]: `t · INTRO_SPEED` before `EXIT_START_S`,
/// then `t − EXIT_START_S + 8`.
pub fn local_time(t: f32) -> f32 {
    if t < EXIT_START_S {
        t * INTRO_SPEED
    } else {
        t - EXIT_START_S + LOCAL_EXIT
    }
}

/// Wall-clock `t` made finite and clamped to `[0, REVEAL_TOTAL_S]` (NaN and −inf read as 0).
fn clamp_time(t: f32) -> f32 {
    if t.is_nan() {
        0.0
    } else {
        t.clamp(0.0, REVEAL_TOTAL_S)
    }
}

/// Every value at wall-clock `t`; NaN and −inf are read as 0, +inf as `REVEAL_TOTAL_S`; every
/// field is finite.
pub fn frame_at(t: f32) -> RevealFrame {
    let t = clamp_time(t);
    let l = local_time(t);
    let u = t - EXIT_START_S;

    let wordmark_scale_y = if u < 0.0 {
        1.0
    } else {
        lerp(1.0, 0.012, ease(seg(u, 0.0, 0.28)))
    };
    let wordmark_scale_x = if u < 0.0 {
        1.0
    } else {
        (1.0 - seg(u, 0.24, 0.46).powf(2.2)).max(0.0)
    };
    let wind = -10.0 * cubic(seg(u, 0.18, 0.45));
    let p = seg(u, 0.45, 1.6);
    let star_angle_deg = wind + 135.0 * ease(p);
    let spinning = u >= 0.45;
    let k1 = if spinning {
        ZOOM_MAX.powf(p.powf(2.1))
    } else {
        1.0
    };
    let unfold_scale = if spinning {
        k1 * cubic(seg(u, 0.45, 0.8))
    } else {
        0.0
    };
    let window_scale = if spinning {
        (k1 * cubic(seg(u, 0.5, 0.95)))
            .min(k1 - WINDOW_MARGIN)
            .max(0.0)
    } else {
        0.0
    };
    let centre_glow = if u > 0.36 && u < 0.68 {
        (PI * seg(u, 0.36, 0.68)).sin().max(0.0)
    } else {
        0.0
    };

    RevealFrame {
        t,
        logo_zoom: lerp(INTRO_ZOOM_FROM, 1.0, cubic(seg(l, 0.0, LOCAL_INTRO_ZOOM))),
        word_trace: ease(seg(l, 1.1, 3.4)),
        word_fill: ease(seg(l, 3.0, 4.0)),
        word_lines: 1.0 - seg(l, 3.4, 4.2),
        word_sheen: ease(seg(l, 3.9, 5.0)),
        star_trace: ease(seg(l, 4.4, 5.9)),
        star_lines: if l < 4.4 { 0.0 } else { 1.0 - seg(l, 6.0, 6.7) },
        star_fill: ease(seg(l, 5.6, 6.5)),
        star_sheen: ease(seg(l, 6.3, 7.2)),
        wordmark_scale_x,
        wordmark_scale_y,
        wordmark_visible: u < 0.46,
        star_wind_deg: wind,
        star_angle_deg,
        star_scale: k1,
        unfold_scale,
        window_scale,
        rim_alpha: 1.0 - seg(u, 0.85, 1.3),
        centre_glow,
        cover: p < 1.0,
        switch_knob: ease(seg(u, 1.45, 1.8)),
        glint: ease(seg(u, 1.75, 2.9)),
        refresh_turn_deg: 360.0 * ease(seg(u, 1.6, 2.25)),
        row_sweep: ease(seg(u, 1.85, 2.55)),
    }
}

/// Step 12 settle of a card block at wall-clock `t`: 0 = deep, 1 = flat; starts at 6.85 s and
/// ends at `7.95 + 0.55 · distance_norm` s (`cubic`) [`flowGuiIn`].
pub fn block_settle(t: f32, distance_norm: f32) -> f32 {
    let t = if t.is_nan() { 0.0 } else { t };
    let d = if distance_norm.is_nan() {
        0.0
    } else {
        distance_norm.clamp(0.0, 1.0e6)
    };
    let u = t - EXIT_START_S;
    unit(cubic(seg(u, 0.45, 1.55 + 0.55 * d)))
}

/// Uniform depth scale of a block: `1500 / (1500 + 90 · (1 − settle))`, settle clamped to 0..1.
pub fn depth_scale(settle: f32) -> f32 {
    let s = unit(settle);
    PERSPECTIVE_PX / (PERSPECTIVE_PX + BLOCK_DEPTH_PX * (1.0 - s))
}
