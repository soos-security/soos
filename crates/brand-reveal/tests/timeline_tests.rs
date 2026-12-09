//! Timeline contract of the start-up brand reveal (GitHub #709 PR 2, matrix BRV2 and the
//! per-frame allocation rule of BRV3; `Docs/UI_MOTION.md` 12.1 and 12.2; architect spec 2.1
//! "Timeline" and 2.3).
//!
//! Every expected number is computed from the V17 JavaScript of
//! `Docs/prototypes/brand_reveal_prototype.html` (VERSIONS entry `name: 'Pinwheel exit'`,
//! `outro: 8`, `intro: 7.4`, `speed: 1.25`, `end: 11.1`), with
//! `seg(t, a, b) = clamp((t − a) / (b − a))`, `inOut` (= `ease`), `outExpo` (= `expo`),
//! `outCubic` (= `cubic`) and the wall-clock mapping
//! `local(t) = t < 6.4 ? 1.25 · t : t − 6.4 + 8` (`introWall = 8 / 1.25 = 6.4`,
//! `realEnd = 11.1 − 8 + 6.4 = 9.5`). In the exit, `u = local(t) − 8 = t − 6.4`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    clippy::float_cmp,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::f32::consts::FRAC_1_SQRT_2;

use common::{close, count_allocations};
use soos_brand_reveal::{
    block_settle, cubic, depth_scale, ease, expo, frame_at, local_time, seg, Reveal, RevealFrame,
    RevealPhase, BLOCK_DEPTH_PX, BLOCK_DISTANCE_SCALE, CENTRE_GLOW_RADIUS_PX, EXIT_START_S,
    INTRO_SPEED, INTRO_ZOOM_FROM, LOGO_SIDE_FRACTION, MAX_STEP_S, PERSPECTIVE_PX, REVEAL_TOTAL_S,
    TRAIL_SAMPLES, WORDMARK_WIDTH_FRACTION, ZOOM_MAX,
};

/// Tolerance of a 0..1 progress or opacity value.
const P: f32 = 1e-4;
/// Tolerance of an angle in degrees.
const DEG: f32 = 2e-3;

fn f(t: f32) -> RevealFrame {
    frame_at(t)
}

fn every_field(fr: &RevealFrame) -> [f32; 24] {
    [
        fr.t,
        fr.logo_zoom,
        fr.word_trace,
        fr.word_fill,
        fr.word_lines,
        fr.word_sheen,
        fr.star_trace,
        fr.star_lines,
        fr.star_fill,
        fr.star_sheen,
        fr.wordmark_scale_x,
        fr.wordmark_scale_y,
        fr.star_wind_deg,
        fr.star_angle_deg,
        fr.star_scale,
        fr.unfold_scale,
        fr.window_scale,
        fr.rim_alpha,
        fr.centre_glow,
        fr.switch_knob,
        fr.glint,
        fr.refresh_turn_deg,
        fr.row_sweep,
        if fr.cover { 1.0 } else { 0.0 },
    ]
}

// ---------------------------------------------------------------------------------------------
// Constants (spec 2.1 F13) and easings
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv2_constants_match_spec() {
    assert_eq!(REVEAL_TOTAL_S, 9.5, "12.2 End at 9.50 s");
    assert_eq!(INTRO_SPEED, 1.25, "intro plays at 1.25x");
    assert_eq!(EXIT_START_S, 6.4, "exit starts at local 8 / 1.25 = 6.40 s");
    assert_eq!(
        LOGO_SIDE_FRACTION, 0.6,
        "12.3 logo is 60 % of the shorter side"
    );
    close(
        WORDMARK_WIDTH_FRACTION,
        1752.0 / 2000.0,
        1e-6,
        "wordmark width 1752/2000",
    );
    assert_eq!(INTRO_ZOOM_FROM, 0.9, "step 7 starts at 90 %");
    assert_eq!(BLOCK_DEPTH_PX, 90.0, "step 12 blocks start 90 px deep");
    assert_eq!(PERSPECTIVE_PX, 1500.0, "12.3 perspective 1500 px");
    assert_eq!(ZOOM_MAX, 40.0, "step 11 scales 1 -> 40");
    assert_eq!(TRAIL_SAMPLES, 34, "12.3 trails of 34 samples");
    assert_eq!(MAX_STEP_S, 0.05, "advance clamps dt to [0, 0.05]");
    assert_eq!(CENTRE_GLOW_RADIUS_PX, 26.0, "N5 centre glow radius 26 px");
    close(
        BLOCK_DISTANCE_SCALE,
        680.0 / 1120.0,
        1e-3,
        "step 12 d normalisation 680/1120",
    );
}

