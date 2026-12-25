//! Brand redesign layout and rendering-helper contracts (VERIFICATION_MATRIX GUX9..GUX13).
//!
//! - GUX9: a weight is a font family, and no letter is drawn twice to look bold.
//! - GUX10: the progress of an enrolment has no pipe at zero and one per sample after that.
//! - GUX11: the right column shrinks, then drops its decoration, before a function loses its
//!   place; every column ends level with the main tile.
//! - GUX12: the real geometry of the window (`interface::grid`) keeps the CLP4 / GARP3 minimum
//!   canvas sizes, developer notice included.
//! - GUX13: the brand path mapping never panics on an inverted or non-finite rectangle.
//! - DSK6: the application id is a valid reverse-DNS id (GitHub #361).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::float_cmp,
    reason = "Contractual integration tests use assertions, indexing and exact float checks"
)]

use eframe::egui::epaint::Shape;
use eframe::egui::{self, pos2, vec2, FontFamily, Rect};
use soos_gui::daemon_control::DaemonState;
use soos_gui::interface::grid::{Grid, MEDIUM};
use soos_gui::interface::shell::{self, Service};
use soos_gui::{brand, theme};
use soos_scene::{Pipes, Stage};

/// Height allowance of the developer-store notice plus its gap (two wrapped lines).
const DEV_BANNER_ALLOWANCE: f32 = 80.0;

/// The windows of a person: the smallest one, usual ones, a flat one, a tall one.
const WINDOWS: [(f32, f32); 7] = [
    (900.0, 600.0),
    (1120.0, 780.0),
    (1280.0, 725.0),
    (1512.0, 982.0),
    (1800.0, 700.0),
    (1080.0, 1920.0),
    (2560.0, 1440.0),
];

fn grid(window_w: f32, window_h: f32, notices: f32) -> Grid {
    let full = Rect::from_min_size(pos2(0.0, 0.0), vec2(window_w, window_h));
    Grid::new(full, notices)
}

/// The picture of the Live page (or of Enrollment) under the developer notice, and its tile.
fn picture(window: (f32, f32), enroll: bool, aspect: f32) -> (Rect, Rect) {
    let grid = grid(window.0, window.1, DEV_BANNER_ALLOWANCE);
    let tiles = if enroll { grid.enroll(6) } else { grid.live(6) };
    (grid.picture(tiles.get(0), aspect), tiles.get(0))
}

/// GUX9: the weight of a title comes from its font family, never from drawing it twice a pixel
/// apart, so it is the same wherever the text lands on screen.
#[test]
fn test_gux9_weights_are_font_families_and_no_letter_is_drawn_twice() {
    let service = Service {
        state: DaemonState::Active,
        busy: false,
        paused_here: false,
        face: None,
        lost: None,
        absence_lock: None,
    };
    let open = soos_gui::app::AppTab::LiveInspection;
    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.set_pixels_per_point(scale);
        let mut last = Vec::new();
        for _ in 0..3 {
            let output = ctx.run_ui(Default::default(), |ui| {
                shell::bar(ui, &grid(1280.0, 725.0, 0.0), open, &service, None);
            });
            last = output.shapes;
        }
        let mut texts = Vec::new();
        for clipped in &last {
            if let Shape::Text(text) = &clipped.shape {
                for section in &text.galley.job.sections {
                    let known = [
                        FontFamily::Proportional,
                        FontFamily::Monospace,
                        FontFamily::Name(MEDIUM.into()),
                    ];
                    assert!(known.contains(&section.format.font_id.family));
                }
                texts.push((text.galley.text().to_owned(), text.pos));
            }
        }
        assert!(texts.len() >= 4, "the four tabs are written");
        for (i, (text, at)) in texts.iter().enumerate() {
            for (other, there) in texts.iter().skip(i + 1) {
                assert!(
                    text != other || at.distance(*there) > 4.0,
                    "{text:?} is drawn twice at {at:?}"
                );
            }
        }
    }
}

/// GUX10: the progress of an enrolment claims nothing at zero, and after that exactly the samples
/// that were taken: one pipe stands for each, sixteen at most.
#[test]
fn test_gux10_progress_has_no_pipe_at_zero_and_one_per_sample() {
    let heights = |stage| {
        let mut pipes = Pipes::new();
        pipes.step(stage, f32::NAN, 1.0 / 60.0, true);
        *pipes.heights()
    };
    assert_eq!(heights(Stage::Idle), [0.0; 16]);
    for taken in [0_u8, 1, 4, 5, 15, 16, 17, 255] {
        let heights = heights(Stage::Running { taken });
        let standing = heights.iter().filter(|h| **h > 0.2).count();
        assert_eq!(standing, usize::from(taken.min(16)), "{taken}");
        // The ones that wait stay low, so none can be taken for a sample.
        let waiting = heights.iter().filter(|h| **h <= 0.2);
        assert!(waiting.clone().all(|h| *h < 0.075), "{taken}: {heights:?}");
    }
}

