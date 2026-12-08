//! `soos-brand-reveal` — pure timeline and geometry of the `soos-gui` start-up brand reveal
//! (V17 "Pinwheel Exit", GitHub #709, ADR 2026-12-07, normative `Docs/UI_MOTION.md` section 12,
//! architect spec `AI/architect_spec_brand_reveal.md` section 2.1).
//!
//! Every value is a pure function of wall-clock time or of the brand contours; there is no I/O,
//! no dependency, no Tokio and no egui. The reference implementation is the V17 JavaScript of
//! `Docs/prototypes/brand_reveal_prototype.html`.
//!
//! Allocation happens only when a contour is flattened ([`flatten`]); every per-frame function
//! ([`Reveal::advance`], [`Reveal::frame`], [`frame_at`], [`block_settle`], [`depth_scale`],
//! [`point_at_length`], [`unroll`], [`trail`], [`blade_radius`], [`star_ring`]) writes into
//! plain values or caller-owned buffers.

#![forbid(unsafe_code)]

mod geometry;
mod star;
mod timeline;

pub use geometry::{
    flatten, length_at_point, point_at_length, polyline_length, trace_one_way, trail, unroll,
    Front, LASER_CONTOURS, STAR_CONTOURS, STAR_SIDE, STAR_TRAIL_STEP, WORDMARK_CENTRE,
    WORDMARK_CONTOURS, WORDMARK_SIZE, WORDMARK_UNROLL_END_POINTS, WORD_TRAIL_STEP,
};
pub use star::{
    blade_radius, ring_angles, star_ring, RING_LEN, RING_TIP_ANGLES, RING_UNIFORM_ANGLES,
};
pub use timeline::{
    block_settle, cubic, depth_scale, ease, expo, frame_at, local_time, seg, Reveal, RevealFrame,
    RevealPhase, BLOCK_DEPTH_PX, BLOCK_DISTANCE_SCALE, CENTRE_GLOW_RADIUS_PX, EXIT_START_S,
    INTRO_SPEED, INTRO_ZOOM_FROM, LOGO_SIDE_FRACTION, MAX_STEP_S, PERSPECTIVE_PX, REVEAL_TOTAL_S,
    TRAIL_SAMPLES, WORDMARK_WIDTH_FRACTION, ZOOM_MAX,
};
