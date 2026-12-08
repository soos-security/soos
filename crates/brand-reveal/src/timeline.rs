//! Timeline of the reveal (`Docs/UI_MOTION.md` 12.2, architect spec 2.1 "Timeline").
//!
//! TDD Red stub (GitHub #709 PR 2): signatures only; every body returns a neutral, deliberately
//! wrong value so the contract tests fail on their assertions. Replaced in Phase 4.

/// Wall-clock length of the whole reveal, seconds (12.2 "End").
pub const REVEAL_TOTAL_S: f32 = 0.0;
/// The intro (steps 1 to 7) plays its local timeline this many times faster than wall clock.
pub const INTRO_SPEED: f32 = 0.0;
/// Wall-clock start of the exit (step 8), seconds: local 8.0 / `INTRO_SPEED`.
pub const EXIT_START_S: f32 = 0.0;
/// Side of the logo square as a fraction of the window's shorter side.
pub const LOGO_SIDE_FRACTION: f32 = 0.0;
/// Wordmark width as a fraction of the logo square (1752 / 2000).
pub const WORDMARK_WIDTH_FRACTION: f32 = 0.0;
/// Logo size at the start of step 7, as a fraction of its final size.
pub const INTRO_ZOOM_FROM: f32 = 0.0;
/// Depth of a card block at the start of step 12, px.
pub const BLOCK_DEPTH_PX: f32 = 0.0;
/// Perspective distance of step 12, px.
pub const PERSPECTIVE_PX: f32 = 0.0;
/// Final star scale of step 11.
pub const ZOOM_MAX: f32 = 0.0;
/// Samples of a laser trail behind each front.
pub const TRAIL_SAMPLES: usize = 0;
/// Largest accepted `Reveal::advance` step, seconds.
pub const MAX_STEP_S: f32 = 0.0;
/// Radius of the centre glow at full strength, px (`26 · dot`).
pub const CENTRE_GLOW_RADIUS_PX: f32 = 0.0;
/// Block distance normalisation of step 12, as a fraction of the window width (680 / 1120).
pub const BLOCK_DISTANCE_SCALE: f32 = 0.0;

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
    pub fn start(&mut self) {}

    /// `Waiting` -> `Finished` (reduced motion).
    pub fn cancel(&mut self) {}

    /// `Running` -> `Finished`.
    pub fn skip(&mut self) {}

    /// Advances a running reveal by `dt` clamped to `[0, MAX_STEP_S]` (NaN or negative = 0,
    /// +inf = `MAX_STEP_S`); reaching `REVEAL_TOTAL_S` finishes it.
    pub fn advance(&mut self, _dt: f32) {}

    /// Current phase.
    pub fn phase(&self) -> RevealPhase {
        self.phase
    }

    /// Values at the current elapsed time (`frame_at(elapsed)`).
    pub fn frame(&self) -> RevealFrame {
        let _ = self.elapsed;
        RevealFrame::default()
    }
}

/// `clamp((t − a) / (b − a), 0, 1)` [`seg`].
pub fn seg(_t: f32, _a: f32, _b: f32) -> f32 {
    0.0
}

/// Cubic in-out easing [`inOut`].
pub fn ease(_x: f32) -> f32 {
    0.0
}

/// Exponential-out easing [`outExpo`].
pub fn expo(_x: f32) -> f32 {
    0.0
}

/// Cubic-out easing [`outCubic`].
pub fn cubic(_x: f32) -> f32 {
    0.0
}

/// Prototype local time of wall-clock `t` [`local`]: `t · INTRO_SPEED` before `EXIT_START_S`,
/// then `t − EXIT_START_S + 8`.
pub fn local_time(_t: f32) -> f32 {
    0.0
}

/// Every value at wall-clock `t`; NaN and −inf are read as 0, +inf as `REVEAL_TOTAL_S`; every
/// field is finite.
pub fn frame_at(_t: f32) -> RevealFrame {
    RevealFrame::default()
}

/// Step 12 settle of a card block at wall-clock `t`: 0 = deep, 1 = flat; starts at 6.85 s and
/// ends at `7.95 + 0.55 · distance_norm` s (`cubic`) [`flowGuiIn`].
pub fn block_settle(_t: f32, _distance_norm: f32) -> f32 {
    0.0
}

/// Uniform depth scale of a block: `1500 / (1500 + 90 · (1 − settle))`, settle clamped to 0..1.
pub fn depth_scale(_settle: f32) -> f32 {
    0.0
}
