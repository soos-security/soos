//! Star window, cover and rim rings (architect spec 2.1 "Star window", refinement N7).
//!
//! Angles are radians in the star's own y-down frame, measured from +x towards +y (the canvas
//! rotation direction). The blade of the logo star spans `[−π/2, 0]` (top tip to right tip) and
//! its half-turn `[π/2, π]`; each blade edge is the quarter circle of radius `R` centred on the
//! outer corner of its quadrant.

use std::f32::consts::{FRAC_PI_2, TAU};

/// Uniform angles of a ring (every 0.5°).
pub const RING_UNIFORM_ANGLES: usize = 720;
/// Extra angles per tip, offsets `±(k/8)²°`, `k = 1..8`.
pub const RING_TIP_ANGLES: usize = 16;
/// Angles of a ring: `RING_UNIFORM_ANGLES + 4 · RING_TIP_ANGLES`.
pub const RING_LEN: usize = RING_UNIFORM_ANGLES + 4 * RING_TIP_ANGLES;

/// Tolerance of the blade-quadrant test (`cos θ · sin θ <= QUADRANT_EPS`), so a tip computed with
/// rounding error still lies on its blade.
const QUADRANT_EPS: f32 = 1e-5;

/// Distance from the centre to the edge of the two-blade logo star at local angle `theta`:
/// `R · (a − √(max(a² − 1, 0)))` with `a = |cos θ − sin θ|` inside a blade quadrant, 0 outside.
pub fn blade_radius(theta: f32, radius: f32) -> f32 {
    if !theta.is_finite() || !radius.is_finite() || radius <= 0.0 {
        return 0.0;
    }
    let (sin, cos) = theta.sin_cos();
    // The blade quadrants are where cos and sin have opposite signs (or one is zero); the test
    // is invariant under the half-turn, which flips both signs.
    if cos * sin > QUADRANT_EPS {
        return 0.0;
    }
    let a = (cos - sin).abs();
    let r = radius * (a - (a * a - 1.0).max(0.0).sqrt());
    if r.is_finite() {
        r.clamp(0.0, radius)
    } else {
        0.0
    }
}

/// Writes the `RING_LEN` local angles of a ring into `out`, sorted ascending in `[0, 2π)`, and
/// returns how many were written.
pub fn ring_angles(out: &mut [f32]) -> usize {
    let mut all = [0.0f32; RING_LEN];
    let mut slots = all.iter_mut();
    for k in 0..RING_UNIFORM_ANGLES {
        if let Some(slot) = slots.next() {
            *slot = k as f32 * TAU / RING_UNIFORM_ANGLES as f32;
        }
    }
    for tip in 0..4u8 {
        let tau = f32::from(tip) * FRAC_PI_2;
        for k in 1..=8u8 {
            let off = (f32::from(k) / 8.0).powi(2).to_radians();
            for angle in [tau + off, tau - off] {
                if let Some(slot) = slots.next() {
                    let a = angle.rem_euclid(TAU);
                    *slot = if a < TAU { a } else { 0.0 };
                }
            }
        }
    }
    all.sort_unstable_by(f32::total_cmp);
    let count = out.len().min(RING_LEN);
    for (dst, src) in out.iter_mut().zip(all.iter()) {
        *dst = *src;
    }
    count
}

/// Writes one ring point per angle: at local angle `θ` the radius is
/// `max(blade_radius(θ, main_radius), blade_radius(θ − π/2, unfold_radius))`, and the point is
/// `centre + r · (cos(θ + rotation), sin(θ + rotation))`. Returns how many points were written
/// (`min(angles.len(), out.len())`). No allocation.
pub fn star_ring(
    angles: &[f32],
    main_radius: f32,
    unfold_radius: f32,
    rotation: f32,
    centre: [f32; 2],
    out: &mut [[f32; 2]],
) -> usize {
    let rotation = if rotation.is_finite() { rotation } else { 0.0 };
    let centre = [
        if centre[0].is_finite() {
            centre[0]
        } else {
            0.0
        },
        if centre[1].is_finite() {
            centre[1]
        } else {
            0.0
        },
    ];
    let mut written = 0usize;
    for (theta, slot) in angles.iter().zip(out.iter_mut()) {
        *slot = if theta.is_finite() {
            let r = blade_radius(*theta, main_radius)
                .max(blade_radius(theta - FRAC_PI_2, unfold_radius));
            let (sin, cos) = (theta + rotation).sin_cos();
            let p = [centre[0] + r * cos, centre[1] + r * sin];
            if p[0].is_finite() && p[1].is_finite() {
                p
            } else {
                centre
            }
        } else {
            centre
        };
        written = written.saturating_add(1);
    }
    written
}
