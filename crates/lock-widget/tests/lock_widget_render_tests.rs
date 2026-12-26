//! Contract tests of the widget geometry, memory bounds, CPU drawing and painting (GitHub #401;
//! matrix LKA9, LKA10), carried from the ring and the star to the curtain and the banner
//! (GitHub #1008; matrix LDE9).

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
use soos_lock_widget::font::{glyph, text_width, GLYPH_GAP, GLYPH_H, GLYPH_W};
use soos_lock_widget::layout::{
    below_the_top, buffer_len, Layout, Rect, BUFFERS_PER_SURFACE, MAX_OUTPUTS, MAX_SURFACE_DIM,
    MAX_SURFACE_PIXELS, MAX_TOTAL_PIXELS,
};
use soos_lock_widget::palette::{
    ground, mix, Rgb, BACKGROUND, BANNER_BACKGROUND, BLUE, DANGER_TEXT, INK, LABEL, PALE, PINK,
    REMOTE_VIEW, WARN_BORDER,
};
use soos_lock_widget::raster::Canvas;
use soos_lock_widget::render::{paint_full, paint_widget};
use soos_lock_widget::scene::{FrameSpec, Line, LIGHT_BLINK, LIGHT_REST, LIGHT_SHUT};
use soos_lock_widget::shapes::{
    flatten, ISLAND, ISLAND_HEIGHT, ISLAND_WIDTH, WORDMARK, WORDMARK_WIDTH,
};
use soos_lockstatus::format::{
    AWAITING_INTENT_TEXT, NOT_RECOGNIZED_TEXT, REMOTE_VIEW_TEXT, SCANNING_TEXT,
};

const MAGENTA: Rgb = Rgb(0xFF, 0x00, 0xFF);

fn buffer(w: u32, h: u32) -> Vec<u8> {
    vec![0u8; buffer_len(w, h).unwrap()]
}

fn full(w: u32, h: u32) -> Rect {
    Rect { x: 0, y: 0, w, h }
}

#[test]
fn test_lka10_mix_endpoints_rounding_and_sanitizing() {
    let a = Rgb(0, 100, 255);
    let b = Rgb(255, 0, 0);
    assert_eq!(mix(a, b, 0.0), a);
    assert_eq!(mix(a, b, 1.0), b);
    assert_eq!(mix(a, b, 0.5), Rgb(128, 50, 128));
    assert_eq!(mix(a, b, -2.0), a);
    assert_eq!(mix(a, b, 9.0), b);
    assert_eq!(mix(a, b, f32::NAN), a);
    assert_eq!(mix(a, b, f32::INFINITY), a);
}

#[test]
fn test_lka9_memory_bounds() {
    assert_eq!(MAX_OUTPUTS, 8);
    assert_eq!(MAX_SURFACE_DIM, 8192);
    assert_eq!(MAX_SURFACE_PIXELS, 33_554_432);
    assert_eq!(MAX_TOTAL_PIXELS, 67_108_864);
    assert_eq!(BUFFERS_PER_SURFACE, 2);
    assert_eq!(buffer_len(1, 1), Some(4));
    assert_eq!(buffer_len(1920, 1080), Some(1920 * 1080 * 4));
    assert_eq!(buffer_len(7680, 4320), Some(7680 * 4320 * 4));
    assert_eq!(buffer_len(0, 10), None);
    assert_eq!(buffer_len(10, 0), None);
    assert_eq!(buffer_len(8193, 10), None);
    assert_eq!(buffer_len(10, 8193), None);
    assert_eq!(
        buffer_len(8192, 8192),
        None,
        "67 Mpx is over the per-surface budget"
    );
    assert_eq!(buffer_len(u32::MAX, u32::MAX), None);
}

