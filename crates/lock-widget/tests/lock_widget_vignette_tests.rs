//! Contract tests of the intruder alarm vignette of the widget (GitHub #743 part 4b, spec
//! §4.3 and §4.6 tests 18–24 and 31; matrix ITA46 and ITA47): the pure strobe state, the
//! precomputed vignette cache, its byte-exact colours against the per-pixel reference rule, the
//! clip and draw order under the widget, and the memory bound over the layout budgets. Pure, on
//! in-memory canvases.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use soos_lock_eyes::design::Design;
use soos_lock_widget::layout::{
    buffer_len, Layout, Rect, MAX_OUTPUTS, MAX_SURFACE_DIM, MAX_SURFACE_PIXELS, MAX_TOTAL_PIXELS,
};
use soos_lock_widget::palette::{ground, mix, Rgb, BACKGROUND, BLUE, INK, LABEL, REMOTE_VIEW};
use soos_lock_widget::raster::Canvas;
use soos_lock_widget::render::{paint_full, paint_full_over, paint_widget, paint_widget_over};
use soos_lock_widget::scene::{FrameSpec, Line, LIGHT_REST};
use soos_lock_widget::vignette::{
    paint_vignette, vignette_work, VignetteCache, VignetteState, MAX_VIGNETTE_CACHE_BYTES,
};
use soos_lockstatus::alarm::{vignette_alpha, vignette_band_px, StrobeCursor, VIGNETTE_RGB};
use soos_lockstatus::format::{NOT_RECOGNIZED_TEXT, REMOTE_VIEW_TEXT};

/// A colour no vignette or widget pixel ever takes (pure magenta).
const MAGENTA: Rgb = Rgb(0xFF, 0x00, 0xFF);

fn buffer(w: u32, h: u32) -> Vec<u8> {
    vec![0u8; buffer_len(w, h).unwrap()]
}

fn full(w: u32, h: u32) -> Rect {
    Rect { x: 0, y: 0, w, h }
}

/// A buffer of `w` × `h` filled with `color`.
fn filled(w: u32, h: u32, color: Rgb) -> Vec<u8> {
    let mut data = buffer(w, h);
    Canvas::new(&mut data, w, h)
        .unwrap()
        .fill_rect(full(w, h), color);
    data
}

fn pixel(data: &mut [u8], w: u32, h: u32, x: u32, y: u32) -> Rgb {
    Canvas::new(data, w, h).unwrap().pixel(x, y).unwrap()
}

/// The per-pixel reference rule of spec §4.3.3, computed independently of the cache: depths to
/// the nearest vertical and horizontal edges, `a = 1 - (1 - a_x)(1 - a_y)`, then
/// `mix(BACKGROUND, red, a)`.
fn reference(w: u32, h: u32, x: u32, y: u32) -> Rgb {
    reference_over(BACKGROUND, w, h, x, y)
}

/// The same rule over another colour (GitHub #1008: the banner lies on ink).
fn reference_over(ground: Rgb, w: u32, h: u32, x: u32, y: u32) -> Rgb {
    let band = vignette_band_px(w, h);
    let dx = x.min(w - 1 - x);
    let dy = y.min(h - 1 - y);
    let a_x = vignette_alpha(dx, band);
    let a_y = vignette_alpha(dy, band);
    let a = 1.0 - (1.0 - a_x) * (1.0 - a_y);
    mix(ground, Rgb(255, 0, 0), a)
}

/// Whether `(x, y)` lies in one of the four bands of a `w` × `h` surface.
fn in_band(w: u32, h: u32, x: u32, y: u32) -> bool {
    let band = vignette_band_px(w, h);
    x < band || y < band || x >= w - band || y >= h - band
}

/// The vignette painted `on` over the whole of a background-filled `w` × `h` canvas.
fn painted_on(w: u32, h: u32) -> Vec<u8> {
    painted_on_over(BACKGROUND, w, h)
}

