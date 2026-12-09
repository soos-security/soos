//! Geometry contract of the start-up brand reveal (GitHub #709 PR 2, matrix BRV3; architect spec
//! 2.1 "Geometry" and "Star window", refinements N5 and N7; `Docs/UI_MOTION.md` 12.3).
//!
//! Reference values come from the V17 prototype (`Docs/prototypes/brand_reveal_prototype.html`):
//! `OUTER_L`, `HOLE_L`, `SYM = [OUTER_L, HOLE_L, rot(OUTER_L), rot(HOLE_L)]` where `rot` is the
//! half-turn `(x, y) -> (1752 − x, 219 − y)`; the `out` title mode (`ltr[i] = { s: 0, e: lengthAt(...) }`
//! at `(0, 164.25)`, `(199.03, 54.75)`, `(1752, 54.75)`, `(1552.97, 164.25)`); `unroll`;
//! `drawLaser` (`step = f.star ? .8 : 5.5, n = 34`, trails only on `[0, 2]`); the star blades of
//! the architect spec. Exact arc lengths were computed from the path data with 2000 segments per
//! cubic: outer 2905.535, counter 1489.967, star blade 528.510; `lengthAt` 1177.047 and 817.733.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::manual_range_contains,
    clippy::float_cmp,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use common::{close, close_pt, count_allocations};
use soos_brand_reveal::{
    blade_radius, flatten, length_at_point, point_at_length, polyline_length, ring_angles,
    star_ring, trace_one_way, trail, unroll, Front, LASER_CONTOURS, RING_LEN, RING_TIP_ANGLES,
    RING_UNIFORM_ANGLES, STAR_CONTOURS, STAR_SIDE, STAR_TRAIL_STEP, TRAIL_SAMPLES, WORDMARK_CENTRE,
    WORDMARK_CONTOURS, WORDMARK_SIZE, WORDMARK_UNROLL_END_POINTS, WORD_TRAIL_STEP,
};

const SEGMENTS: usize = 16;
const OUTER_LEN: f32 = 2905.535;
const HOLE_LEN: f32 = 1489.967;
const STAR_LEN: f32 = 528.510;
/// Star blade radius in its own units (half of 296).
const R: f32 = 148.0;

fn square() -> Vec<[f32; 2]> {
    vec![
        [0.0, 0.0],
        [100.0, 0.0],
        [100.0, 100.0],
        [0.0, 100.0],
        [0.0, 0.0],
    ]
}

fn wordmark(i: usize) -> Vec<[f32; 2]> {
    let p = flatten(WORDMARK_CONTOURS[i], SEGMENTS);
    assert!(p.len() >= 3, "wordmark contour {i} flattens to a polyline");
    p
}

fn star(i: usize) -> Vec<[f32; 2]> {
    let p = flatten(STAR_CONTOURS[i], SEGMENTS);
    assert!(p.len() >= 3, "star contour {i} flattens to a polyline");
    p
}

/// Signed area (shoelace) in a y-down frame.
fn signed_area(p: &[[f32; 2]]) -> f32 {
    p.windows(2)
        .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
        .sum::<f32>()
        / 2.0
}

fn bbox(polys: &[Vec<[f32; 2]>]) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    for p in polys.iter().flatten() {
        b[0] = b[0].min(p[0]);
        b[1] = b[1].max(p[0]);
        b[2] = b[2].min(p[1]);
        b[3] = b[3].max(p[1]);
    }
    b
}

/// Independent reference of the blade radius: the blade edge is the quarter circle of radius R
/// centred on the outer corner of its quadrant (`M148 148V0C148 81.7381 214.262 148 296 148Z`).
fn ref_blade(theta: f32, radius: f32) -> f32 {
    let t = theta.rem_euclid(TAU);
    let in_blade =
        t >= 3.0 * FRAC_PI_2 - 1e-6 || t <= 1e-6 || (t >= FRAC_PI_2 - 1e-6 && t <= PI + 1e-6);
    if !in_blade {
        return 0.0;
    }
    let a = (theta.cos() - theta.sin()).abs();
    radius * (a - (a * a - 1.0).max(0.0).sqrt())
}