/// GUX11: when the window gets lower, the decoration shrinks to its least size, then leaves; the
/// analysis keeps the lines it needs and the score never leaves. The column always ends at the
/// bottom of the page.
#[test]
fn test_gux11_the_column_shrinks_its_decoration_before_a_function_loses_its_place() {
    for (rows, width) in [(6_u8, 1280.0), (11, 1280.0), (6, 2560.0), (11, 900.0)] {
        let mut height = 1600.0;
        let mut left = false;
        let (mut with, mut without) = (0, 0);
        while height >= 600.0 {
            // Under three notices: the lowest place a page is ever given.
            let grid = grid(width, height, 140.0);
            let tiles = grid.live(usize::from(rows));
            let need = grid.unit.px(68.0 + 58.0) + grid.unit.line(44.0) * f32::from(rows);
            let room = grid.body.height() * 0.6;
            assert!(tiles.get(1).height() >= need.min(room) - 0.01, "{height}");
            assert!(tiles.all[2].is_some(), "the score never leaves");
            let last = if let Some(avatar) = tiles.all[3] {
                assert!(!left, "a decoration that left does not come back lower");
                assert!(avatar.height() >= grid.unit.px(250.0) - 0.01);
                with += 1;
                avatar
            } else {
                left = true;
                without += 1;
                tiles.get(2)
            };
            assert!((last.max.y - grid.body.max.y).abs() < 0.01, "{height}");
            height -= 20.0;
        }
        assert!(with > 0, "{width}: a high window shows the avatar");
        assert!(rows == 6 || without > 0, "{width}: a low one does not");
    }
}

#[test]
fn test_gux11_profiles_column_ends_level_with_the_main_card() {
    let mut seen = [false; 2];
    for (w, h) in WINDOWS {
        for notices in [0.0, DEV_BANNER_ALLOWANCE, 240.0] {
            let tiles = grid(w, h, notices).profiles();
            let last = tiles.iter().last().unwrap();
            assert!((last.max.y - tiles.get(0).max.y).abs() < 0.01, "{w}x{h}");
            seen[usize::from(tiles.all[2].is_some())] = true;
        }
    }
    // No room for both: the details take the whole height. Otherwise the faces stand under them.
    assert_eq!(seen, [true, true]);
}

#[test]
fn test_gux12_live_canvas_keeps_clp4_minimums_with_the_dev_banner() {
    let (live, _) = picture((1120.0, 780.0), false, 4.0 / 3.0);
    assert!(
        live.width() >= 500.0 && live.height() >= 350.0,
        "1120x780: {live:?}"
    );
    let (small, _) = picture((900.0, 600.0), false, 4.0 / 3.0);
    assert!(
        small.width() >= 450.0 && small.height() >= 300.0,
        "900x600: {small:?}"
    );
}

#[test]
fn test_gux12_enrollment_canvas_keeps_garp3_minimums_with_the_dev_banner() {
    for window in [(1120.0, 780.0), (900.0, 600.0)] {
        let (canvas, _) = picture(window, true, 16.0 / 9.0);
        assert!(
            canvas.width() >= 450.0 && canvas.height() >= 250.0,
            "{window:?}: {canvas:?}"
        );
    }
}

#[test]
fn test_gux12_video_is_centered_in_the_main_area_and_never_overflows() {
    for window in WINDOWS {
        for aspect in [4.0 / 3.0, 16.0 / 9.0, 9.0 / 16.0] {
            let (video, tile) = picture(window, false, aspect);
            assert!((video.center() - tile.center()).length() < 0.01);
            assert!(tile.contains_rect(video), "{window:?}");
            assert!((video.aspect_ratio() - aspect).abs() < 1e-3, "{window:?}");
        }
    }
    // Degenerate aspect falls back to 4:3 instead of producing NaN.
    let main = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    assert_eq!(theme::fit_video(main, f32::NAN).size(), vec2(400.0, 300.0));
}

#[test]
fn test_gux13_brand_paths_tolerate_inverted_and_non_finite_rects() {
    let inverted = Rect::from_min_max(pos2(100.0, 50.0), pos2(0.0, 0.0));
    let normal = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0));
    for poly in brand::star_polylines(inverted) {
        for p in poly {
            assert!(normal.expand(0.01).contains(p));
        }
    }
    assert!(!brand::wordmark_polylines(inverted).is_empty());
    let nan = Rect::from_min_max(pos2(f32::NAN, 0.0), pos2(10.0, 10.0));
    assert!(brand::wordmark_paths(nan).is_empty());
    assert!(brand::star_paths(nan).is_empty());
}

/// GUX11: the form of Enrollment and the details of Profiles need 150 + 500 design pixels. When the
/// column has no room for both, the decoration gives them its whole place.
#[test]
fn test_gux11_a_form_takes_the_whole_column_before_it_scrolls() {
    let mut seen = [false; 2];
    for ((w, h), notices) in WINDOWS.into_iter().flat_map(|w| [(w, 0.0), (w, 240.0)]) {
        let grid = grid(w, h, notices);
        let need = grid.unit.px(150.0) + grid.unit.line(500.0);
        for tiles in [grid.enroll(6), grid.profiles()] {
            let form = tiles.get(1);
            let decorated = tiles.all[2].is_some();
            assert!(form.height() >= need.min(grid.body.height()) - 0.01);
            assert!(decorated || (form.max.y - grid.body.max.y).abs() < 0.01);
            seen[usize::from(decorated)] = true;
        }
    }
    assert_eq!(seen, [true, true]);
}

/// DSK6 (GitHub #361): the app id is a reverse-DNS id that Wayland, X11, the desktop entry
/// specification and AppStream all accept: at least three segments of ASCII letters, digits
/// and underscores, none empty or starting with a digit, and no hyphen.
#[test]
fn test_dsk6_app_id_is_a_valid_reverse_dns_id() {
    let segments: Vec<&str> = brand::APP_ID.split('.').collect();
    assert!(segments.len() >= 3, "{segments:?}");
    for segment in segments {
        let first = segment.chars().next().expect("non-empty segment");
        assert!(!first.is_ascii_digit(), "{segment}");
        assert!(
            segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "{segment}"
        );
    }
    assert_eq!(brand::APP_ID, "io.github.soos_security.soos");
}