#[test]
fn test_brv2_easings_match_prototype() {
    // seg(t, a, b) = clamp((t − a) / (b − a))
    close(seg(1.5, 1.0, 2.0), 0.5, 1e-6, "seg mid");
    close(seg(0.0, 1.0, 2.0), 0.0, 1e-6, "seg before");
    close(seg(3.0, 1.0, 2.0), 1.0, 1e-6, "seg after");
    // inOut: x < .5 ? 4x³ : 1 − (−2x + 2)³ / 2
    close(ease(0.25), 0.0625, 1e-6, "ease(0.25)");
    close(ease(0.5), 0.5, 1e-6, "ease(0.5)");
    close(ease(0.75), 0.9375, 1e-6, "ease(0.75)");
    close(ease(1.0), 1.0, 1e-6, "ease(1)");
    // outExpo: x == 1 ? 1 : 1 − 2^(−10x)
    close(expo(0.5), 0.96875, 1e-6, "expo(0.5)");
    close(expo(0.0), 0.0, 1e-6, "expo(0)");
    close(expo(1.0), 1.0, 1e-6, "expo(1)");
    // outCubic: 1 − (1 − x)³
    close(cubic(0.5), 0.875, 1e-6, "cubic(0.5)");
    close(cubic(1.0), 1.0, 1e-6, "cubic(1)");
}

#[test]
fn test_brv2_local_time_maps_wall_clock_to_prototype_time() {
    // local(t) = t < 6.4 ? 1.25 t : t − 6.4 + 8
    close(local_time(0.0), 0.0, 1e-6, "local(0)");
    close(local_time(1.0), 1.25, 1e-5, "local(1)");
    close(
        local_time(6.399),
        7.99875,
        1e-4,
        "local just before the exit",
    );
    close(local_time(6.4), 8.0, 1e-4, "local(6.4)");
    close(local_time(7.0), 8.6, 1e-4, "local(7)");
    close(local_time(9.5), 11.1, 1e-4, "local(9.5) = prototype end");
}

// ---------------------------------------------------------------------------------------------
// 12.2 steps: boundaries and mid-step goldens (F12)
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv2_step1_plain_splash_until_0_88() {
    for t in [0.0, 0.3, 0.6, 0.879] {
        let fr = f(t);
        close(fr.word_trace, 0.0, P, "no tracing before 0.88");
        close(fr.word_fill, 0.0, P, "no fill");
        close(fr.star_trace, 0.0, P, "no star");
        close(fr.star_fill, 0.0, P, "no star fill");
        close(fr.window_scale, 0.0, P, "no window");
        close(fr.centre_glow, 0.0, P, "no glow");
        assert!(fr.cover, "the splash cover is up at {t}");
        assert!(fr.wordmark_visible);
    }
}

#[test]
fn test_brv2_step2_wordmark_unroll_0_88_to_2_72() {
    // titleQ = inOut(seg(local, 1.1, 3.4)); local = 1.25 t
    close(f(0.88).word_trace, 0.0, P, "starts at 0.88");
    close(f(1.34).word_trace, 0.0625, P, "quarter: inOut(0.25)");
    close(f(1.8).word_trace, 0.5, P, "mid: inOut(0.5)");
    close(f(2.72).word_trace, 1.0, P, "ends at 2.72");
    close(f(3.5).word_trace, 1.0, P, "stays traced");
}