#[test]
fn test_lka10_canvas_requires_a_large_enough_buffer() {
    let mut small = vec![0u8; 15];
    assert!(Canvas::new(&mut small, 2, 2).is_none());
    let mut zero: Vec<u8> = Vec::new();
    assert!(Canvas::new(&mut zero, 0, 0).is_none());
    let mut ok = vec![0u8; 16];
    let c = Canvas::new(&mut ok, 2, 2).unwrap();
    assert_eq!((c.width(), c.height()), (2, 2));
    assert_eq!(c.pixel(2, 0), None);
    assert_eq!(c.pixel(0, 2), None);
}

#[test]
fn test_lka10_pixel_format_is_argb8888_little_endian_opaque() {
    let mut data = buffer(3, 2);
    {
        let mut c = Canvas::new(&mut data, 3, 2).unwrap();
        c.fill_rect(full(3, 2), Rgb(0x11, 0x22, 0x33));
        c.fill_rect(
            Rect {
                x: 2,
                y: 1,
                w: 50,
                h: 50,
            },
            Rgb(0xAA, 0xBB, 0xCC),
        );
        assert_eq!(c.pixel(0, 0), Some(Rgb(0x11, 0x22, 0x33)));
        assert_eq!(c.pixel(2, 1), Some(Rgb(0xAA, 0xBB, 0xCC)));
    }
    assert_eq!(&data[0..4], &[0x33, 0x22, 0x11, 0xFF]);
    assert_eq!(&data[20..24], &[0xCC, 0xBB, 0xAA, 0xFF]);
}

#[test]
fn test_lka10_font_covers_the_labels_and_text_draws() {
    assert_eq!((GLYPH_W, GLYPH_H, GLYPH_GAP), (5, 7, 1));
    for c in "ScanningNot recognized".chars().filter(|c| *c != ' ') {
        let g = glyph(c).unwrap_or_else(|| panic!("missing glyph {c}"));
        assert!(g.iter().any(|row| *row != 0), "{c} is blank");
        assert!(g.iter().all(|row| *row < 32), "{c} wider than 5 columns");
    }
    assert_eq!(glyph(' '), Some([0; 7]));
    assert_eq!(glyph('#'), None);
    assert_eq!(text_width("", 3), 0);
    assert_eq!(text_width("S", 3), 15);
    assert_eq!(text_width(SCANNING_TEXT, 2), (8 * 6 - 1) * 2);
    assert_eq!(text_width(NOT_RECOGNIZED_TEXT, 1), 14 * 6 - 1);
    assert_eq!(text_width(NOT_RECOGNIZED_TEXT, u32::MAX), u32::MAX);

    let (w, h) = (120, 30);
    let mut data = buffer(w, h);
    let mut c = Canvas::new(&mut data, w, h).unwrap();
    c.fill_rect(full(w, h), BLUE);
    c.text(60.0, 5.0, 2, SCANNING_TEXT, PALE, full(w, h));
    let lit = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .filter(|(x, y)| c.pixel(*x, *y) == Some(PALE))
        .count();
    assert!(lit > 50, "{lit}");
    // Centred: nothing left of cx - width/2 or right of cx + width/2.
    let half = (text_width(SCANNING_TEXT, 2) / 2) as u32;
    for y in 0..h {
        assert_ne!(c.pixel(60 - half - 2, y), Some(PALE));
        assert_ne!(c.pixel(60 + half + 2, y), Some(PALE));
    }
}

#[test]
fn test_lka10_rect_contains() {
    let r = Rect {
        x: 2,
        y: 3,
        w: 4,
        h: 5,
    };
    assert!(r.contains(2, 3));
    assert!(r.contains(5, 7));
    assert!(!r.contains(6, 7));
    assert!(!r.contains(5, 8));
    assert!(!r.contains(1, 3));
    let empty = Rect {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };
    assert!(!empty.contains(0, 0));
    let edge = Rect {
        x: u32::MAX,
        y: u32::MAX,
        w: 5,
        h: 5,
    };
    assert!(edge.contains(u32::MAX, u32::MAX));
}