// ---------------------------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv3_geometry_constants_match_prototype() {
    assert_eq!(WORDMARK_SIZE, [1752.0, 219.0]);
    assert_eq!(WORDMARK_CENTRE, [876.0, 109.5]);
    assert_eq!(STAR_SIDE, 296.0);
    assert_eq!(
        LASER_CONTOURS,
        [0, 2],
        "laser trails only on the two outer contours"
    );
    assert_eq!(WORD_TRAIL_STEP, 5.5, "drawLaser step on the wordmark");
    assert_eq!(STAR_TRAIL_STEP, 0.8, "drawLaser step on the star");
    assert_eq!(TRAIL_SAMPLES, 34);
    assert_eq!(
        WORDMARK_UNROLL_END_POINTS,
        [
            [0.0, 164.25],
            [199.03, 54.75],
            [1752.0, 54.75],
            [1552.97, 164.25]
        ],
        "the `out` mode meeting points (ltr[i].e)"
    );
}

// ---------------------------------------------------------------------------------------------
// Wordmark union contours (F1)
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv3_wordmark_contours_start_at_their_origin_and_close() {
    let starts = [
        [876.0, 109.5],
        [821.25, 164.25],
        [876.0, 109.5],
        [930.75, 54.75],
    ];
    for (i, start) in starts.iter().enumerate() {
        let p = wordmark(i);
        close_pt(p[0], *start, 1e-3, "contour start");
        close_pt(
            *p.last().unwrap(),
            p[0],
            1e-3,
            "contour closes on its start",
        );
    }
}

#[test]
fn test_brv3_wordmark_right_half_is_the_half_turn_of_the_left() {
    for (left, right) in [(0, 2), (1, 3)] {
        let l = wordmark(left);
        let r = wordmark(right);
        assert_eq!(l.len(), r.len(), "same command sequence");
        for (a, b) in l.iter().zip(&r) {
            close_pt(
                *b,
                [1752.0 - a[0], 219.0 - a[1]],
                1e-2,
                "half-turn about the centre",
            );
        }
    }
}

#[test]
fn test_brv3_wordmark_extent_lengths_and_winding() {
    let all: Vec<_> = (0..4).map(wordmark).collect();
    let b = bbox(&all);
    close(b[0], 0.0, 1e-3, "left edge");
    close(b[1], 1752.0, 1e-3, "right edge");
    close(b[2], 0.0, 1e-3, "top edge");
    close(b[3], 219.0, 1e-3, "bottom edge");
    for i in [0, 2] {
        close(
            polyline_length(&all[i]),
            OUTER_LEN,
            1.0,
            "outer contour length",
        );
    }
    for i in [1, 3] {
        close(
            polyline_length(&all[i]),
            HOLE_LEN,
            0.5,
            "counter contour length",
        );
    }
    // The counters wind against the outer contours, so a nonzero fill leaves them open.
    let outer = signed_area(&all[0]);
    let hole = signed_area(&all[1]);
    close(outer, 175_330.8, 900.0, "outer area");
    close(hole, -51_624.4, 300.0, "counter area (opposite winding)");
}

// ---------------------------------------------------------------------------------------------
// Star contours
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv3_star_contours_start_at_centre_and_are_half_turns() {
    let a = star(0);
    let b = star(1);
    close_pt(a[0], [148.0, 148.0], 1e-3, "blade A starts at the centre");
    close_pt(b[0], [148.0, 148.0], 1e-3, "blade B starts at the centre");
    close_pt(*a.last().unwrap(), a[0], 1e-3, "blade A closes");
    let ba = bbox(std::slice::from_ref(&a));
    for (got, want) in ba.iter().zip([148.0, 296.0, 0.0, 148.0]) {
        close(*got, want, 1e-3, "blade A spans the top-right quadrant");
    }
    close(polyline_length(&a), STAR_LEN, 0.3, "blade length");
    assert_eq!(a.len(), b.len());
    for (p, q) in a.iter().zip(&b) {
        close_pt(
            *q,
            [296.0 - p[0], 296.0 - p[1]],
            1e-2,
            "blade B = half-turn of A",
        );
    }
    // The curved edge is the quarter circle of radius 148 about (296, 0).
    for p in a.iter().filter(|p| p[0] > 148.5 && p[1] < 147.5) {
        let d = ((p[0] - 296.0).powi(2) + p[1].powi(2)).sqrt();
        close(d, 148.0, 0.1, "blade edge on the quarter circle");
    }
}