/// The same over another colour.
fn painted_on_over(ground: Rgb, w: u32, h: u32) -> Vec<u8> {
    let mut data = filled(w, h, ground);
    let cache = VignetteCache::over(w, h, ground).expect("a vignette cache for this size");
    let mut canvas = Canvas::new(&mut data, w, h).unwrap();
    paint_vignette(&mut canvas, &cache, true, full(w, h));
    data
}

/// The frame with the most parts in the top band: a refusal and the remote camera view line.
fn wide_frame() -> FrameSpec {
    FrameSpec {
        levels: LIGHT_REST,
        refusal: 0.0,
        line: Line::Warn,
        label: NOT_RECOGNIZED_TEXT,
        from_label: "",
        fade: 1.0,
        remote_label: REMOTE_VIEW_TEXT,
        animating: false,
    }
}

// ---------------------------------------------------------------------------------------------
// Test 18 (ITA46): the pure strobe state.
// ---------------------------------------------------------------------------------------------

#[test]
fn test_ita46_vignette_state_strobe_origin_and_transitions() {
    let mut state = VignetteState::new(false);
    assert!(!state.on(0), "a new state is off");
    assert_eq!(state.next_edge_ms(0), None, "a new state has no edge");
    assert!(
        !state.set_live(false, 50),
        "not live -> not live is not a transition"
    );
    assert_eq!(state, VignetteState::new(false));

    assert!(
        state.set_live(true, 100),
        "not live -> live is a transition"
    );
    assert!(state.on(100), "a burst starts on at its origin");
    assert_eq!(state.next_edge_ms(100), Some(160));
    // The whole burst follows the shared table from the origin.
    let cursor = StrobeCursor::new(100, false);
    for elapsed in 0..1520 {
        let now = 100 + elapsed;
        let step = cursor.at(now);
        assert_eq!(state.on(now), step.on, "on at {now}");
        assert_eq!(
            state.next_edge_ms(now),
            Some(step.next_edge_ms),
            "edge at {now}"
        );
    }

    // A heartbeat that keeps the signal live never restarts the burst.
    assert!(
        !state.set_live(true, 5000),
        "live -> live is not a transition"
    );
    let step = cursor.at(5000);
    assert!(!step.on, "4900 ms after the origin is in the pause");
    assert_eq!(state.on(5000), step.on, "state at 5000 follows origin 100");
    assert_eq!(state.next_edge_ms(5000), Some(5420));
    assert_eq!(state.next_edge_ms(5000), Some(step.next_edge_ms));

    // Live -> not live clears the origin.
    assert!(
        state.set_live(false, 6000),
        "live -> not live is a transition"
    );
    assert!(!state.on(6000));
    assert!(!state.on(6100));
    assert_eq!(state.next_edge_ms(6000), None);
    assert_eq!(state, VignetteState::new(false), "the origin is cleared");
    assert!(!state.set_live(false, 6500));

    // A gap then live again starts a new origin (a late read never starts mid-burst).
    assert!(state.set_live(true, 7000));
    assert!(state.on(7000), "the new burst starts on");
    assert_eq!(state.next_edge_ms(7000), Some(7060));
    assert!(!state.on(7060));
    assert_eq!(state.next_edge_ms(7060), Some(7120));
    assert!(state.on(7120));
}

#[test]
fn test_ita46_vignette_state_reduced_motion_pulses_at_one_hertz() {
    let mut state = VignetteState::new(true);
    assert!(!state.on(100));
    assert_eq!(state.next_edge_ms(100), None);
    assert!(state.set_live(true, 100));
    assert!(state.on(100));
    assert_eq!(state.next_edge_ms(100), Some(600));
    assert!(state.on(599));
    assert!(!state.on(600));
    assert_eq!(state.next_edge_ms(600), Some(1100));
    assert!(state.on(1100));
    assert!(!state.set_live(true, 1200), "live -> live keeps the origin");
    assert!(state.on(1200));
    assert_eq!(state.next_edge_ms(1200), Some(1600));
    assert!(state.set_live(false, 1300));
    assert_eq!(state, VignetteState::new(true));
}

