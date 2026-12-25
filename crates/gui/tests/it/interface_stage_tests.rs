//! The background at rest (matrix DUI29): how many pictures it asks for.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Contractual test suite counts frames of a simulated screen"
)]

use std::time::Duration;

use eframe::egui::{self, pos2, Rect, ViewportId};
use soos_gui::interface::stage::Stage;
use soos_gui::motion::{install_prefs, MotionPrefs};

/// Pictures drawn in ten seconds on a screen of 60 pictures per second, by a window that draws
/// only when it was asked to. Also the longest wait between two pictures.
fn pictures(prefs: MotionPrefs, focused: bool) -> (u32, f64) {
    let ctx = egui::Context::default();
    let mut stage = Stage::default();
    let (mut screens, mut count, mut longest) = (0.0_f64, 0, 0.0_f64);
    while screens < 600.0 {
        install_prefs(&ctx, prefs);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1280.0, 725.0))),
            time: Some(1.0 + screens / 60.0),
            predicted_dt: 1.0 / 60.0,
            focused,
            ..Default::default()
        };
        let output = ctx.run_ui(input, |ui| {
            stage.paint(ui, None);
        });
        let asked = output
            .viewport_output
            .get(&ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        count += 1;
        let wait = (asked.as_secs_f64() * 60.0 - 0.01).ceil().max(1.0);
        longest = longest.max(wait / 60.0);
        screens += wait;
    }
    (count, longest)
}

/// DUI29: twenty pictures per second for the light, no more and hardly fewer; none without the
/// focus or with reduced motion.
#[test]
fn test_dui29_the_light_asks_for_twenty_pictures_a_second() {
    let (count, longest) = pictures(MotionPrefs::FULL, true);
    assert!((196..=204).contains(&count), "{count} pictures in 10 s");
    assert!(longest <= 0.051, "{longest} s without a picture");
    for (prefs, focused) in [(MotionPrefs::FULL, false), (MotionPrefs::REDUCED, true)] {
        let (count, _) = pictures(prefs, focused);
        assert!(count <= 2, "{count} pictures at rest: {prefs:?} {focused}");
    }
}