const DESIGNS: [Design; 3] = [Design::Curtain, Design::Banner, Design::Off];
const SIZES: [(u32, u32); 7] = [
    (320, 200),
    (800, 600),
    (1366, 768),
    (1920, 1080),
    (1080, 1920),
    (2560, 1600),
    (3840, 2160),
];

/// The still idle frame.
const IDLE: FrameSpec = FrameSpec {
    levels: LIGHT_REST,
    refusal: 0.0,
    line: Line::Rest,
    label: "",
    from_label: "",
    fade: 1.0,
    remote_label: "",
    animating: false,
};

fn scanning() -> FrameSpec {
    FrameSpec {
        line: Line::Travel(0.0),
        label: SCANNING_TEXT,
        ..IDLE
    }
}

fn refused() -> FrameSpec {
    FrameSpec {
        levels: [LIGHT_SHUT; 6],
        refusal: 1.0,
        line: Line::Warn,
        label: NOT_RECOGNIZED_TEXT,
        ..IDLE
    }
}

/// The whole picture of `frame`.
fn picture(w: u32, h: u32, design: Design, frame: &FrameSpec) -> Vec<Rgb> {
    let l = Layout::for_surface(w, h, design).unwrap();
    let mut data = buffer(w, h);
    let mut c = Canvas::new(&mut data, w, h).unwrap();
    paint_full(&mut c, &l, frame);
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| c.pixel(x, y).unwrap())
        .collect()
}

fn count(picture: &[Rgb], color: Rgb) -> usize {
    picture.iter().filter(|p| **p == color).count()
}

#[test]
fn test_lka11_palette_values_and_roles() {
    assert_eq!(BLUE, Rgb(0x00, 0x47, 0xBB));
    assert_eq!(PALE, Rgb(0xED, 0xF1, 0xFF));
    assert_eq!(PINK, Rgb(0xE5, 0x9B, 0xDC));
    assert_eq!(INK, Rgb(0x10, 0x18, 0x20));
    assert_eq!(WARN_BORDER, Rgb(0xF5, 0xB5, 0x47));
    assert_eq!(DANGER_TEXT, Rgb(0x8A, 0x14, 0x26));
    assert_eq!((BACKGROUND, BANNER_BACKGROUND), (BLUE, INK));
    assert_eq!((LABEL, REMOTE_VIEW), (PALE, WARN_BORDER));
    assert_eq!(
        ground(Design::Banner),
        INK,
        "the blue island must be visible"
    );
    assert_eq!(ground(Design::Off), BLUE);
}

#[test]
fn test_lka9_layout_geometry() {
    for design in DESIGNS {
        assert_eq!(Layout::for_surface(0, 100, design), None);
        assert_eq!(Layout::for_surface(100, 0, design), None);
    }
    // The drawing one to one.
    let l = Layout::for_surface(2560, 1600, Design::Banner).unwrap();
    assert_eq!((l.width, l.height, l.k, l.cx), (2560, 1600, 1.0, 1280.0));
    assert_eq!((l.island.w, l.island.h, l.island.y), (753, 94, 0));
    assert_eq!(
        (l.logo.x, l.logo.y, l.logo.w, l.logo.h),
        (1120, 27, 320, 40)
    );
    assert_eq!((l.line.x, l.line.y), (l.island.x + 200, 75));
    assert_eq!((l.line.w, l.line.h), (353, 6));
    assert_eq!(l.word_scale, 4);
    // Half and twice the drawing at the ends.
    for (w, k) in [
        (320, 0.5),
        (1280, 0.5),
        (1920, 0.75),
        (5120, 2.0),
        (7680, 2.0),
    ] {
        assert_eq!(Layout::for_surface(w, 200, Design::Banner).unwrap().k, k);
    }
    // The eyes are a JavaScript core: the banner takes their place.
    assert_eq!(
        Layout::for_surface(1920, 1080, Design::Eyes),
        Layout::for_surface(1920, 1080, Design::Banner)
    );
    // The word of the curtain is centred at 69 % of the height.
    let l = Layout::for_surface(1920, 1080, Design::Curtain).unwrap();
    let middle = l.word_top + (GLYPH_H * l.word_scale) as f32 / 2.0;
    assert!((middle - 1080.0 * 0.69).abs() < 0.5, "{middle}");
    assert_eq!(l.widget, full(1920, 1080));
}

