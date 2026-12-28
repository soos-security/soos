//! Brand theme contract tests for `soos-gui` (matrix GUX1..GUX8).
//!
//! Validates:
//! - The palette tokens equal the brand hex values of the design direction
//! - The installed egui visuals use the pale body, ink text and blue selection
//! - The measures of the window follow the design frame and the 900-wide minimum
//! - The service menu maps the state of the service and the busy flag exactly like the Pause and
//!   Resume buttons did (same privileged actions, none while busy, none when unknown)
//! - The wordmark and star geometry stay inside their target rectangles
//! - The procedural window icon has the requested size and the brand colors
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::float_cmp,
    reason = "Contractual integration tests use assertions, unwrap, and expect"
)]

use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect};
use soos_gui::brand;
use soos_gui::daemon_control::DaemonState;
use soos_gui::interface::controls::{self, Kind};
use soos_gui::interface::grid::{Grid, Unit};
use soos_gui::interface::shell::{Face, Service, TABS};
use soos_gui::interface::{icons, Ask};
use soos_gui::theme;

fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

#[test]
fn test_gux1_palette_tokens_match_brand_hex_values() {
    assert_eq!(rgb(theme::BLUE), [0x00, 0x47, 0xBB], "brand blue #0047BB");
    assert_eq!(
        rgb(theme::PALE),
        [0xED, 0xF1, 0xFF],
        "Brilliant White #EDF1FF"
    );
    assert_eq!(rgb(theme::INK), [0x10, 0x18, 0x20], "ink #101820");
    assert_eq!(rgb(theme::PINK), [0xE5, 0x9B, 0xDC], "pink #E59BDC");
    for c in [theme::BLUE, theme::PALE, theme::INK, theme::PINK] {
        assert_eq!(c.a(), 255, "brand tokens are opaque");
    }
}

#[test]
fn test_gux2_visuals_use_pale_body_ink_text_and_blue_selection() {
    let v = theme::visuals();
    assert!(!v.dark_mode, "the brand theme is a light theme");
    assert_eq!(v.panel_fill, theme::PALE);
    assert_eq!(v.window_fill, theme::PALE);
    assert_eq!(v.selection.bg_fill, theme::BLUE);
    assert_eq!(v.widgets.noninteractive.fg_stroke.color, theme::INK);
    assert_eq!(v.widgets.inactive.fg_stroke.color, theme::INK);
    assert_eq!(v.window_stroke.color, theme::BLUE);
    assert!(v.window_corner_radius.nw >= 12, "windows are rounded");
}

#[test]
fn test_gux2_apply_installs_the_light_brand_theme() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let _ = ctx.run_ui(Default::default(), |ui| {
        assert_eq!(ui.visuals().panel_fill, theme::PALE);
        assert_eq!(ui.visuals().selection.bg_fill, theme::BLUE);
    });
}

/// GUX3 on the new grid: exact at the design frame, wide enough in the smallest window, and never
/// larger than the largest scale.
#[test]
fn test_gux3_metrics_follow_reference_and_minimum_window() {
    let measures = |w: f32, h: f32| {
        let grid = Grid::new(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h)), 0.0);
        (grid.unit.u, grid.body.min.x, grid.live(6).get(1).width())
    };
    let near = |a: f32, b: f32| (a - b).abs() < 0.05;
    let (u, margin, column) = measures(2559.0 / 2.0, 1449.0 / 2.0);
    assert!(near(u, 0.5) && near(margin, 35.7) && near(column, 357.5));

    let (_, margin, column) = measures(1120.0, 780.0);
    assert!((margin - 31.25).abs() < 0.1);
    assert!(column >= 250.0);

    let (_, margin, column) = measures(900.0, 600.0);
    assert!((20.0..=30.0).contains(&margin), "{margin}");
    assert!(column >= 250.0, "{column}");

    let (u, ..) = measures(6000.0, 4000.0);
    assert_eq!(u, 1.0, "the scale never exceeds the size of the design");
}

/// What the service menu knows when nothing but the state was read.
fn service(state: DaemonState, busy: bool) -> Service {
    Service {
        state,
        busy,
        paused_here: false,
        face: None,
        lost: None,
        absence_lock: None,
    }
}

#[test]
fn test_gux4_service_menu_active_requests_pause() {
    let (title, _, button) = service(DaemonState::Active, false).words();
    assert_eq!(title, "soos is active");
    assert_eq!(button, Some(("Pause", Ask::Pause)));
}