#[test]
fn test_brv2_step3_wordmark_fill_and_line_fade() {
    // fill = inOut(seg(local, 3, 4)); line = 1 − seg(local, 3.4, 4.2)
    close(f(2.4).word_fill, 0.0, P, "fill starts at 2.40");
    close(f(2.72).word_fill, 0.256, P, "fill at 2.72: inOut(0.4)");
    close(f(2.8).word_fill, 0.5, P, "fill mid");
    close(f(3.2).word_fill, 1.0, P, "fill ends at 3.20");
    close(f(2.72).word_lines, 1.0, P, "lines start fading at 2.72");
    close(f(3.04).word_lines, 0.5, P, "lines mid");
    close(f(3.36).word_lines, 0.0, P, "lines gone at 3.36");
}

#[test]
fn test_brv2_step4_pink_sheen_3_12_to_4_00() {
    // sheen = inOut(seg(local, 3.9, 5))
    close(f(3.12).word_sheen, 0.0, P, "sheen starts at 3.12");
    close(f(3.56).word_sheen, 0.5, P, "sheen mid");
    close(f(4.0).word_sheen, 1.0, P, "sheen ends at 4.00");
}

#[test]
fn test_brv2_step5_star_traced_3_52_to_4_72() {
    // starD = inOut(seg(local, 4.4, 5.9)); starLine opacity = local < 4.4 ? 0 : 1 − seg(local, 6, 6.7)
    close(f(3.52).star_trace, 0.0, P, "star trace starts at 3.52");
    close(f(4.12).star_trace, 0.5, P, "star trace mid");
    close(f(4.72).star_trace, 1.0, P, "star trace ends at 4.72");
    close(f(3.4).star_lines, 0.0, P, "no star line before 3.52");
    close(f(4.0).star_lines, 1.0, P, "star line drawn while tracing");
}

#[test]
fn test_brv2_step6_star_fill_and_white_sheen() {
    // starFill = inOut(seg(local, 5.6, 6.5)); starSheen = inOut(seg(local, 6.3, 7.2))
    close(f(4.48).star_fill, 0.0, P, "star fill starts at 4.48");
    close(f(4.84).star_fill, 0.5, P, "star fill mid");
    close(f(5.2).star_fill, 1.0, P, "star fill ends at 5.20");
    close(f(5.04).star_sheen, 0.0, P, "white sheen starts at 5.04");
    close(f(5.4).star_sheen, 0.5, P, "white sheen mid");
    close(f(5.76).star_sheen, 1.0, P, "white sheen ends at 5.76");
    // star line fades 1 − seg(local, 6, 6.7): wall 4.80–5.36
    close(f(4.8).star_lines, 1.0, P, "star line fade starts at 4.80");
    close(f(5.12).star_lines, 0.428_571, P, "star line fade at 5.12");
    close(f(5.36).star_lines, 0.0, P, "star line gone at 5.36");
}

#[test]
fn test_brv2_step7_logo_zoom_0_9_to_1() {
    // zoom = lerp(.9, 1, outCubic(seg(local, 0, 7.4)))
    close(f(0.0).logo_zoom, 0.9, P, "starts at 90 %");
    close(f(0.5).logo_zoom, 0.923_258, P, "zoom at 0.5");
    close(f(2.0).logo_zoom, 0.970_967, P, "zoom at 2.0");
    close(f(3.0).logo_zoom, 0.988, P, "zoom at 3.0");
    close(f(5.92).logo_zoom, 1.0, P, "100 % at 5.92");
    close(f(7.0).logo_zoom, 1.0, P, "stays 100 % in the exit");
}