/// The box a frame repaints holds the island, the words and the remote camera view line, and
/// nothing else is ever written; the curtain owns the whole surface.
#[test]
fn test_lka9_widget_box_encloses_everything() {
    for (w, h) in SIZES {
        for design in DESIGNS {
            let l = Layout::for_surface(w, h, design).unwrap();
            let b = l.widget;
            assert!(b.right() <= w && b.bottom() <= h, "clipped to the surface");
            assert_eq!(l.notice.intersect(&b), l.notice);
            assert!(b.h < h || design == Design::Curtain, "a small box");
            if design == Design::Banner {
                for part in [l.island, l.logo, l.line] {
                    assert_eq!(part.intersect(&b), part, "{w}x{h}");
                }
                assert!(l.notice.y >= l.island.bottom(), "below the island");
            }
            assert!(b.bottom() <= below_the_top(w) || design == Design::Curtain);
        }
    }
}

/// Every word fits between the slanted sides of the island and above its line.
#[test]
fn test_lde9_the_words_fit_in_the_island() {
    for (w, h) in SIZES {
        let l = Layout::for_surface(w, h, Design::Banner).unwrap();
        for words in [
            SCANNING_TEXT,
            NOT_RECOGNIZED_TEXT,
            AWAITING_INTENT_TEXT,
            REMOTE_VIEW_TEXT,
        ] {
            // The island is about 511 units wide at the bottom of the words.
            let width = text_width(words, l.word_scale) as f32;
            assert!(
                width <= 560.0 * l.k + 1.0,
                "{w}x{h} {words}: {width} of {}",
                560.0 * l.k
            );
        }
        let bottom = l.word_top + (GLYPH_H * l.word_scale) as f32;
        assert!(bottom < l.line.y as f32, "{w}x{h}");
        assert!(l.logo.bottom() < l.line.y, "{w}x{h}");
    }
}

#[test]
fn test_lka9_tiny_surfaces_are_safe() {
    for (w, h) in [(1, 1), (2, 3), (17, 9), (40, 1000), (1000, 40)] {
        for design in DESIGNS {
            for mut frame in [IDLE, scanning(), refused()] {
                for remote in ["", REMOTE_VIEW_TEXT] {
                    frame.remote_label = remote;
                    let l = Layout::for_surface(w, h, design).unwrap();
                    assert!(l.widget.right() <= w && l.widget.bottom() <= h);
                    let mut data = buffer(w, h);
                    let mut c = Canvas::new(&mut data, w, h).unwrap();
                    paint_full(&mut c, &l, &frame);
                    paint_widget(&mut c, &l, &frame);
                }
            }
        }
    }
}