// ---------------------------------------------------------------------------------------------
// flatten, lengths, points
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv3_flatten_commands_and_segments() {
    let sq = flatten("M0 0H100V100L0 100Z", 8);
    assert_eq!(sq, square(), "M/H/V/L/Z flatten to their corners, closed");
    let cubic = flatten("M0 0C0 10 10 10 10 0Z", 8);
    assert_eq!(cubic.len(), 10, "start + 8 cubic segments + closing point");
    close_pt(cubic[4], [5.0, 7.5], 1e-4, "cubic midpoint");
    let one = flatten("M0 0C0 10 10 10 10 0Z", 0);
    assert_eq!(one.len(), 3, "0 segments per cubic is read as 1");
    for bad in [
        "",
        "M",
        "M1",
        "Mx y",
        "Q0 0 1 1",
        "M0 0C1 2 3",
        "M0 0 C nan 1 2 3 4 5",
    ] {
        let p = flatten(bad, 8);
        assert!(
            p.is_empty(),
            "malformed path {bad:?} yields nothing, got {p:?}"
        );
    }
}

#[test]
fn test_brv3_polyline_length_and_point_at_length() {
    let sq = square();
    close(polyline_length(&sq), 400.0, 1e-4, "square perimeter");
    close(polyline_length(&[]), 0.0, 0.0, "empty polyline");
    close(polyline_length(&[[3.0, 4.0]]), 0.0, 0.0, "single point");
    close_pt(point_at_length(&sq, 0.0), [0.0, 0.0], 1e-4, "start");
    close_pt(
        point_at_length(&sq, 150.0),
        [100.0, 50.0],
        1e-4,
        "mid second edge",
    );
    close_pt(
        point_at_length(&sq, 399.0),
        [0.0, 1.0],
        1e-4,
        "near the end",
    );
    close_pt(point_at_length(&sq, -5.0), [0.0, 0.0], 1e-4, "clamped at 0");
    close_pt(
        point_at_length(&sq, 500.0),
        [0.0, 0.0],
        1e-4,
        "clamped at L",
    );
    close_pt(
        point_at_length(&[[3.0, 4.0]], 9.0),
        [3.0, 4.0],
        1e-6,
        "single point",
    );
    let p = point_at_length(&sq, f32::NAN);
    assert!(
        p[0].is_finite() && p[1].is_finite(),
        "NaN length stays finite"
    );
    let e = point_at_length(&[], 1.0);
    assert!(
        e[0].is_finite() && e[1].is_finite(),
        "empty polyline stays finite"
    );
}

#[test]
fn test_brv3_length_at_point_finds_the_unroll_ends() {
    let sq = square();
    close(
        length_at_point(&sq, [100.0, 50.0]),
        150.0,
        1e-3,
        "on the square",
    );
    close(
        length_at_point(&sq, [50.0, -3.0]),
        50.0,
        1e-3,
        "nearest point",
    );
    let expected = [1177.047, 817.733, 1177.047, 817.733];
    for (i, want) in expected.iter().enumerate() {
        let p = wordmark(i);
        close(
            length_at_point(&p, WORDMARK_UNROLL_END_POINTS[i]),
            *want,
            1.0,
            "lengthAt of the meeting point",
        );
    }
}

// ---------------------------------------------------------------------------------------------
// unroll, one-way trace, trail
// ---------------------------------------------------------------------------------------------

fn front(at: f32, back: f32, travelled: f32) -> Front {
    Front {
        at,
        back,
        travelled,
    }
}

#[track_caller]
fn same_front(got: Front, want: Front) {
    close(got.at, want.at, 1e-3, "front.at");
    close(got.back, want.back, 0.0, "front.back");
    close(got.travelled, want.travelled, 1e-3, "front.travelled");
}

