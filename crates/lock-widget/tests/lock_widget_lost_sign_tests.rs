//! LMS8 (GitHub #908, owner decision 4 of 2026-12-23): the steady lost-mode sign of
//! `soos-lock-widget`: hidden unless shown, a red frame and the fixed line, the contact line only
//! when every character can be drawn, never a strobe.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite uses direct assertions"
)]

use soos_lock_widget::font::glyph;
use soos_lock_widget::layout::buffer_len;
use soos_lock_widget::lost_sign::{
    frame_px, frame_rects, lost_frame_matches_lockstatus, paint_lost_sign, sign_rects, text_rect,
    widget_lines, LOST_FRAME, MIN_FRAME_PX,
};
use soos_lock_widget::raster::Canvas;
use soos_lockstatus::lost_mode::{LostModeSignView, LOST_MODE_SIGN_TEXT};

fn view(show: bool, contact: &str) -> LostModeSignView {
    LostModeSignView {
        show,
        contact: contact.to_owned(),
    }
}

/// LMS8: the lines: none when hidden; the fixed line; the contact line only when drawable.
#[test]
fn test_lms8_widget_lines() {
    assert!(widget_lines(&view(false, "")).is_empty());
    assert_eq!(
        widget_lines(&view(true, "")),
        vec![LOST_MODE_SIGN_TEXT.to_owned()]
    );
    assert_eq!(
        widget_lines(&view(true, "+33 6 12 34 56 78")),
        vec![
            LOST_MODE_SIGN_TEXT.to_owned(),
            "+33 6 12 34 56 78".to_owned()
        ]
    );
    assert_eq!(
        widget_lines(&view(true, "Rückruf bitte")),
        vec![LOST_MODE_SIGN_TEXT.to_owned()],
        "undrawable characters: the contact line is left out, never half drawn"
    );
}

/// LMS8: the font draws the fixed line, the digits and `+`; it still has no glyph for `#`.
#[test]
fn test_lms8_font_covers_the_sign() {
    for c in LOST_MODE_SIGN_TEXT.chars().chain("0123456789+".chars()) {
        assert!(glyph(c).is_some(), "missing glyph {c:?}");
    }
    assert_eq!(glyph('#'), None);
}

/// LMS8: the frame geometry and colour.
#[test]
fn test_lms8_frame_geometry_and_colour() {
    assert!(lost_frame_matches_lockstatus());
    assert_eq!(frame_px(100, 100), MIN_FRAME_PX);
    assert_eq!(frame_px(3840, 2160), 27);
    let [top, bottom, left, right] = frame_rects(1920, 1080);
    let t = frame_px(1920, 1080);
    assert_eq!((top.x, top.y, top.w, top.h), (0, 0, 1920, t));
    assert_eq!((bottom.y, bottom.h), (1080 - t, t));
    assert_eq!((left.w, left.h), (t, 1080));
    assert_eq!((right.x, right.w), (1920 - t, t));
}

/// LMS8: painting with lines writes the red frame and leaves the centre untouched; without
/// lines nothing is written.
#[test]
fn test_lms8_paint_frame_and_text() {
    let (w, h) = (640, 360);
    let mut data = vec![0u8; buffer_len(w, h).unwrap()];
    let mut canvas = Canvas::new(&mut data, w, h).unwrap();
    paint_lost_sign(&mut canvas, &[]);
    assert_eq!(
        canvas.pixel(0, 0).unwrap(),
        canvas.pixel(w / 2, h / 2).unwrap(),
        "no lines: nothing"
    );

    let lines = widget_lines(&view(true, "+33 600"));
    paint_lost_sign(&mut canvas, &lines);
    for (x, y) in [
        (0, 0),
        (w - 1, h - 1),
        (0, h / 2),
        (w - 1, h / 2),
        (w / 2, 0),
    ] {
        assert_eq!(canvas.pixel(x, y).unwrap(), LOST_FRAME, "frame at {x},{y}");
    }
    assert_ne!(
        canvas.pixel(w / 2, h / 2).unwrap(),
        LOST_FRAME,
        "the centre stays clear"
    );
    let red_in_text_rows = (frame_px(w, h)..h / 2)
        .flat_map(|y| (frame_px(w, h)..w - frame_px(w, h)).map(move |x| (x, y)))
        .any(|(x, y)| canvas.pixel(x, y) == Some(LOST_FRAME));
    assert!(red_in_text_rows, "the text is drawn in the upper half");
}

/// LMS8: the text block never meets the box of the banner (which every animated frame repaints),
/// at the usual sizes, with one and two lines, so both stay readable; every rectangle the sign
/// writes is inside the surface. The curtain owns the whole surface: there the sign is painted
/// again over every frame (GitHub #1008), clear of the words of the state.
#[test]
fn test_lms8_text_never_meets_the_widget_box() {
    use soos_lock_eyes::design::Design;
    use soos_lock_widget::layout::Layout;
    for (w, h) in [
        (800, 600),
        (1280, 720),
        (1366, 768),
        (1920, 1080),
        (1920, 1200),
        (2560, 1440),
        (3840, 2160),
        (1080, 1920),
    ] {
        let curtain = Layout::for_surface(w, h, Design::Curtain).unwrap();
        for count in [1, 2] {
            let text = text_rect(w, h, count);
            for design in [Design::Banner, Design::Off] {
                let layout = Layout::for_surface(w, h, design).unwrap();
                let meet = text.intersect(&layout.widget);
                assert!(meet.w == 0 || meet.h == 0, "{w}x{h}, {count} lines");
            }
            assert!(text.y >= curtain.notice.bottom(), "{w}x{h}");
            assert!(
                f64::from(text.bottom()) < f64::from(curtain.word_top),
                "{w}x{h}"
            );
            for rect in sign_rects(w, h, count) {
                assert!(rect.right() <= w && rect.bottom() <= h, "{w}x{h}");
            }
        }
    }
}

/// LMS8: a usual contact line draws in full (letters, digits and `+ @ . , - / ( ) ' ! ?`).
#[test]
fn test_lms8_usual_contact_lines_draw() {
    for contact in [
        "Reward if found: call +33 6 00 00 00 00",
        "Please return: owner@example.org",
        "Call Jane Doe (555) 010-0199, thanks!",
    ] {
        assert_eq!(widget_lines(&view(true, contact)).len(), 2, "{contact}");
    }
}