#[test]
fn test_lde9_a_shape_is_covered_exactly() {
    // A 10 x 10 square with a hole of 2 x 2 drawn the other way round, and a detached one.
    let square = flatten("M0 0H10V10H0ZM4 4V6H6V4ZM12 0L14 0L14 2L12 2Z");
    let (w, h) = (40, 30);
    let mut data = buffer(w, h);
    let mut c = Canvas::new(&mut data, w, h).unwrap();
    let place = Rect {
        x: 5,
        y: 5,
        w: 30,
        h: 25,
    };
    c.fill_rect(full(w, h), BLUE);
    // Two pixels per unit.
    c.shape(&square, 15.0, place, PALE, 1.0, full(w, h));
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 - 4.5) / 2.0, (y as f32 - 4.5) / 2.0);
            let inside = (0.0..10.0).contains(&u)
                && (0.0..10.0).contains(&v)
                && !((4.0..6.0).contains(&u) && (4.0..6.0).contains(&v))
                || (12.0..14.0).contains(&u) && (0.0..2.0).contains(&v);
            let want = if inside { PALE } else { BLUE };
            assert_eq!(c.pixel(x, y), Some(want), "{x},{y}");
        }
    }
    // Half a pixel is half the colour, in both directions; half the opacity too.
    c.fill_rect(full(w, h), BLUE);
    let half = flatten("M0 0H2.5V2.5H0Z");
    let place = Rect {
        x: 0,
        y: 0,
        w: 10,
        h: 10,
    };
    c.shape(&half, 10.0, place, PALE, 1.0, full(w, h));
    assert_eq!(c.pixel(1, 1), Some(PALE));
    assert_eq!(c.pixel(2, 1), Some(mix(BLUE, PALE, 0.5)));
    assert_eq!(c.pixel(1, 2), Some(mix(BLUE, PALE, 0.5)));
    c.fill_rect(full(w, h), BLUE);
    c.shape(&half, 10.0, place, PALE, 0.5, full(w, h));
    assert_eq!(c.pixel(1, 1), Some(mix(BLUE, PALE, 0.5)));
    // Nothing outside the clip, nothing for bad geometry.
    c.fill_rect(full(w, h), BLUE);
    c.shape(&square, 0.0, place, MAGENTA, 1.0, full(w, h));
    c.shape(&square, f32::NAN, place, MAGENTA, 1.0, full(w, h));
    c.shape(
        &square,
        15.0,
        place,
        MAGENTA,
        1.0,
        Rect {
            x: 30,
            y: 20,
            w: 5,
            h: 5,
        },
    );
    let nan = [[f32::NAN, 0.0, 1.0, f32::NAN]];
    c.shape(&nan, 15.0, place, MAGENTA, 1.0, full(w, h));
    for y in 0..h {
        for x in 0..w {
            assert_eq!(c.pixel(x, y), Some(BLUE), "{x},{y}");
        }
    }
}

/// The two shapes close, stay inside their drawing, and the logo has its open letters: its middle
/// row crosses the ink and the ground several times.
#[test]
fn test_lde9_the_two_shapes() {
    for (edges, width, height) in [
        (&*ISLAND, ISLAND_WIDTH, ISLAND_HEIGHT),
        (&*WORDMARK, WORDMARK_WIDTH, WORDMARK_WIDTH / 8.0),
    ] {
        assert!(edges.len() > 8);
        for [x0, y0, x1, y1] in edges {
            for (x, y) in [(x0, y0), (x1, y1)] {
                assert!((0.0..=width).contains(x) && (0.0..=height).contains(y));
            }
        }
        let turn: i32 = edges
            .iter()
            .map(|e| {
                i32::from(e[1] <= 30.0 && e[3] > 30.0) - i32::from(e[3] <= 30.0 && e[1] > 30.0)
            })
            .sum();
        assert_eq!(turn, 0, "closed");
    }
    let (w, h) = (512, 64);
    let mut data = buffer(w, h);
    let mut c = Canvas::new(&mut data, w, h).unwrap();
    c.fill_rect(full(w, h), BLUE);
    c.shape(&WORDMARK, WORDMARK_WIDTH, full(w, h), PALE, 1.0, full(w, h));
    let row: Vec<bool> = (0..w).map(|x| c.pixel(x, 32) == Some(PALE)).collect();
    let changes = row.windows(2).filter(|p| p[0] != p[1]).count();
    assert!(changes >= 8, "{changes}");
}