#[test]
fn test_brv3_unroll_runs_both_ways_and_meets_at_the_end() {
    // d1 = mod(e − s, L) || L, d2 = L − d1; fronts [mod(s + q d1), −1, q d1], [mod(s − q d2), +1, q d2]
    let [a, b] = unroll(400.0, 0.0, 100.0, 0.0);
    same_front(a, front(0.0, -1.0, 0.0));
    same_front(b, front(0.0, 1.0, 0.0));
    let [a, b] = unroll(400.0, 0.0, 100.0, 0.5);
    same_front(a, front(50.0, -1.0, 50.0));
    same_front(b, front(250.0, 1.0, 150.0));
    let [a, b] = unroll(400.0, 0.0, 100.0, 1.0);
    same_front(a, front(100.0, -1.0, 100.0));
    same_front(b, front(100.0, 1.0, 300.0));
    // Wrap-around start.
    let [a, b] = unroll(400.0, 350.0, 50.0, 0.5);
    same_front(a, front(0.0, -1.0, 50.0));
    same_front(b, front(200.0, 1.0, 150.0));
    // end == start: the forward front runs the whole contour.
    let [a, b] = unroll(400.0, 0.0, 0.0, 0.5);
    same_front(a, front(200.0, -1.0, 200.0));
    same_front(b, front(0.0, 1.0, 0.0));
    // On the real outer contour both fronts meet at (0, 164.25).
    let p = wordmark(0);
    let len = polyline_length(&p);
    let end = length_at_point(&p, WORDMARK_UNROLL_END_POINTS[0]);
    let [a, b] = unroll(len, 0.0, end, 1.0);
    close_pt(
        point_at_length(&p, a.at),
        [0.0, 164.25],
        1.0,
        "forward front ends",
    );
    close_pt(
        point_at_length(&p, b.at),
        [0.0, 164.25],
        1.0,
        "backward front ends",
    );
    close(
        a.travelled + b.travelled,
        len,
        1e-2,
        "together they cover the contour",
    );
}

#[test]
fn test_brv3_star_traces_one_way_from_the_centre() {
    same_front(trace_one_way(STAR_LEN, 0.0), front(0.0, -1.0, 0.0));
    same_front(trace_one_way(STAR_LEN, 0.5), front(264.255, -1.0, 264.255));
    same_front(
        trace_one_way(STAR_LEN, 1.0),
        front(STAR_LEN, -1.0, STAR_LEN),
    );
}

#[test]
fn test_brv3_trail_samples_behind_the_front() {
    let sq = square();
    let mut out = [[f32::NAN; 2]; 8];
    let n = trail(&sq, 150.0, -1.0, 12.0, 5.0, 4, &mut out);
    assert_eq!(n, 5, "n + 1 samples");
    let want = [
        [100.0, 50.0],
        [100.0, 45.0],
        [100.0, 40.0],
        [100.0, 38.0],
        [100.0, 38.0],
    ];
    for (got, w) in out.iter().zip(want) {
        close_pt(*got, w, 1e-3, "trail capped by the travelled distance");
    }
    let n = trail(&sq, 398.0, 1.0, 1000.0, 5.0, 2, &mut out);
    assert_eq!(n, 3);
    close_pt(out[0], [0.0, 2.0], 1e-3, "front");
    close_pt(out[1], [3.0, 0.0], 1e-3, "wraps past the start");
    close_pt(out[2], [8.0, 0.0], 1e-3, "wraps past the start");
    let mut short = [[0.0; 2]; 3];
    assert_eq!(
        trail(&sq, 150.0, -1.0, 12.0, 5.0, 34, &mut short),
        3,
        "never writes past the buffer"
    );
    let p = wordmark(0);
    let mut laser = [[0.0; 2]; 35];
    let n = trail(
        &p,
        100.0,
        -1.0,
        100.0,
        WORD_TRAIL_STEP,
        TRAIL_SAMPLES,
        &mut laser,
    );
    assert_eq!(n, 35, "34 segments = 35 samples");
    close_pt(laser[34], p[0], 1e-2, "a short trail stops at the start");
}