#[test]
fn test_brv2_step8_wordmark_crt_switch_off() {
    // sy = lerp(1, .012, inOut(seg(u, 0, .28))); sx = 1 − seg(u, .24, .46)^2.2
    close(f(6.3).wordmark_scale_y, 1.0, P, "no CRT before 6.40");
    close(f(6.4).wordmark_scale_y, 1.0, P, "sy starts at 6.40");
    close(f(6.54).wordmark_scale_y, 0.506, P, "sy mid");
    close(f(6.5).wordmark_scale_y, 0.819_971, P, "sy at 6.50");
    close(f(6.68).wordmark_scale_y, 0.012, P, "sy at 1.2 % at 6.68");
    close(f(6.64).wordmark_scale_x, 1.0, P, "sx starts at 6.64");
    close(f(6.715).wordmark_scale_x, 0.906_286, P, "sx at 6.715");
    close(f(6.76).wordmark_scale_x, 0.736_446, P, "sx at 6.76");
    close(f(6.86).wordmark_scale_x, 0.0, P, "sx 0 at 6.86");
    assert!(f(6.85).wordmark_visible, "wordmark drawn until u = .46");
    assert!(!f(6.87).wordmark_visible, "wordmark gone after 6.86");
}

#[test]
fn test_brv2_step9_star_winds_back_to_minus_10() {
    // wind = −10 · outCubic(seg(u, .18, .45))
    close(f(6.58).star_wind_deg, 0.0, DEG, "wind starts at 6.58");
    close(f(6.64).star_wind_deg, -5.294_925, DEG, "wind at 6.64");
    close(f(6.715).star_wind_deg, -8.75, DEG, "wind mid");
    close(f(6.85).star_wind_deg, -10.0, DEG, "−10° at 6.85");
    close(
        f(6.715).star_angle_deg,
        -8.75,
        DEG,
        "angle = wind before the spin",
    );
}

#[test]
fn test_brv2_step10_star_unfolds_6_85_to_7_20() {
    // k90 = u < .45 ? 0 : k1 · outCubic(seg(u, .45, .8))
    close(f(6.84).unfold_scale, 0.0, P, "no unfold before 6.85");
    close(f(6.92).unfold_scale, 0.493_068, 1e-3, "unfold at 6.92");
    close(f(7.0).unfold_scale, 0.856_137, 1e-3, "unfold at 7.00");
    close(
        f(7.2).unfold_scale,
        1.354_415,
        1e-3,
        "unfold done at 7.20: equal rims",
    );
    close(
        f(7.3).unfold_scale,
        f(7.3).star_scale,
        1e-4,
        "four equal blades after 7.20",
    );
}

#[test]
fn test_brv2_step11_spin_zoom_and_window() {
    // theta = wind + 135 · inOut(seg(u, .45, 1.6)); k1 = u < .45 ? 1 : 40^(p^2.1)
    close(f(6.8).star_scale, 1.0, P, "k1 = 1 before 6.85");
    close(f(7.3).star_angle_deg, 22.354_73, DEG, "theta at 7.30");
    close(f(7.4).star_angle_deg, 49.072_902, DEG, "theta at 7.40");
    close(f(7.475).star_angle_deg, 73.621_89, DEG, "theta mid");
    close(f(8.0).star_angle_deg, 125.0, DEG, "+125° at 8.00");
    close(f(9.0).star_angle_deg, 125.0, DEG, "stays at 125°");
    close(f(7.3).star_scale, 1.672_386, 2e-3, "k1 at 7.30");
    close(f(7.4).star_scale, 2.189_72, 2e-3, "k1 at 7.40");
    close(f(7.7).star_scale, 7.065_89, 1e-2, "k1 at 7.70");
    close(f(8.0).star_scale, 40.0, 1e-2, "k1 = 40 at 8.00");
    // kw = max(0, min(k1 · outCubic(seg(u, .5, .95)), k1 − .05))
    close(f(6.88).window_scale, 0.0, P, "window not open before 6.90");
    close(f(6.95).window_scale, 0.304_243, 1e-3, "window at 6.95");
    close(f(7.0).window_scale, 0.557_305, 1e-3, "window at 7.00");
    close(
        f(7.3).window_scale,
        1.622_386,
        2e-3,
        "window trails the star at 7.30",
    );
    close(
        f(7.4).window_scale,
        2.139_72,
        2e-3,
        "window = k1 − 0.05 at 7.40",
    );
    for i in 0..=230 {
        let t = 6.85 + i as f32 * 0.005;
        let fr = f(t);
        assert!(
            fr.window_scale <= fr.star_scale - 0.05 + 1e-4,
            "the window trails the star by a constant margin at {t}: {fr:?}"
        );
    }
    // edgeA = 1 − seg(u, .85, 1.3)
    close(f(7.25).rim_alpha, 1.0, P, "rim fades from 7.25");
    close(f(7.4).rim_alpha, 0.666_667, P, "rim at 7.40");
    close(f(7.475).rim_alpha, 0.5, P, "rim mid");
    close(f(7.7).rim_alpha, 0.0, P, "rim gone at 7.70");
    assert!(f(7.99).cover, "cover up until the zoom is done");
    assert!(!f(8.01).cover, "cover removed at 8.00 (pin.done)");
}

