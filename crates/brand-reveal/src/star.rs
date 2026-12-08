//! Star window, cover and rim rings (architect spec 2.1 "Star window", refinement N7).
//!
//! Angles are radians in the star's own y-down frame, measured from +x towards +y (the canvas
//! rotation direction). The blade of the logo star spans `[−π/2, 0]` (top tip to right tip) and
//! its half-turn `[π/2, π]`; each blade edge is the quarter circle of radius `R` centred on the
//! outer corner of its quadrant.
//!
//! TDD Red stub (GitHub #709 PR 2): signatures only; every body returns a neutral, deliberately
//! wrong value so the contract tests fail on their assertions. Replaced in Phase 4.

/// Uniform angles of a ring (every 0.5°).
pub const RING_UNIFORM_ANGLES: usize = 0;
/// Extra angles per tip, offsets `±(k/8)²°`, `k = 1..8`.
pub const RING_TIP_ANGLES: usize = 0;
/// Angles of a ring: `RING_UNIFORM_ANGLES + 4 · RING_TIP_ANGLES`.
pub const RING_LEN: usize = 0;

/// Distance from the centre to the edge of the two-blade logo star at local angle `theta`:
/// `R · (a − √(max(a² − 1, 0)))` with `a = |cos θ − sin θ|` inside a blade quadrant, 0 outside.
pub fn blade_radius(_theta: f32, _radius: f32) -> f32 {
    0.0
}

/// Writes the `RING_LEN` local angles of a ring into `out`, sorted ascending in `[0, 2π)`, and
/// returns how many were written.
pub fn ring_angles(_out: &mut [f32]) -> usize {
    0
}

/// Writes one ring point per angle: at local angle `θ` the radius is
/// `max(blade_radius(θ, main_radius), blade_radius(θ − π/2, unfold_radius))`, and the point is
/// `centre + r · (cos(θ + rotation), sin(θ + rotation))`. Returns how many points were written
/// (`min(angles.len(), out.len())`). No allocation.
pub fn star_ring(
    _angles: &[f32],
    _main_radius: f32,
    _unfold_radius: f32,
    _rotation: f32,
    _centre: [f32; 2],
    _out: &mut [[f32; 2]],
) -> usize {
    0
}