// ---------------------------------------------------------------------------------------------
// Star window (F6, N7)
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv3_blade_radius_tips_inside_and_outside() {
    for tip in [0.0, -FRAC_PI_2, FRAC_PI_2, PI, 3.0 * FRAC_PI_2, TAU, -PI] {
        close(blade_radius(tip, R), R, 1e-3 * R, "R on every tip");
    }
    close(
        blade_radius(-FRAC_PI_4, R),
        61.303_6,
        1e-2,
        "R(√2 − 1) mid blade",
    );
    close(
        blade_radius(3.0 * FRAC_PI_4, R),
        61.303_6,
        1e-2,
        "mid of the half-turn blade",
    );
    close(
        blade_radius(-PI / 6.0, R),
        64.442_2,
        1e-2,
        "on the quarter circle at −30°",
    );
    close(
        blade_radius(7.0 * FRAC_PI_4, R),
        61.303_6,
        1e-2,
        "angles are read modulo 2π",
    );
    for outside in [
        FRAC_PI_4,
        -3.0 * FRAC_PI_4,
        FRAC_PI_4 + 0.3,
        5.0 * FRAC_PI_4,
    ] {
        close(blade_radius(outside, R), 0.0, 1e-6, "0 outside the blades");
    }
}

#[test]
fn test_brv3_blade_radius_is_half_turn_symmetric_and_clamped() {
    for i in 0..=3600 {
        let theta = -2.0 * PI + i as f32 * (4.0 * PI / 3600.0);
        let r = blade_radius(theta, R);
        assert!(
            r.is_finite() && r >= 0.0 && r <= R * (1.0 + 1e-5),
            "blade_radius({theta}) = {r}"
        );
        close(
            blade_radius(theta + PI, R),
            r,
            1e-3 * R,
            "half-turn symmetric",
        );
        close(r, ref_blade(theta, R), 1e-3 * R, "quarter-circle rule");
    }
    for theta in [1e-7, -1e-7, FRAC_PI_2 + 1e-7, 1e4, -1e4, f32::MAX] {
        assert!(
            blade_radius(theta, R).is_finite(),
            "a² − 1 is clamped at {theta}"
        );
    }
    close(blade_radius(-FRAC_PI_4, R), 61.303_6, 1e-2, "real radius");
}

#[test]
fn test_brv3_ring_angles_are_uniform_plus_clustered_tips() {
    assert_eq!(RING_UNIFORM_ANGLES, 720);
    assert_eq!(RING_TIP_ANGLES, 16);
    assert_eq!(RING_LEN, 784);
    let mut out = vec![f32::NAN; 800];
    assert_eq!(ring_angles(&mut out), 784);
    let a = &out[..784];
    assert!(
        a.iter().all(|x| (0.0..TAU).contains(x)),
        "every angle in [0, 2π)"
    );
    assert!(a.windows(2).all(|w| w[0] <= w[1]), "sorted ascending");
    let has = |x: f32| a.iter().any(|y| (y - x.rem_euclid(TAU)).abs() < 2e-6);
    for k in 0..720 {
        assert!(has(k as f32 * TAU / 720.0), "uniform angle {k} × 0.5°");
    }
    for tip in 0..4 {
        let tau = tip as f32 * FRAC_PI_2;
        for k in 1..=8 {
            let off = (k as f32 / 8.0).powi(2).to_radians();
            assert!(has(tau + off), "tip {tip} + ({k}/8)²°");
            assert!(has(tau - off), "tip {tip} − ({k}/8)²°");
        }
    }
    let mut short = [0.0f32; 10];
    assert_eq!(ring_angles(&mut short), 10, "never writes past the buffer");
}

#[test]
fn test_brv3_star_ring_reaches_the_tips_at_any_rotation() {
    let mut angles = vec![0.0f32; 784];
    let n = ring_angles(&mut angles);
    assert_eq!(n, 784);
    let mut out = vec![[0.0f32; 2]; 784];
    let centre = [400.0, 300.0];
    for i in 0..100 {
        let rotation = i as f32 * 0.0731;
        let written = star_ring(&angles[..n], 100.0, 100.0, rotation, centre, &mut out);
        assert_eq!(written, 784);
        let mut max_r = 0.0f32;
        for (theta, p) in angles[..n].iter().zip(&out) {
            let want = ref_blade(*theta, 100.0).max(ref_blade(theta - FRAC_PI_2, 100.0));
            let dx = p[0] - centre[0];
            let dy = p[1] - centre[1];
            let r = (dx * dx + dy * dy).sqrt();
            close(r, want, 0.05, "ring radius = four-blade rule");
            if r > 1.0 {
                let ang = dy.atan2(dx);
                let d = (ang - (theta + rotation)).rem_euclid(TAU);
                assert!(d < 1e-3 || d > TAU - 1e-3, "ring rotated by `rotation`");
            }
            max_r = max_r.max(r);
        }
        close(max_r, 100.0, 1e-3 * 100.0, "the tips are reached exactly");
    }
    // Before the unfold only the two logo blades exist.
    star_ring(&angles[..n], 100.0, 0.0, 0.0, centre, &mut out);
    let quarter = angles[..n]
        .iter()
        .position(|t| (*t - FRAC_PI_4).abs() < 1e-2)
        .unwrap();
    close_pt(
        out[quarter],
        centre,
        1e-3,
        "no blade at 45° before the unfold",
    );
    let mut short = vec![[0.0f32; 2]; 5];
    assert_eq!(
        star_ring(&angles[..n], 100.0, 100.0, 0.0, centre, &mut short),
        5,
        "never writes past the buffer"
    );
}