#[test]
fn test_brv2_centre_glow_6_76_to_7_08() {
    // dot = u > .36 && u < .68 ? sin(π · seg(u, .36, .68)) : 0
    close(f(6.7).centre_glow, 0.0, P, "no glow before 6.76");
    close(
        f(6.8).centre_glow,
        0.382_683,
        1e-3,
        "glow at 6.80: sin(π/8)",
    );
    close(
        f(6.84).centre_glow,
        FRAC_1_SQRT_2,
        1e-3,
        "glow at 6.84: sin(π/4)",
    );
    close(f(6.92).centre_glow, 1.0, 1e-3, "full glow at 6.92");
    close(
        f(7.0).centre_glow,
        FRAC_1_SQRT_2,
        1e-3,
        "glow at 7.00: sin(3π/4)",
    );
    close(f(7.1).centre_glow, 0.0, P, "glow gone after 7.08");
}

#[test]
fn test_brv2_step12_block_settle_and_depth_scale() {
    // k = 1 − outCubic(seg(u, .45, 1.55 + .55 d)); settle = 1 − k
    close(block_settle(6.85, 0.0), 0.0, P, "deep at 6.85");
    close(block_settle(6.0, 1.0), 0.0, P, "deep before 6.85");
    close(block_settle(7.4, 0.0), 0.875, P, "centre block at 7.40");
    close(block_settle(7.4, 1.0), 0.703_704, P, "outer block at 7.40");
    close(block_settle(7.675, 0.5), 0.936, P, "d = 0.5 at 7.675");
    close(block_settle(7.95, 0.0), 1.0, P, "centre block flat at 7.95");
    close(block_settle(8.5, 1.0), 1.0, P, "d = 1 flat at 8.50");
    close(
        block_settle(8.49, 1.0),
        0.999_999,
        1e-4,
        "d = 1 nearly flat at 8.49",
    );
    for i in 0..=200 {
        let t = 6.8 + i as f32 * 0.01;
        assert!(
            block_settle(t, 1.0) <= block_settle(t, 0.0) + 1e-6,
            "outer blocks settle last at {t}"
        );
        assert!(
            block_settle(t + 0.01, 0.4) + 1e-6 >= block_settle(t, 0.4),
            "settle never goes back at {t}"
        );
    }
    // depth = 1500 / (1500 + 90 · (1 − settle))
    close(depth_scale(0.0), 1500.0 / 1590.0, 1e-6, "deep block scale");
    close(
        depth_scale(0.5),
        1500.0 / 1545.0,
        1e-6,
        "half-settled scale",
    );
    close(depth_scale(1.0), 1.0, 1e-6, "flat block scale");
}

