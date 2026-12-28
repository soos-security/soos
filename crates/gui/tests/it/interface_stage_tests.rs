//! The background at rest (matrix DUI29, DUI122): how many pictures it asks for, and what it leaves out.

#![allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Contractual test suite counts frames of a simulated screen"
)]

use std::time::Duration;

use eframe::egui::{self, pos2, Color32, Mesh, Pos2, Rect, Shape, ViewportId};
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

/// One picture of the cascade in a window of 1280 x 725, `seconds` after the first one, with `tiles` on it.
fn cascade(ctx: &egui::Context, stage: &mut Stage, seconds: f64, tiles: Option<&[Rect]>) -> Mesh {
    let input = egui::RawInput {
        screen_rect: Some(WINDOW),
        time: Some(1.0 + seconds),
        focused: true,
        ..Default::default()
    };
    let output = ctx.run_ui(input, |ui| {
        stage.paint(ui, None);
        if let Some(tiles) = tiles {
            stage.hide_under(ui, tiles.to_vec());
        }
    });
    let mut meshes = output.shapes.into_iter().filter_map(|s| match s.shape {
        Shape::Mesh(mesh) => Some(Mesh::clone(&mesh)),
        _ => None,
    });
    let mesh = meshes.next();
    assert!(mesh.is_some() && meshes.next().is_none(), "painted once");
    mesh.unwrap_or_default()
}

const WINDOW: Rect = Rect {
    min: Pos2::ZERO,
    max: pos2(1280.0, 725.0),
};

type Triangle = [(Pos2, Color32); 3];

fn triangles(mesh: &Mesh) -> Vec<Triangle> {
    let corner = |i: u32| {
        let vertex = mesh.vertices.get(i as usize).copied();
        vertex.map_or((Pos2::ZERO, Color32::RED), |v| (v.pos, v.color))
    };
    let all = mesh.indices.as_chunks::<3>().0.iter();
    all.map(|t| t.map(corner)).collect()
}

/// DUI122: only what an opaque tile hides, or what lies out of the window, is left out of the cascade.
/// The rest is the same drawing, in the same order and with the light of that moment, whatever the
/// tiles do from one frame to the next.
#[test]
fn test_dui122_only_what_a_tile_hides_is_left_out_of_the_cascade() {
    let ctx = egui::Context::default();
    install_prefs(&ctx, MotionPrefs::FULL);
    let (mut whole, mut cut) = (Stage::default(), Stage::default());
    let large = [
        Rect::from_min_max(pos2(36.0, 61.0), pos2(875.0, 698.0)),
        Rect::from_min_max(pos2(886.0, 61.0), pos2(1244.0, 698.0)),
    ];
    let steps: [Option<&[Rect]>; 9] = [
        Some(&large),
        Some(&large),
        Some(&large),
        large.get(..1),
        Some(&[]),
        large.get(1..),
        // Nothing is said of this frame: it is painted like the last one, then the whole cascade is there.
        None,
        None,
        Some(&large),
    ];
    let hidden = |t: &Triangle, tiles: &[Rect]| {
        let place = Rect::from_points(&t.map(|(p, _)| p));
        !place.intersects(WINDOW) || tiles.iter().any(|tile| tile.contains_rect(place))
    };
    let mut lights = Vec::new();
    let mut before: &[Rect] = &[];
    for (step, tiles) in (0_u8..).zip(steps) {
        let seconds = f64::from(step) * 0.1;
        let all = triangles(&cascade(&ctx, &mut whole, seconds, None));
        let mesh = cascade(&ctx, &mut cut, seconds, tiles);
        let seen = triangles(&mesh);
        let known = tiles.unwrap_or_default();
        let tiles = tiles.unwrap_or(before);
        before = known;
        let kept: Vec<_> = all.iter().filter(|t| !hidden(t, tiles)).copied().collect();
        assert!(seen == kept, "step {step}: another drawing");
        if tiles.len() == 2 {
            // What it is for: the page sends and paints a third of it at most.
            assert!(
                seen.len() * 3 < all.len(),
                "{} of {}",
                seen.len(),
                all.len()
            );
            assert!(mesh.vertices.len() * 3 < 7_048, "corners that nothing uses");
        }
        lights.push(seen);
    }
    assert!(lights.first() != lights.get(1), "the light moves");
}