#[test]
fn test_lka10_paint_full_and_widget_only_write_inside_the_box() {
    let (w, h) = (640, 480);
    for design in DESIGNS {
        let l = Layout::for_surface(w, h, design).unwrap();
        for mut frame in [IDLE, scanning(), refused()] {
            frame.remote_label = REMOTE_VIEW_TEXT;
            let all = picture(w, h, design, &frame);
            assert_eq!(count(&all, MAGENTA), 0);
            let mut data = buffer(w, h);
            let mut c = Canvas::new(&mut data, w, h).unwrap();
            c.fill_rect(full(w, h), MAGENTA);
            paint_widget(&mut c, &l, &frame);
            for y in 0..h {
                for x in 0..w {
                    let want = if l.widget.contains(x, y) {
                        all[(y * w + x) as usize]
                    } else {
                        MAGENTA
                    };
                    assert_eq!(c.pixel(x, y), Some(want), "{design:?} {x},{y}");
                }
            }
        }
    }
}

/// The curtain: twelve mirrored bands, dark at the top, pink then pale at the bottom, more light
/// at the outside than at the centre, red only at the centre and only after a refusal.
#[test]
fn test_lde9_the_curtain_is_drawn_as_agreed() {
    let (w, h) = (1200, 800);
    let at = |p: &[Rgb], x: u32, y: u32| p[(y * w + x) as usize];
    let idle = picture(w, h, Design::Curtain, &IDLE);
    for band in 0..6 {
        let x = band * 100 + 50;
        for y in (0..h).step_by(7) {
            assert_eq!(
                at(&idle, x, y),
                at(&idle, w - 1 - x, y),
                "band {band} row {y}"
            );
        }
        let tint = if band % 3 == 1 {
            mix(BLUE, PALE, 0.05)
        } else {
            BLUE
        };
        assert_eq!(at(&idle, x, 0), tint, "dark at the top");
        assert_eq!(
            at(&idle, band * 100, 0),
            mix(tint, PALE, 0.16),
            "the edge of band {band}"
        );
    }
    assert_ne!(at(&idle, 50, h - 1), BLUE, "light at the bottom");
    assert!(
        at(&idle, 50, h - 1).0 > at(&idle, 550, h - 1).0,
        "more outside"
    );
    // Fully lit: pink at its own height, pale at the bottom end of it.
    let lit = picture(
        w,
        h,
        Design::Curtain,
        &FrameSpec {
            levels: [1.0; 6],
            ..IDLE
        },
    );
    assert_eq!(at(&lit, 50, 496), PINK, "992 of 1600 at place 0");
    assert_eq!(at(&lit, 50, 720), PALE, "448 of 1600 below it");
    let red = |p: &[Rgb], x: u32| at(p, x, h - 1);
    let no = picture(w, h, Design::Curtain, &refused());
    let shut = FrameSpec {
        refusal: 0.0,
        ..refused()
    };
    let shut = picture(w, h, Design::Curtain, &shut);
    for x in [50, 150, 250, 350] {
        assert_eq!(red(&no, x), red(&shut, x), "no red outside the centre");
    }
    for x in [450, 550, 650, 750] {
        let Rgb(r, g, b) = red(&no, x);
        let Rgb(wr, wg, wb) = DANGER_TEXT;
        assert!(
            r.abs_diff(wr) < 4 && g.abs_diff(wg) < 4 && b.abs_diff(wb) < 4,
            "{x}"
        );
    }
    assert!(count(&no, LABEL) > 200, "the words are on the screen");
    let still = picture(
        w,
        h,
        Design::Curtain,
        &FrameSpec {
            levels: [LIGHT_BLINK; 6],
            ..IDLE
        },
    );
    assert_ne!(still, idle);
}