#[test]
fn test_brv2_depth_scale_bounds_for_any_input() {
    let lo = 1500.0 / 1590.0;
    for s in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        -1e9,
        2.0,
        1e9,
        0.25,
    ] {
        let d = depth_scale(s);
        assert!(
            d.is_finite() && d >= lo - 1e-6 && d <= 1.0 + 1e-6,
            "depth_scale({s}) = {d} out of [{lo}, 1]"
        );
    }
    close(depth_scale(-1.0), lo, 1e-6, "settle clamped at 0");
    close(depth_scale(2.0), 1.0, 1e-6, "settle clamped at 1");
    for (t, d) in [
        (f32::NAN, 0.5),
        (7.4, f32::NAN),
        (f32::INFINITY, 1.0),
        (7.4, f32::INFINITY),
        (7.4, -3.0),
    ] {
        let s = block_settle(t, d);
        assert!(
            s.is_finite() && (0.0..=1.0).contains(&s),
            "block_settle({t}, {d}) = {s}"
        );
    }
    close(
        block_settle(9.5, 1.0),
        1.0,
        P,
        "every block flat at the end",
    );
}

#[test]
fn test_brv2_step13_switch_glint_refresh_sweep() {
    // --k = inOut(seg(u, 1.45, 1.8)): undetermined (0) until 7.85, real state (1) from 8.20
    close(f(7.0).switch_knob, 0.0, P, "switch undetermined at 7.00");
    close(f(7.84).switch_knob, 0.0, P, "switch undetermined at 7.84");
    close(f(7.9).switch_knob, 0.011_662, 1e-3, "switch at 7.90");
    close(f(8.025).switch_knob, 0.5, P, "switch mid at 8.025");
    close(f(8.2).switch_knob, 1.0, P, "switch real at 8.20");
    close(f(9.4).switch_knob, 1.0, P, "switch stays real");
    // glint q = inOut(seg(u, 1.75, 2.9))
    close(f(8.15).glint, 0.0, P, "glint starts at 8.15");
    close(f(8.3).glint, 0.008_876, 1e-4, "glint at 8.30");
    close(f(8.725).glint, 0.5, P, "glint mid");
    close(f(9.3).glint, 1.0, P, "glint ends at 9.30");
    // Refresh 360 · inOut(seg(u, 1.6, 2.25)); sweep inOut(seg(u, 1.85, 2.55))
    close(f(8.0).refresh_turn_deg, 0.0, DEG, "Refresh starts at 8.00");
    close(f(8.325).refresh_turn_deg, 180.0, 1e-2, "Refresh mid");
    close(f(8.65).refresh_turn_deg, 360.0, DEG, "Refresh ends at 8.65");
    close(f(8.25).row_sweep, 0.0, P, "sweep starts at 8.25");
    close(f(8.6).row_sweep, 0.5, P, "sweep mid");
    close(f(8.95).row_sweep, 1.0, P, "sweep ends at 8.95");
}

#[test]
fn test_brv2_end_state_at_9_5_is_settled() {
    let end = f(9.5);
    close(end.t, 9.5, 1e-5, "t at the end");
    assert!(!end.cover, "no cover at the end");
    assert!(!end.wordmark_visible, "wordmark gone at the end");
    close(end.switch_knob, 1.0, P, "switch real");
    close(end.glint, 1.0, P, "glint done");
    close(end.centre_glow, 0.0, P, "no glow");
    assert_eq!(f(30.0), end, "time past the end is clamped to 9.5");
}

#[test]
fn test_brv2_frame_is_finite_for_any_elapsed() {
    assert_eq!(f(f32::NAN), f(0.0), "NaN is read as 0");
    assert_eq!(f(f32::NEG_INFINITY), f(0.0), "−inf is read as 0");
    assert_eq!(f(-5.0), f(0.0), "negative time is read as 0");
    assert_eq!(f(f32::INFINITY), f(9.5), "+inf is read as the end");
    let mut specials = vec![
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        f32::MIN,
        f32::MIN_POSITIVE,
        -0.0,
    ];
    for i in 0..=4000 {
        specials.push(-10.0 + i as f32 * 0.01);
    }
    for t in specials {
        let fr = f(t);
        for (k, v) in every_field(&fr).iter().enumerate() {
            assert!(v.is_finite(), "field {k} not finite at t = {t}: {fr:?}");
        }
        assert!(
            (0.0..=9.5).contains(&fr.t),
            "t clamped to [0, 9.5] at {t}: {}",
            fr.t
        );
    }
    close(f(1.8).word_trace, 0.5, P, "frame_at computes the timeline");
}