#[test]
fn test_gux4_service_menu_inactive_requests_resume() {
    let stopped = service(DaemonState::Inactive, false);
    let here = Service {
        paused_here: true,
        ..stopped
    };
    // "Paused" is said only of a pause that this window made: anything else is a service that does
    // not run.
    for (service, title) in [(stopped, "soos is not running"), (here, "soos is paused")] {
        let (said, sentence, button) = service.words();
        assert_eq!(said, title);
        assert_eq!(
            sentence,
            Some("This PC unlocks with a password only, until you resume soos or restart the PC.")
        );
        assert_eq!(button, Some(("Resume", Ask::Resume)));
    }
}

#[test]
fn test_gux4_service_menu_unknown_claims_nothing_and_offers_nothing() {
    for busy in [false, true] {
        // Whatever else is known, nothing is concluded without the state of the service.
        let service = Service {
            face: Some(Face::Alone),
            lost: Some(false),
            absence_lock: Some(false),
            ..service(DaemonState::Unknown, busy)
        };
        let (title, sentence, button) = service.words();
        assert_eq!(title, "The state of soos is not known yet.");
        assert!(sentence.is_none_or(|text| !text.contains("ready")));
        assert_eq!(button, None, "no action without a state");
    }
}

/// The menu says what the face opens on this PC, and never that it is ready: lost mode, which only an
/// administrator can read, may still refuse it.
#[test]
fn test_gux4_service_menu_says_what_the_face_opens() {
    let words = |face, lost, absence_lock| {
        let service = Service {
            face,
            lost,
            absence_lock,
            ..service(DaemonState::Active, false)
        };
        service.words().1
    };
    for lost in [None, Some(false)] {
        for (face, absence_lock, said) in [
            (
                Face::Alone,
                Some(false),
                "Face unlock is turned on. The camera turns on only when it is needed.",
            ),
            (
                Face::Alone,
                Some(true),
                "Face unlock is turned on. The camera stays on to lock this PC when you leave.",
            ),
            (
                Face::WithKey,
                Some(false),
                "Your face and your security key unlock this PC together.",
            ),
            (
                Face::Unused,
                Some(false),
                "Your face is not used to unlock. The security key is.",
            ),
            (
                Face::Off,
                Some(false),
                "Face unlock is turned off in Settings.",
            ),
        ] {
            assert_eq!(words(Some(face), lost, absence_lock), Some(said));
        }
        // What was not read is not said.
        assert_eq!(words(None, lost, Some(false)), None);
        assert_eq!(words(Some(Face::Alone), lost, None), None);
    }
    for face in [None, Some(Face::Alone), Some(Face::Unused)] {
        assert_eq!(
            words(face, Some(true), Some(false)),
            Some("Lost mode is on. Only the password opens this PC.")
        );
    }
}

#[test]
fn test_gux4_service_menu_busy_offers_nothing_and_says_what_it_waits_for() {
    for state in [DaemonState::Active, DaemonState::Inactive] {
        let (_, sentence, button) = service(state, true).words();
        assert_eq!(button, None, "never stack Polkit dialogs");
        assert_eq!(sentence, Some("Waiting for the administrator password."));
    }
}

#[test]
fn test_gux5_wordmark_geometry_fits_inside_target_rect() {
    let target = Rect::from_min_size(pos2(40.0, 13.0), vec2(300.0, 18.0));
    let fitted = brand::fit_aspect(target, brand::WORDMARK_VIEWBOX);
    assert!(target.expand(0.01).contains_rect(fitted));
    assert!((fitted.height() - 18.0).abs() < 0.01, "height-bound fit");
    assert!((fitted.width() - 18.0 * 512.0 / 64.0).abs() < 0.05);

    let polylines = brand::wordmark_polylines(fitted);
    assert_eq!(polylines.len(), 3, "one outline and the two star spikes");
    for poly in &polylines {
        assert!(poly.len() >= 3);
        for p in poly {
            assert!(fitted.expand(0.01).contains(*p), "{p:?} escapes {fitted:?}");
        }
    }
}

#[test]
fn test_gux5_star_geometry_fits_inside_target_rect() {
    let target = Rect::from_min_size(pos2(10.0, 20.0), vec2(259.0, 300.0));
    let fitted = brand::fit_aspect(target, brand::STAR_VIEWBOX);
    assert!(target.expand(0.01).contains_rect(fitted));
    assert!((fitted.width() - 259.0).abs() < 0.01, "width-bound fit");
    for poly in brand::star_polylines(fitted) {
        for p in &poly {
            assert!(fitted.expand(0.01).contains(*p));
        }
    }
}