#[test]
fn test_brv3_per_frame_geometry_does_not_allocate() {
    // Buffers and contours are built once, outside the measured frame loop.
    let outer = wordmark(0);
    let len = polyline_length(&outer);
    let mut trail_buf = [[0.0f32; 2]; 35];
    let mut angles = vec![0.0f32; 784];
    let n = ring_angles(&mut angles);
    let mut ring = vec![[0.0f32; 2]; 784];
    let mut checksum = 0.0f32;
    let allocated = count_allocations(|| {
        for i in 0..120 {
            let q = i as f32 / 119.0;
            for f in unroll(len, 0.0, 1177.047, q) {
                let w = trail(&outer, f.at, f.back, f.travelled, 5.5, 34, &mut trail_buf);
                checksum += w as f32 + trail_buf[0][0];
            }
            checksum += point_at_length(&outer, q * len)[1];
            checksum += blade_radius(q * TAU, R);
            checksum += star_ring(&angles[..n], 50.0, 50.0 * q, q, [0.0, 0.0], &mut ring) as f32;
        }
    });
    assert_eq!(allocated, 0, "no allocation per frame (12.1 budget, BRV3)");
    assert!(checksum.is_finite());
    assert_eq!(n, 784, "the ring really was computed");
    close(
        blade_radius(0.0, R),
        R,
        1e-3 * R,
        "the geometry really was computed",
    );
}

// ---------------------------------------------------------------------------------------------
// Totality of the per-frame functions (auditor constraint C10, test T6)
// ---------------------------------------------------------------------------------------------

#[track_caller]
fn finite_pt(p: [f32; 2], what: &str) {
    assert!(
        p[0].is_finite() && p[1].is_finite(),
        "{what}: point {p:?} is not finite"
    );
}

#[track_caller]
fn finite_front(f: Front, what: &str) {
    assert!(
        f.at.is_finite() && f.back.is_finite() && f.travelled.is_finite(),
        "{what}: front {f:?} is not finite"
    );
}