/// The banner: its island never changes size, the logo and the words take the same place, and the
/// line says the state.
#[test]
fn test_lde9_the_banner_is_drawn_as_agreed() {
    let (w, h) = (2560, 200);
    let l = Layout::for_surface(w, h, Design::Banner).unwrap();
    let blink = FrameSpec {
        line: Line::Blink(1.0),
        label: AWAITING_INTENT_TEXT,
        ..IDLE
    };
    let frames = [IDLE, scanning(), blink, refused()];
    let shape = |f: &FrameSpec| -> Vec<bool> {
        picture(w, h, Design::Banner, f)
            .iter()
            .map(|p| *p == INK)
            .collect()
    };
    let island = shape(&IDLE);
    for f in &frames {
        assert!(shape(f) == island, "{} changes the island", f.label);
    }
    let lit = |f: &FrameSpec, color: Rgb| {
        let p = picture(w, h, Design::Banner, f);
        let y = l.line.y + 2;
        (l.line.x..l.line.right())
            .filter(|x| p[(y * w + x) as usize] == color)
            .map(|x| x - l.line.x)
            .collect::<Vec<_>>()
    };
    let range = |v: &[u32]| (v.first().copied(), v.last().copied(), v.len());
    assert!(lit(&IDLE, PALE).is_empty() && lit(&IDLE, REMOTE_VIEW).is_empty());
    assert_eq!(range(&lit(&scanning(), PALE)), (Some(0), Some(175), 176));
    let end = FrameSpec {
        line: Line::Travel(1.0),
        ..scanning()
    };
    assert_eq!(range(&lit(&end, PALE)), (Some(177), Some(352), 176));
    assert_eq!(range(&lit(&blink, PALE)), (Some(49), Some(300), 184));
    let shut = FrameSpec {
        line: Line::Blink(0.0),
        ..blink
    };
    assert!(lit(&shut, PALE).is_empty());
    assert_eq!(lit(&refused(), REMOTE_VIEW).len(), 353);
    // Halfway through a change neither the old nor the new content is on the island.
    let half = FrameSpec {
        fade: 0.5,
        line: Line::Rest,
        ..scanning()
    };
    assert_eq!(count(&picture(w, h, Design::Banner, &half), PALE), 0);
    let start = FrameSpec {
        fade: 0.0,
        line: Line::Rest,
        ..scanning()
    };
    assert_eq!(
        picture(w, h, Design::Banner, &start),
        picture(w, h, Design::Banner, &IDLE),
        "the first frame still shows the logo"
    );
}

/// RVI6 (GitHub #763): the remote view line is painted with every design, `off` included, in the
/// warning colour and only when the frame carries it; inside the island while the banner idles.
#[test]
fn test_rvi_remote_view_line_font_and_painting() {
    for text in [REMOTE_VIEW_TEXT, AWAITING_INTENT_TEXT] {
        for c in text.chars().filter(|c| *c != ' ') {
            let g = glyph(c).unwrap_or_else(|| panic!("missing glyph {c}"));
            assert!(g.iter().any(|row| *row != 0), "{c} is blank");
            assert!(g.iter().all(|row| *row < 32), "{c} wider than 5 columns");
        }
    }
    let (w, h) = (1280, 720);
    for design in DESIGNS {
        let l = Layout::for_surface(w, h, design).unwrap();
        for state in [IDLE, scanning()] {
            assert_eq!(count(&picture(w, h, design, &state), REMOTE_VIEW), 0);
            let with = FrameSpec {
                remote_label: REMOTE_VIEW_TEXT,
                ..state
            };
            let p = picture(w, h, design, &with);
            assert!(
                count(&p, REMOTE_VIEW) > 200,
                "{design:?}: the line is drawn"
            );
            let inside = design == Design::Banner && state.label.is_empty();
            let place = if inside { l.island } else { l.notice };
            for (i, _) in p.iter().enumerate().filter(|(_, c)| **c == REMOTE_VIEW) {
                let (x, y) = (i as u32 % w, i as u32 / w);
                assert!(place.contains(x, y), "{design:?} {x},{y}");
            }
        }
    }
    // Every part of it fits between its borders.
    for (w, h) in SIZES.into_iter().filter(|(w, _)| *w >= 800) {
        let l = Layout::for_surface(w, h, Design::Off).unwrap();
        assert!(text_width(REMOTE_VIEW_TEXT, Layout::notice_scale(w)) + 8 < l.notice.w);
    }
}