// ---------------------------------------------------------------------------------------------
// Test 19 (ITA47): the cache bounds, size and band rectangles.
// ---------------------------------------------------------------------------------------------

#[test]
fn test_ita47_vignette_cache_bounds_bytes_and_band_rects() {
    for (w, h) in [
        (0, 100),
        (100, 0),
        (0, 0),
        (MAX_SURFACE_DIM + 1, 10),
        (10, MAX_SURFACE_DIM + 1),
        (MAX_SURFACE_DIM, MAX_SURFACE_DIM),
        (1, 1),
        (2, 5),
    ] {
        assert!(
            VignetteCache::for_size(w, h).is_none(),
            "no cache for {w}x{h} (zero side, over the budgets, or zero band)"
        );
    }
    assert!(buffer_len(MAX_SURFACE_DIM, MAX_SURFACE_DIM).is_none());

    for (w, h) in [
        (1920, 1080),
        (1080, 1920),
        (3840, 2160),
        (2560, 1600),
        (3, 3),
        (641, 359),
        (8192, 4096),
    ] {
        let band = vignette_band_px(w, h) as usize;
        let cache = VignetteCache::for_size(w, h).unwrap_or_else(|| panic!("a cache for {w}x{h}"));
        assert_eq!(cache.bytes(), 4 * (band + band * band), "bytes of {w}x{h}");
    }
    assert_eq!(
        VignetteCache::for_size(1920, 1080).unwrap().bytes(),
        151_320
    );

    let cache = VignetteCache::for_size(1920, 1080).unwrap();
    assert_eq!(
        cache.band_rects(),
        [
            Rect {
                x: 0,
                y: 0,
                w: 1920,
                h: 194
            },
            Rect {
                x: 0,
                y: 886,
                w: 1920,
                h: 194
            },
            Rect {
                x: 0,
                y: 194,
                w: 194,
                h: 692
            },
            Rect {
                x: 1726,
                y: 194,
                w: 194,
                h: 692
            },
        ]
    );
    let small = VignetteCache::for_size(3, 3).unwrap();
    assert_eq!(
        small.band_rects(),
        [
            Rect {
                x: 0,
                y: 0,
                w: 3,
                h: 1
            },
            Rect {
                x: 0,
                y: 2,
                w: 3,
                h: 1
            },
            Rect {
                x: 0,
                y: 1,
                w: 1,
                h: 1
            },
            Rect {
                x: 2,
                y: 1,
                w: 1,
                h: 1
            },
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// Test 20 (ITA46): byte-exact equality with the per-pixel reference rule; clear centre.
// ---------------------------------------------------------------------------------------------

#[test]
fn test_ita46_vignette_matches_the_per_pixel_reference_rule() {
    assert_eq!(
        VIGNETTE_RGB,
        (255, 0, 0),
        "the reference rule mixes toward pure red"
    );
    for (w, h) in [(640, 360), (641, 359), (360, 640), (3, 3), (2, 5), (1, 1)] {
        let band = vignette_band_px(w, h);
        let mut data = filled(w, h, BACKGROUND);
        let cache = VignetteCache::for_size(w, h);
        assert_eq!(
            cache.is_none(),
            band == 0,
            "{w}x{h}: a cache exactly when the band is not empty"
        );
        if let Some(cache) = &cache {
            let mut canvas = Canvas::new(&mut data, w, h).unwrap();
            paint_vignette(&mut canvas, cache, true, full(w, h));
        }
        let canvas = Canvas::new(&mut data, w, h).unwrap();
        let mut coloured = 0usize;
        for y in 0..h {
            for x in 0..w {
                let got = canvas.pixel(x, y).unwrap();
                assert_eq!(got, reference(w, h, x, y), "{w}x{h} pixel ({x}, {y})");
                if x >= band && x < w - band && y >= band && y < h - band {
                    assert_eq!(got, BACKGROUND, "{w}x{h} centre pixel ({x}, {y})");
                }
                if got != BACKGROUND {
                    coloured += 1;
                }
            }
        }
        if band > 0 {
            assert!(coloured > 0, "{w}x{h}: the bands are painted");
            assert_ne!(canvas.pixel(0, 0).unwrap(), BACKGROUND, "{w}x{h}: corner");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Test 21 (ITA46): an off paint restores the background on every band pixel.
// ---------------------------------------------------------------------------------------------

#[test]
fn test_ita46_vignette_off_restores_the_background() {
    for (w, h) in [(640, 360), (641, 359), (3, 3)] {
        let cache = VignetteCache::for_size(w, h).expect("a cache");
        let mut data = painted_on(w, h);
        assert_ne!(
            pixel(&mut data, w, h, 0, 0),
            BACKGROUND,
            "{w}x{h}: the on paint coloured the corner"
        );
        let mut canvas = Canvas::new(&mut data, w, h).unwrap();
        paint_vignette(&mut canvas, &cache, false, full(w, h));
        assert_eq!(
            data,
            filled(w, h, BACKGROUND),
            "{w}x{h}: off after on is the plain background"
        );

        // Off writes the background into the bands only.
        let mut data = filled(w, h, MAGENTA);
        let mut canvas = Canvas::new(&mut data, w, h).unwrap();
        paint_vignette(&mut canvas, &cache, false, full(w, h));
        for y in 0..h {
            for x in 0..w {
                let want = if in_band(w, h, x, y) {
                    BACKGROUND
                } else {
                    MAGENTA
                };
                assert_eq!(canvas.pixel(x, y).unwrap(), want, "{w}x{h} ({x}, {y})");
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Test 22 (ITA46): nothing outside the clip changes; a cache of another size writes nothing.
// ---------------------------------------------------------------------------------------------

#[test]
fn test_ita46_vignette_paints_only_inside_the_clip() {
    let (w, h) = (1920, 1080);
    let layout = Layout::for_surface(w, h, Design::Banner).unwrap();
    let clip = layout.widget;
    let band = vignette_band_px(w, h);
    assert!(
        clip.y < band && clip.h > 0,
        "F4-b: the widget box overlaps the top band"
    );
    let cache = VignetteCache::for_size(w, h).unwrap();
    for on in [true, false] {
        let mut data = filled(w, h, MAGENTA);
        let mut canvas = Canvas::new(&mut data, w, h).unwrap();
        paint_vignette(&mut canvas, &cache, on, clip);
        let mut written = 0usize;
        for y in 0..h {
            for x in 0..w {
                let got = canvas.pixel(x, y).unwrap();
                if clip.contains(x, y) && in_band(w, h, x, y) {
                    let want = if on {
                        reference(w, h, x, y)
                    } else {
                        BACKGROUND
                    };
                    assert_eq!(got, want, "on={on}: band pixel ({x}, {y}) inside the clip");
                    written += 1;
                } else {
                    assert_eq!(got, MAGENTA, "on={on}: pixel ({x}, {y}) must not change");
                }
            }
        }
        assert!(written > 0, "the clip holds band pixels");
    }

    // A cache of another size writes nothing.
    for (cw, ch) in [(640, 360), (1920, 1081), (1919, 1080)] {
        let other = VignetteCache::for_size(cw, ch).unwrap();
        let mut data = filled(w, h, MAGENTA);
        let mut canvas = Canvas::new(&mut data, w, h).unwrap();
        paint_vignette(&mut canvas, &other, true, full(w, h));
        paint_vignette(&mut canvas, &other, false, full(w, h));
        assert_eq!(
            data,
            filled(w, h, MAGENTA),
            "a {cw}x{ch} cache writes nothing on a {w}x{h} canvas"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Test 23 (ITA46): the vignette under the widget; draw order; unchanged paths without it.
// ---------------------------------------------------------------------------------------------

#[test]
fn test_ita46_vignette_is_painted_under_the_widget() {
    let (w, h) = (1920, 1080);
    for design in [Design::Curtain, Design::Banner, Design::Off] {
        vignette_under(design, w, h);
    }
}

/// Equal but for two rounding steps.
fn close(a: Rgb, b: Rgb) -> bool {
    a.0.abs_diff(b.0) <= 2 && a.1.abs_diff(b.1) <= 2 && a.2.abs_diff(b.2) <= 2
}

fn vignette_under(design: Design, w: u32, h: u32) {
    let layout = Layout::for_surface(w, h, design).unwrap();
    let under = ground(design);
    let frame = wide_frame();
    let cache = VignetteCache::for_design(design, w, h).unwrap();
    let box_ = layout.widget;

    // The same frame on a background-only canvas.
    let mut plain = buffer(w, h);
    paint_full(&mut Canvas::new(&mut plain, w, h).unwrap(), &layout, &frame);

    // The widget repainted over a vignette-on buffer.
    let mut over = painted_on_over(under, w, h);
    paint_widget_over(
        &mut Canvas::new(&mut over, w, h).unwrap(),
        &layout,
        &frame,
        Some((&cache, true)),
    );

    let plain_canvas = Canvas::new(&mut plain, w, h).unwrap();
    let over_canvas = Canvas::new(&mut over, w, h).unwrap();
    let mut red_under_widget = 0usize;
    let mut full_coverage = 0usize;
    for y in box_.y..box_.bottom() {
        for x in box_.x..box_.right() {
            let a = plain_canvas.pixel(x, y).unwrap();
            let b = over_canvas.pixel(x, y).unwrap();
            if a == under && design != Design::Curtain {
                // A pixel the widget leaves untouched shows the vignette (F4-b guard).
                let want = reference_over(under, w, h, x, y);
                // The notice is opaque and blue inside: it lies over the vignette.
                let notice = design != Design::Banner && layout.notice.contains(x, y);
                assert!(
                    b == want || (notice && b == BLUE),
                    "untouched box pixel ({x}, {y})"
                );
                if b != under {
                    red_under_widget += 1;
                }
            }
            if design == Design::Curtain && !layout.notice.contains(x, y) && a != LABEL {
                // The light and the bands show through the vignette, within a rounding step.
                let Rgb(red, _, _) = reference_over(Rgb(0, 0, 0), w, h, x, y);
                let through = mix(a, Rgb(255, 0, 0), f32::from(red) / 255.0);
                assert!(close(b, through), "({x}, {y}): {b:?} for {through:?}");
                if b != a {
                    red_under_widget += 1;
                }
            }
            if [LABEL, REMOTE_VIEW].contains(&a) {
                // Draw order: the widget is painted over the vignette, never under it.
                assert_eq!(b, a, "full-coverage widget pixel ({x}, {y})");
                if in_band(w, h, x, y) {
                    full_coverage += 1;
                }
            }
            if under == INK && a == BLUE {
                // The island hides the vignette too (a rounding step on its slanted edges).
                assert!(close(a, b), "island pixel ({x}, {y})");
            }
        }
    }
    // Without a design the box is the opaque remote camera view line alone.
    assert!(
        red_under_widget > 0 || design == Design::Off,
        "the box overlaps the top band: the vignette must show inside it"
    );
    assert!(
        full_coverage > 0,
        "widget pixels at full coverage lie in the band (draw order is checked there)"
    );
    // Nothing outside the box is written by a widget repaint.
    let reference_on = painted_on_over(under, w, h);
    let mut reference_on = reference_on;
    let ref_canvas = Canvas::new(&mut reference_on, w, h).unwrap();
    for y in 0..h {
        for x in 0..w {
            if !box_.contains(x, y) {
                assert_eq!(
                    over_canvas.pixel(x, y),
                    ref_canvas.pixel(x, y),
                    "outside the box ({x}, {y})"
                );
            }
        }
    }

    // `paint_full_over` with the vignette on: the vignette everywhere, the same widget box.
    let mut full_on = buffer(w, h);
    paint_full_over(
        &mut Canvas::new(&mut full_on, w, h).unwrap(),
        &layout,
        &frame,
        Some((&cache, true)),
    );
    assert_eq!(
        full_on, over,
        "paint_full_over(on) = vignette, then the widget over it"
    );

    // Without the vignette, or with it off, the buffers equal today's paths byte for byte.
    let mut widget_plain = painted_on_over(under, w, h);
    paint_widget(
        &mut Canvas::new(&mut widget_plain, w, h).unwrap(),
        &layout,
        &frame,
    );
    for vignette in [None, Some((&cache, false))] {
        let mut got = painted_on_over(under, w, h);
        paint_widget_over(
            &mut Canvas::new(&mut got, w, h).unwrap(),
            &layout,
            &frame,
            vignette,
        );
        assert_eq!(
            got,
            widget_plain,
            "paint_widget_over({:?}) equals paint_widget",
            vignette.map(|(_, on)| on)
        );
        let mut got_full = filled(w, h, MAGENTA);
        paint_full_over(
            &mut Canvas::new(&mut got_full, w, h).unwrap(),
            &layout,
            &frame,
            vignette,
        );
        assert_eq!(
            got_full,
            plain,
            "paint_full_over({:?}) equals paint_full",
            vignette.map(|(_, on)| on)
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Test 24 (ITA46): the four corners are mirror images.
// ---------------------------------------------------------------------------------------------

#[test]
fn test_ita46_vignette_corners_are_mirror_images() {
    let (w, h) = (641, 359);
    let mut data = painted_on(w, h);
    let canvas = Canvas::new(&mut data, w, h).unwrap();
    assert_ne!(
        canvas.pixel(0, 0).unwrap(),
        BACKGROUND,
        "the corner is painted"
    );
    for y in 0..h {
        for x in 0..w {
            if !in_band(w, h, x, y) {
                continue;
            }
            let p = canvas.pixel(x, y).unwrap();
            assert_eq!(
                p,
                canvas.pixel(w - 1 - x, y).unwrap(),
                "({x}, {y}) vs x mirror"
            );
            assert_eq!(
                p,
                canvas.pixel(x, h - 1 - y).unwrap(),
                "({x}, {y}) vs y mirror"
            );
            assert_eq!(
                p,
                canvas.pixel(w - 1 - x, h - 1 - y).unwrap(),
                "({x}, {y}) vs point mirror"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Test 31 (ITA47): the cache budget covers the worst layout the budgets allow.
// ---------------------------------------------------------------------------------------------

/// Integer square root (floor).
fn isqrt(n: u64) -> u64 {
    let mut r = (n as f64).sqrt() as u64;
    while r * r > n {
        r -= 1;
    }
    while (r + 1) * (r + 1) <= n {
        r += 1;
    }
    r
}

/// Cache bytes of one `w` × `h` surface by the spec formula `4 (B + B²)`.
fn formula_bytes(w: u32, h: u32) -> usize {
    let band = vignette_band_px(w, h) as usize;
    4 * (band + band * band)
}

/// Cache bytes of `count` equal `w` × `h` surfaces, checked against the cache itself.
fn layout_bytes(count: usize, w: u32, h: u32) -> usize {
    let cache = VignetteCache::for_size(w, h).unwrap_or_else(|| panic!("a cache for {w}x{h}"));
    assert_eq!(cache.bytes(), formula_bytes(w, h), "bytes of {w}x{h}");
    count * cache.bytes()
}

#[test]
fn test_ita47_vignette_cache_budget_covers_the_worst_layout() {
    assert_eq!(MAX_VIGNETTE_CACHE_BYTES, 9_000_000);

    // Two surfaces of MAX_SURFACE_PIXELS, as close to square as the budget allows.
    let side = isqrt(MAX_SURFACE_PIXELS);
    let other = MAX_SURFACE_PIXELS / side;
    assert_eq!((side, other), (5792, 5793));
    let count = (MAX_TOTAL_PIXELS / (side * other)) as usize;
    assert_eq!(count, 2);
    let two_square = layout_bytes(count, side as u32, other as u32);
    assert_eq!(two_square, 8_711_136);

    // MAX_OUTPUTS equal square surfaces sharing MAX_TOTAL_PIXELS.
    let side = isqrt(MAX_TOTAL_PIXELS / MAX_OUTPUTS as u64) as u32;
    assert_eq!(side, 2896);
    let eight_square = layout_bytes(MAX_OUTPUTS, side, side);
    assert_eq!(eight_square, 8_702_784);

    // Two 8192x4096 surfaces (the widest the side bound allows).
    assert_eq!(u64::from(MAX_SURFACE_DIM) * 4096, MAX_SURFACE_PIXELS);
    let two_wide = layout_bytes(2, MAX_SURFACE_DIM, 4096);
    assert_eq!(two_wide, 4_351_248);

    for (name, bytes) in [
        ("two 5792x5793", two_square),
        ("eight 2896x2896", eight_square),
        ("two 8192x4096", two_wide),
    ] {
        assert!(
            bytes <= MAX_VIGNETTE_CACHE_BYTES,
            "{name}: {bytes} B over MAX_VIGNETTE_CACHE_BYTES"
        );
    }

    // General bound over every layout the budgets allow: with B <= 0.18 m + 0.5 (m the shorter
    // side), 4 (B + B²) <= 0.1296 w h + 1.44 m + 3, and over at most MAX_OUTPUTS surfaces the sum
    // of m is at most sqrt(MAX_OUTPUTS * MAX_TOTAL_PIXELS). In integers (x 10_000):
    let sum_min = isqrt(MAX_OUTPUTS as u64 * MAX_TOTAL_PIXELS) + 1;
    let bound_x10k = 1296 * MAX_TOTAL_PIXELS + 14_400 * sum_min + 30_000 * MAX_OUTPUTS as u64;
    assert!(
        bound_x10k <= MAX_VIGNETTE_CACHE_BYTES as u64 * 10_000,
        "the analytic worst case {} B passes the budget",
        bound_x10k / 10_000
    );
    // The per-surface inequality behind it, checked on every shorter side up to the maximum.
    for m in 1..=MAX_SURFACE_DIM {
        let band = u64::from(vignette_band_px(m, m));
        let lhs = 4 * (band + band * band) * 10_000;
        let rhs = 1296 * u64::from(m) * u64::from(m) + 14_400 * u64::from(m) + 30_000;
        assert!(lhs <= rhs, "side {m}: {lhs} > {rhs}");
    }
}

/// The bands are painted when this buffer holds another state, and reported to the compositor
/// whenever the output shows another one: with two buffers in turn the red never stays.
#[test]
fn test_ita46_every_change_of_the_bands_reaches_the_output() {
    let (mut painted, mut shown) = ([None, None], None);
    for (frame, wanted) in [false, true, true, false, false, true, false, false, true]
        .into_iter()
        .enumerate()
    {
        // The compositor holds the other buffer for two frames at a time.
        let buffer = frame / 2 % 2;
        let (paint, report) = vignette_work(painted[buffer], shown, wanted);
        assert_eq!(paint, painted[buffer] != Some(wanted), "frame {frame}");
        assert!(
            report || shown == Some(wanted),
            "frame {frame}: stale bands"
        );
        painted[buffer] = Some(wanted);
        shown = Some(wanted);
    }
    assert_eq!(vignette_work(Some(true), Some(true), true), (false, false));
    assert_eq!(vignette_work(Some(false), Some(true), false), (false, true));
}