#[test]
fn test_brv3_degenerate_inputs_stay_finite() {
    // unroll / trace_one_way: `rem_euclid(0.0)` is NaN, so a zero or non-finite length, start,
    // end or progress must still give finite fronts.
    for (len, start, end, q) in [
        (0.0, 0.0, 0.0, 0.5),
        (f32::NAN, 0.0, 100.0, 0.5),
        (400.0, f32::NAN, 100.0, 0.5),
        (400.0, 0.0, f32::NAN, 0.5),
        (400.0, 0.0, 100.0, f32::NAN),
        (f32::INFINITY, 0.0, 100.0, 0.5),
        (-400.0, 0.0, 100.0, 0.5),
        (400.0, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY),
    ] {
        for f in unroll(len, start, end, q) {
            finite_front(f, &format!("unroll({len}, {start}, {end}, {q})"));
        }
    }
    for (len, q) in [
        (0.0, 0.5),
        (f32::NAN, 0.5),
        (f32::INFINITY, 0.5),
        (STAR_LEN, f32::NAN),
        (-1.0, 0.5),
    ] {
        finite_front(trace_one_way(len, q), &format!("trace_one_way({len}, {q})"));
    }

    // point_at_length / blade_radius on degenerate inputs.
    let sq = square();
    for length in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        finite_pt(
            point_at_length(&sq, length),
            "point_at_length(square, ±inf/NaN)",
        );
        finite_pt(
            point_at_length(&[], length),
            "point_at_length(empty, ±inf/NaN)",
        );
    }
    let degenerate = [[f32::NAN, 1.0], [2.0, f32::INFINITY], [0.0, 0.0]];
    finite_pt(
        point_at_length(&degenerate, 1.0),
        "point_at_length(non-finite polyline)",
    );
    for (theta, radius) in [
        (f32::NAN, R),
        (f32::INFINITY, R),
        (0.3, f32::NAN),
        (0.0, f32::INFINITY),
        (FRAC_PI_4, f32::INFINITY),
    ] {
        assert!(
            blade_radius(theta, radius).is_finite(),
            "blade_radius({theta}, {radius}) is finite"
        );
    }

    // trail: never past `out`, every written point finite, `min(n + 1, out.len())` written.
    let mut out = [[0.0f32; 2]; 8];
    let written = trail(&[], 10.0, -1.0, 50.0, 5.0, 4, &mut out);
    assert!(
        written <= out.len(),
        "empty polyline: {written} > {}",
        out.len()
    );
    for p in &out[..written] {
        finite_pt(*p, "trail on an empty polyline");
    }
    for (at, back, travelled) in [
        (f32::NAN, -1.0, 12.0),
        (150.0, f32::NAN, 12.0),
        (150.0, -1.0, f32::NAN),
        (f32::INFINITY, 1.0, f32::INFINITY),
    ] {
        let mut out = [[f32::NAN; 2]; 8];
        let written = trail(&sq, at, back, travelled, 5.0, 4, &mut out);
        assert_eq!(
            written, 5,
            "trail(square, {at}, {back}, {travelled}): n + 1 samples"
        );
        for p in &out[..written] {
            finite_pt(*p, &format!("trail(square, {at}, {back}, {travelled})"));
        }
    }
    for step in [0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut out = [[f32::NAN; 2]; 8];
        let written = trail(&sq, 150.0, -1.0, 12.0, step, 4, &mut out);
        assert_eq!(written, 5, "trail with step {step}: n + 1 samples");
        for p in &out[..written] {
            finite_pt(*p, &format!("trail with step {step}"));
        }
    }
    let mut short = [[f32::NAN; 2]; 3];
    let written = trail(&sq, 150.0, -1.0, 12.0, 5.0, usize::MAX, &mut short);
    assert_eq!(
        written, 3,
        "n = usize::MAX never overflows nor writes past out"
    );
    for p in &short {
        finite_pt(*p, "trail with n = usize::MAX");
    }

    // star_ring: non-finite radii and rotation give finite points, one per angle.
    let angles = [0.0, 0.1, FRAC_PI_4, 1.0, PI, 4.0, 3.0 * FRAC_PI_2, 6.0];
    let mut ring = [[f32::NAN; 2]; 8];
    let written = star_ring(
        &angles,
        f32::NAN,
        f32::INFINITY,
        f32::NAN,
        [0.0, 0.0],
        &mut ring,
    );
    assert_eq!(written, angles.len(), "one point per angle");
    for p in &ring[..written] {
        finite_pt(*p, "star_ring(NaN, inf, NaN)");
    }
    let mut ring = [[f32::NAN; 2]; 8];
    let written = star_ring(
        &[f32::NAN, f32::INFINITY, 0.5],
        100.0,
        100.0,
        0.0,
        [f32::NAN, 0.0],
        &mut ring,
    );
    assert!(written <= 3, "never more points than angles");
    for p in &ring[..written] {
        finite_pt(*p, "star_ring(non-finite angles and centre)");
    }

    // flatten clamps segments_per_cubic to [1, 256] (bounded allocation).
    let one = flatten(STAR_CONTOURS[0], 1);
    assert!(
        one.len() >= 3,
        "the star blade flattens with one segment per cubic"
    );
    assert_eq!(flatten(STAR_CONTOURS[0], 0), one, "0 segments is read as 1");
    let max = flatten(STAR_CONTOURS[0], 256);
    assert!(max.len() > one.len(), "256 segments per cubic is honoured");
    let huge = flatten(STAR_CONTOURS[0], usize::MAX);
    assert!(
        huge.len() <= max.len(),
        "segments_per_cubic is clamped to 256: {} > {}",
        huge.len(),
        max.len()
    );
}