#[test]
fn test_gux6_rasterizer_covers_squares_exactly() {
    let full = vec![vec![
        pos2(0.0, 0.0),
        pos2(10.0, 0.0),
        pos2(10.0, 10.0),
        pos2(0.0, 10.0),
    ]];
    let cov = brand::rasterize(&[full], vec2(10.0, 10.0), 10, 10);
    assert_eq!(cov.len(), 100);
    assert!(cov.iter().all(|&c| c == 255));

    let left_half = vec![vec![
        pos2(0.0, 0.0),
        pos2(5.0, 0.0),
        pos2(5.0, 10.0),
        pos2(0.0, 10.0),
    ]];
    let cov = brand::rasterize(&[left_half], vec2(10.0, 10.0), 10, 10);
    assert_eq!(cov[0], 255);
    assert_eq!(cov[4], 255);
    assert_eq!(cov[5], 0);
    assert_eq!(cov[99], 0);
}

#[test]
fn test_gux6_wordmark_mask_has_ink_and_holes() {
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(257.0, 32.0));
    let paths = brand::wordmark_paths(rect);
    let cov = brand::rasterize(&paths, vec2(257.0, 32.0), 257, 32);
    let covered = cov.iter().filter(|&&c| c > 200).count();
    let empty = cov.iter().filter(|&&c| c == 0).count();
    assert!(covered > 257 * 32 / 4, "the letters are filled");
    assert!(empty > 257 * 32 / 8, "the counters stay open");
}

/// LOG4: on its own grid the wordmark has no blurred straight edge and no joint, and a half-turn
/// leaves it unchanged.
#[test]
fn test_log4_wordmark_is_sharp_on_the_grid_and_has_a_half_turn() {
    let rect = Rect::from_min_size(Pos2::ZERO, brand::WORDMARK_VIEWBOX);
    let cov = brand::rasterize(
        &brand::wordmark_paths(rect),
        brand::WORDMARK_VIEWBOX,
        512,
        64,
    );
    let at = |x: usize, y: usize| cov[y * 512 + x];
    // Along the bars of the two O, above and below the inner edges and across the old joints.
    for x in 152..232 {
        assert_eq!((at(x, 15), at(x, 16)), (255, 0), "upper bar, x {x}");
        assert_eq!((at(x, 47), at(x, 48)), (0, 255), "lower bar, x {x}");
    }
    for x in 262..271 {
        assert_eq!(
            (at(x, 15), at(x, 16)),
            (255, 255),
            "joint of the star, x {x}"
        );
    }
    for y in 17..32 {
        assert_eq!(
            (at(127, y), at(128, y)),
            (255, 255),
            "joint of S and O, y {y}"
        );
    }
    let differ = (0..64 * 512)
        .filter(|&i| cov[i].abs_diff(cov[64 * 512 - 1 - i]) > 16)
        .count();
    assert_eq!(differ, 0, "a half-turn changes {differ} pixels");
}

#[test]
fn test_gux7_window_icon_has_requested_size_and_brand_colors() {
    let icon = brand::window_icon(128);
    assert_eq!(icon.width, 128);
    assert_eq!(icon.height, 128);
    assert_eq!(icon.rgba.len(), 128 * 128 * 4);
    let px = |x: usize, y: usize| {
        let i = (y * 128 + x) * 4;
        [
            icon.rgba[i],
            icon.rgba[i + 1],
            icon.rgba[i + 2],
            icon.rgba[i + 3],
        ]
    };
    let blue = [0x00, 0x47, 0xBB, 255];
    let pale = [0xED, 0xF1, 0xFF, 255];
    assert_eq!(px(20, 20), blue, "top-left square");
    assert_eq!(px(108, 108), blue, "bottom-right square");
    assert_eq!(px(124, 3), blue, "top-right quarter disc");
    assert_eq!(px(3, 124), blue, "bottom-left quarter disc");
    assert_eq!(px(70, 58), pale, "top-right star spike");
    assert_eq!(px(58, 70), pale, "bottom-left star spike");
    assert!(icon.rgba.iter().skip(3).step_by(4).all(|&a| a == 255));
}

#[test]
fn test_gux8_header_tab_labels_fix_the_mockup_typo() {
    assert_eq!(
        TABS.map(|(_, name, _)| name),
        ["Live", "Enrollment", "Profiles", "Settings"]
    );
}