// ---------------------------------------------------------------------------------------------
// Reveal state machine (spec 2.1)
// ---------------------------------------------------------------------------------------------

#[test]
fn test_brv2_reveal_starts_waiting_and_does_not_advance() {
    let mut r = Reveal::new();
    assert_eq!(r.phase(), RevealPhase::Waiting);
    r.advance(0.05);
    assert_eq!(r.frame().t, 0.0, "a waiting reveal does not advance");
    assert_eq!(r.frame(), frame_at(0.0));
    r.start();
    assert_eq!(r.phase(), RevealPhase::Running);
}

#[test]
fn test_brv2_advance_clamps_dt() {
    let mut r = Reveal::new();
    r.start();
    r.advance(0.1);
    close(r.frame().t, 0.05, 1e-6, "dt clamped to 0.05");
    for bad in [f32::NAN, -1.0, f32::NEG_INFINITY, -0.0] {
        r.advance(bad);
        close(r.frame().t, 0.05, 1e-6, "NaN or negative dt is 0");
    }
    r.advance(f32::INFINITY);
    close(r.frame().t, 0.1, 1e-6, "+inf dt is 0.05");
    for _ in 0..30 {
        r.advance(0.02);
    }
    close(r.frame().t, 0.7, 1e-4, "small steps accumulate");
    assert_eq!(
        r.frame(),
        frame_at(r.frame().t),
        "frame() = frame_at(elapsed)"
    );
}

#[test]
fn test_brv2_reveal_finishes_at_the_end() {
    let mut r = Reveal::new();
    r.start();
    for _ in 0..189 {
        r.advance(0.05);
    }
    assert_eq!(r.phase(), RevealPhase::Running, "still running at 9.45 s");
    close(r.frame().t, 9.45, 1e-3, "elapsed 9.45");
    for _ in 0..11 {
        r.advance(0.05);
    }
    assert_eq!(r.phase(), RevealPhase::Finished, "finished at 9.5 s");
    r.start();
    assert_eq!(r.phase(), RevealPhase::Finished, "never replayed");
}

#[test]
fn test_brv2_skip_and_cancel_are_final() {
    let mut running = Reveal::new();
    running.start();
    running.advance(0.05);
    running.skip();
    assert_eq!(
        running.phase(),
        RevealPhase::Finished,
        "skip ends a running reveal"
    );
    running.start();
    running.advance(0.05);
    assert_eq!(
        running.phase(),
        RevealPhase::Finished,
        "a skipped reveal never restarts"
    );

    let mut waiting = Reveal::new();
    waiting.cancel();
    assert_eq!(
        waiting.phase(),
        RevealPhase::Finished,
        "cancel ends a waiting reveal (reduced motion)"
    );
    waiting.start();
    assert_eq!(
        waiting.phase(),
        RevealPhase::Finished,
        "a cancelled reveal never starts"
    );
    assert_eq!(Reveal::default().phase(), RevealPhase::Waiting);
}

#[test]
fn test_brv3_timeline_per_frame_calls_do_not_allocate() {
    let mut r = Reveal::new();
    let mut checksum = 0.0f32;
    let allocated = count_allocations(|| {
        r.start();
        for _ in 0..240 {
            r.advance(1.0 / 60.0);
            let fr = r.frame();
            checksum += fr.word_trace + fr.logo_zoom;
            checksum += frame_at(fr.t + 5.0).star_scale;
            checksum += depth_scale(block_settle(fr.t + 5.0, 0.3));
        }
    });
    assert_eq!(allocated, 0, "the timeline allocates nothing per frame");
    assert!(checksum.is_finite());
    close(r.frame().t, 4.0, 1e-3, "240 frames at 60 Hz = 4 s");
    close(r.frame().word_trace, 1.0, P, "the reveal really advanced");
}