#[test]
fn test_gux8_brand_widgets_render_in_a_bare_context() {
    let ctx = egui::Context::default();
    theme::apply(&ctx);
    let output = ctx.run_ui(Default::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let unit = Unit::new(vec2(1120.0, 780.0));
            let row = |line: f32| Rect::from_min_size(pos2(0.0, 40.0 * line), vec2(259.0, 32.0));
            let mut name = String::from("alice");
            controls::button(ui, unit, row(0.0), Kind::Primary, "Save", true, 0);
            controls::switch(ui, unit, row(1.0), None, true, "Not known");
            controls::segments(ui, unit, row(2.0), &["A", "B"], Some(0), true, "Letters");
            controls::stepper(ui, unit, row(3.0), "3", [true, true], "Count");
            controls::menu(ui, unit, row(4.0), "alice", &[], None, "Person");
            controls::field(ui, unit, row(5.0), &mut name, "Account", true, "Account");
            controls::icon_button(ui, unit, row(6.0), &icons::CLOSE, theme::INK, "Close");
            brand::paint_wordmark(
                ui,
                Rect::from_min_size(pos2(0.0, 0.0), vec2(146.0, 18.0)),
                theme::PALE,
            );
        });
    });
    assert!(!output.shapes.is_empty());
}

/// Contrast of two opaque colours (WCAG 2.2, 1.4.3).
fn contrast(a: Color32, b: Color32) -> f32 {
    let light = |c: Color32| {
        let part = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b()) + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

/// DUI34: every letter of the new interface is readable where it stands, on the darkest and on the
/// brightest place the glass can take, and so is every mark.
#[test]
fn test_dui34_letters_are_readable_on_both_ends_of_the_glass() {
    let ends =
        <[_; 2]>::from(soos_scene::Glass::bounds()).map(|[r, g, b]| Color32::from_rgb(r, g, b));
    for (name, color) in [
        ("INK", theme::INK),
        ("INK_SECOND", theme::INK_SECOND),
        ("INK_QUIET", theme::INK_QUIET),
        ("GOOD", theme::GOOD),
        ("WATCH", theme::WATCH),
        ("WINE", theme::WINE),
        ("BLUE", theme::BLUE),
        ("SCORE_LABEL", theme::SCORE_LABEL),
    ] {
        for end in ends {
            let got = contrast(color, end);
            assert!(got >= 4.5, "{name} on {end:?}: {got:.2}");
        }
    }
    for end in ends {
        let got = contrast(theme::SWITCH_EDGE, end);
        assert!(got >= 3.0, "edge of a switch on {end:?}: {got:.2}");
    }
    // The dark strips let a little of the picture through.
    let [r, g, b, a] = theme::DARK.to_array();
    let through = 255 - a;
    let on_white = Color32::from_rgb(r + through, g + through, b + through);
    let on_black = Color32::from_rgb(r, g, b);
    for (what, letters, ground) in [
        ("tab", theme::PALE, theme::BLUE),
        ("open tab", theme::BLUE, theme::PALE),
        ("button", theme::WHITE, theme::BLUE),
        ("button under the pointer", theme::WHITE, theme::BLUE_HOVER),
        ("pressed button", theme::WHITE, theme::BLUE_PRESSED),
        ("button that deletes", theme::WHITE, theme::WINE),
        (
            "the same under the pointer",
            theme::WHITE,
            theme::WINE_HOVER,
        ),
        ("field", theme::INK, theme::FIELD),
        ("strip over a white picture", theme::WHITE, on_white),
        ("strip over a black picture", theme::WHITE, on_black),
    ] {
        let got = contrast(letters, ground);
        assert!(got >= 4.5, "{what}: {got:.2}");
    }
}

/// DUI119: the interface is written in the Geist of its design, two weights, and a number that
/// changes does not move: every digit has the same width. A letter that Geist does not have comes
/// from the built-in font, which has Greek and Cyrillic.
#[test]
fn test_dui119_the_interface_is_written_in_geist() {
    use eframe::egui::{FontFamily, FontId};
    let ctx = eframe::egui::Context::default();
    soos_gui::theme::apply(&ctx);
    let _ = ctx.run_ui(Default::default(), |_| ());
    let text = FontId::new(20.0, FontFamily::Proportional);
    let medium = FontId::new(20.0, FontFamily::Name("soos-medium".into()));
    ctx.fonts_mut(|fonts| {
        for (family, file) in [
            (&text.family, "Geist-Regular"),
            (&medium.family, "Geist-Medium"),
        ] {
            let names = &fonts.definitions().families[family];
            assert_eq!(names[0], file);
            assert!(names.len() > 1, "the built-in font stands behind");
        }
        for font in [&text, &medium] {
            let zero = fonts.glyph_width(font, '0');
            assert!(zero > 0.0);
            for digit in '1'..='9' {
                assert_eq!(fonts.glyph_width(font, digit), zero, "{digit}");
            }
            for sign in "Aé·…’“”–×≤≥→ЖΩ".chars() {
                assert!(fonts.has_glyph(font, sign), "{sign}");
            }
        }
        assert_ne!(
            fonts.glyph_width(&text, 'm'),
            fonts.glyph_width(&medium, 'm'),
            "two weights"
        );
    });
}
