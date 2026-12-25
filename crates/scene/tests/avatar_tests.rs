//! DUI16 to DUI19: the head of the desktop interface, seen from outside the crate.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test code works on small, checked sizes"
)]

mod common;

use common::{Canvas, Texture};
use soos_scene::{light_table, Avatar, Mesh, Pose, View, LIGHT_SIZE};
use std::collections::HashMap;

const ASSET: &[u8] = include_bytes!("../assets/head.bin");

/// The tile of the design, one pixel to a point, with the head where the approved pictures have it.
const TILE: [usize; 2] = [717, 513];
const VIEW: View = View {
    x: 424.6,
    y: 262.1,
    scale: 190.0,
    pixel: 1.0,
    built: 1.0,
};
const BACK: [f32; 3] = [0.82, 0.83, 0.94];

fn pose(yaw: f32, pitch: f32, roll: f32) -> Pose {
    Pose { yaw, pitch, roll }
}

/// A head that already shows this pose, eyes open.
fn posed(at: Pose) -> Avatar {
    let mut avatar = Avatar::new();
    avatar.aim(Some(at));
    avatar.step(0.0, true);
    avatar
}

fn picture(mesh: &Mesh, scale: f32) -> Canvas {
    let table = light_table();
    let mut canvas = Canvas::new(TILE[0], TILE[1], BACK);
    let light = Texture {
        size: LIGHT_SIZE,
        pixels: &table,
    };
    canvas.paint(mesh, scale, Some(&light));
    canvas
}

/// How much of each pixel the drawing covers, whatever its colours.
fn cover(mesh: &Mesh) -> Canvas {
    let mut white = mesh.clone();
    for v in &mut white.vertices {
        v.color = [v.color[3]; 4];
    }
    let mut canvas = Canvas::new(TILE[0], TILE[1], [0.0; 3]);
    canvas.paint(&white, 1.0, None);
    canvas
}

fn rgb(canvas: &Canvas, x: usize, y: usize) -> [i32; 3] {
    let p = canvas.at(x, y);
    [0, 1, 2].map(|k| (p[k] * 255.0).round() as i32)
}

/// A point of the instrument on the picture, turned by nothing: only the light perspective applies.
fn on_screen(x: f32, y: f32, z: f32) -> [usize; 2] {
    let k = VIEW.scale / (1.0 - 0.09 * z);
    [(VIEW.x + x * k) as usize, (VIEW.y - y * k) as usize]
}

struct Asset {
    points: Vec<[f32; 3]>,
    /// Point, normal, material.
    corners: Vec<(usize, [f32; 3], u8)>,
    faces: Vec<[usize; 3]>,
    /// Place, normal, whether a line comes from the mark before.
    marks: Vec<([f32; 3], [f32; 3], u8)>,
}

/// Reads the file on its own, not through the crate.
fn asset() -> Asset {
    let number = |b: &[u8], k: usize| usize::from(u16::from_le_bytes([b[k], b[k + 1]]));
    let [p, c, t, m] = [0, 2, 4, 6].map(|k| number(ASSET, k));
    let (points, rest) = ASSET[8..].split_at(p * 6);
    let (corners, rest) = rest.split_at(c * 8);
    let (faces, marks) = rest.split_at(t * 6);
    assert_eq!(marks.len(), m * 10, "the file ends with its last mark");
    let unit = |b: &[u8], k: usize| f32::from(i16::from_le_bytes([b[k], b[k + 1]])) / 16384.0;
    let place = |b: &[u8]| [0, 2, 4].map(|k| unit(b, k));
    let normal = |b: &[u8]| [b[0], b[1], b[2]].map(|n| f32::from(n.cast_signed()) / 127.0);
    Asset {
        points: points.as_chunks::<6>().0.iter().map(|b| place(b)).collect(),
        corners: corners
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| (number(b, 0), normal(&b[2..]), b[6]))
            .collect(),
        faces: faces
            .as_chunks::<6>()
            .0
            .iter()
            .map(|b| [0, 2, 4].map(|k| number(b, k)))
            .collect(),
        marks: marks
            .as_chunks::<10>()
            .0
            .iter()
            .map(|b| (place(b), normal(&b[6..]), b[9]))
            .collect(),
    }
}

#[test]
fn test_dui16_the_asset_is_small_and_every_number_in_it_is_in_range() {
    let a = asset();
    assert!(ASSET.len() <= 160 * 1024, "{} bytes", ASSET.len());
    assert!(a.corners.len() <= 5_000, "{} corners", a.corners.len());
    assert!(a.faces.len() <= 9_000, "{} triangles", a.faces.len());
    assert!(a.corners.iter().all(|c| c.0 < a.points.len() && c.2 < 5));
    assert!(a.faces.iter().flatten().all(|&c| c < a.corners.len()));
    let normals = a.corners.iter().map(|c| c.1);
    for normal in normals.chain(a.marks.iter().map(|m| m.1)) {
        let length = normal.iter().map(|n| n * n).sum::<f32>().sqrt();
        assert!((length - 1.0).abs() < 0.012, "{normal:?}");
    }
    for material in 0..5 {
        assert!(a.corners.iter().any(|c| c.2 == material), "{material}");
    }
}

#[test]
fn test_dui16_the_lines_of_the_unbuilt_head_are_level_and_closed() {
    let a = asset();
    let lines: Vec<_> = a.marks.chunk_by(|_, next| next.2 == 1).collect();
    assert!(lines.len() > 30, "{} lines", lines.len());
    for line in lines {
        assert_eq!(line[0].2, 0, "a line starts by itself");
        assert!(line.iter().all(|m| m.0[1] == line[0].0[1]), "one height");
        assert_eq!(
            line[0].0,
            line[line.len() - 1].0,
            "it comes back to its start"
        );
    }
}

#[test]
fn test_dui16_every_part_of_the_head_is_closed_and_faces_out() {
    let a = asset();
    let mut edges: HashMap<[usize; 2], Vec<bool>> = HashMap::new();
    let mut volume = 0.0;
    for face in &a.faces {
        let p = face.map(|c| a.corners[c].0);
        for (from, to) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
            let key = [from.min(to), from.max(to)];
            edges.entry(key).or_default().push(from < to);
        }
        let [u, v, w] = p.map(|p| a.points[p]);
        volume += u[0] * (v[1] * w[2] - v[2] * w[1])
            + u[1] * (v[2] * w[0] - v[0] * w[2])
            + u[2] * (v[0] * w[1] - v[1] * w[0]);
    }
    let open = edges.values().filter(|e| e.len() != 2 || e[0] == e[1]);
    assert_eq!(
        open.count(),
        0,
        "each edge joins two triangles that turn the same way"
    );
    assert!(
        volume > 0.0,
        "triangles turn counter-clockwise seen from outside"
    );
}

#[test]
fn test_dui17_the_light_table_is_opaque_and_small_and_starts_with_white() {
    let table = light_table();
    assert_eq!(table.len(), LIGHT_SIZE[0] * LIGHT_SIZE[1]);
    assert!(LIGHT_SIZE[0] <= 512 && LIGHT_SIZE[1] <= 128);
    assert!(table.iter().all(|t| t[3] == 255));
    assert_eq!(
        table[0], [255; 4],
        "a corner without a texture keeps its colour"
    );
}

/// Colours at some places, read in the captures of the approved prototype where the picture is smooth.
type Tones = [(usize, usize, [i32; 3])];

fn assert_tones(canvas: &Canvas, tones: &Tones) {
    for &(x, y, want) in tones {
        let got = rgb(canvas, x, y);
        let far = got.iter().zip(want).map(|(g, w)| (g - w).abs()).max();
        assert!(far <= Some(6), "{x},{y}: {got:?} for {want:?}");
    }
}

#[test]
fn test_dui17_the_tones_are_those_of_the_approved_pictures() {
    let pictures: [(Pose, &Tones); 4] = [
        (
            pose(0.0, 0.0, 0.0),
            &[
                (319, 66, [47, 118, 255]),
                (367, 111, [28, 85, 210]),
                (388, 255, [253, 223, 255]),
                (377, 193, [255, 234, 255]),
                (297, 270, [243, 224, 255]),
                (493, 358, [226, 152, 207]),
                (367, 398, [223, 157, 215]),
                (352, 306, [243, 179, 228]),
                (411, 318, [198, 171, 204]),
                (531, 333, [196, 138, 192]),
                (478, 259, [4, 20, 73]),
                (306, 193, [4, 23, 83]),
            ],
        ),
        (
            pose(45.0, 0.0, 0.0),
            &[
                (322, 282, [5, 50, 165]),
                (312, 212, [10, 63, 191]),
                (456, 236, [248, 218, 249]),
                (358, 247, [255, 226, 255]),
                (552, 329, [233, 155, 206]),
                (574, 269, [246, 167, 216]),
                (514, 405, [154, 113, 166]),
                (520, 251, [5, 21, 73]),
            ],
        ),
        (
            pose(15.0, -8.0, 10.0),
            &[
                (609, 176, [13, 50, 143]),
                (521, 117, [20, 47, 127]),
                (334, 194, [12, 67, 198]),
                (446, 204, [255, 237, 255]),
                (466, 379, [223, 166, 217]),
                (521, 389, [160, 116, 168]),
                (548, 259, [4, 18, 67]),
            ],
        ),
        (
            pose(-25.0, 0.0, 0.0),
            &[
                (390, 78, [65, 136, 255]),
                (497, 167, [14, 64, 179]),
                (331, 198, [255, 226, 255]),
                (500, 279, [243, 161, 215]),
                (431, 414, [142, 105, 157]),
                (420, 306, [236, 174, 223]),
                (294, 258, [5, 23, 79]),
            ],
        ),
    ];
    for (at, tones) in pictures {
        let canvas = picture(posed(at).draw(&VIEW), 1.0);
        canvas.save(&format!(
            "tones_{:.0}_{:.0}_{:.0}",
            at.yaw, at.pitch, at.roll
        ));
        assert_tones(&canvas, tones);
    }
}

#[test]
fn test_dui18_the_head_follows_at_the_same_pace_at_any_frame_rate() {
    let after = |frames: u16| {
        let mut a = Avatar::new();
        a.aim(Some(pose(30.0, -12.0, 8.0)));
        for _ in 0..frames {
            assert!(a.step(0.1 / f32::from(frames), false));
        }
        a.pose()
    };
    let (slow, fast) = (after(1), after(20));
    // 1 - exp(-16 x 0.1 s)
    assert!((slow.yaw / 30.0 - 0.798).abs() < 0.001, "{slow:?}");
    for (s, f) in [
        (slow.yaw, fast.yaw),
        (slow.pitch, fast.pitch),
        (slow.roll, fast.roll),
    ] {
        assert!((s - f).abs() < 0.01, "{slow:?} {fast:?}");
    }
}

#[test]
fn test_dui18_with_nobody_there_the_head_returns_gently_to_the_front() {
    let mut a = posed(pose(40.0, 20.0, -10.0));
    let mut followed = posed(pose(40.0, 20.0, -10.0));
    a.aim(None);
    followed.aim(Some(pose(0.0, 0.0, 0.0)));
    a.step(0.1, false);
    followed.step(0.1, false);
    assert!(a.pose().yaw < 40.0 && a.pose().yaw > followed.pose().yaw + 5.0);
    for _ in 0..200 {
        a.step(0.016, false);
    }
    assert_eq!(a.pose(), pose(0.0, 0.0, 0.0));
}

#[test]
fn test_dui18_reduced_motion_shows_the_pose_at_once_and_keeps_the_eyes_open() {
    let mut a = Avatar::new();
    // It may be turned on in the middle of a blink.
    assert!((0..1_000).any(|_| a.step(0.01, false)), "no blink in 10 s");
    a.step(0.05, false);
    for k in 0..1_000_u16 {
        let to = pose(f32::from(k % 50), 3.0, -4.0);
        a.aim(Some(to));
        assert!(!a.step(0.05, true), "nothing is left to move");
        assert_eq!(a.pose(), to);
    }
    let mut fresh = posed(a.pose());
    let (open, still) = (fresh.draw(&VIEW), a.draw(&VIEW));
    assert!(open.vertices == still.vertices && open.indices == still.indices);
}

#[test]
fn test_dui18_the_head_never_turns_further_than_it_can_be_drawn() {
    let far = posed(pose(170.0, -90.0, 90.0)).pose();
    assert_eq!(far, pose(60.0, -45.0, 45.0));
    let far = posed(pose(f32::NEG_INFINITY, f32::NAN, -1e30)).pose();
    assert_eq!(far, pose(-60.0, 0.0, -45.0));
}

#[test]
fn test_dui18_the_eyes_blink_on_an_uneven_rhythm() {
    let mut a = Avatar::new();
    let (mut starts, mut last) = (Vec::new(), false);
    for frame in 0..4_000_u16 {
        let moves = a.step(0.01, false);
        if moves && !last {
            starts.push(f32::from(frame) / 100.0);
        }
        last = moves;
    }
    assert!((8..=16).contains(&starts.len()), "{starts:?}");
    let gaps: Vec<f32> = starts.windows(2).map(|w| w[1] - w[0]).collect();
    let (least, most) = gaps
        .iter()
        .fold((9.0_f32, 0.0_f32), |(l, m), &g| (l.min(g), m.max(g)));
    assert!(most - least > 1.0, "{gaps:?}");

    // Dark pixels of one eye, inside the rim of the glasses.
    let eye = |a: &mut Avatar| {
        let canvas = picture(a.draw(&VIEW), 1.0);
        let window = (228..284).flat_map(|y| (350..396).map(move |x| (x, y)));
        window.filter(|&(x, y)| rgb(&canvas, x, y)[0] < 90).count()
    };
    let mut a = Avatar::new();
    let open = eye(&mut a);
    a.step(starts[0], false);
    a.step(0.095, false);
    let shut = eye(&mut a);
    assert!(open > 700 && shut * 4 < open, "open {open}, shut {shut}");
}

#[test]
fn test_dui18_any_number_gives_finite_corners() {
    let odd = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        0.0,
        1e-30,
        3e38,
        1.0,
    ];
    let mut a = Avatar::new();
    for (k, &x) in odd.iter().cycle().take(64).enumerate() {
        let y = odd[k / 8];
        a.aim(Some(pose(x, y, x)));
        a.step(y, k % 2 == 0);
        for view in [
            View {
                x,
                y,
                scale: 190.0,
                pixel: 1.0,
                built: x,
            },
            View {
                x: 9.0,
                y: 9.0,
                scale: x,
                pixel: y,
                built: 1.0,
            },
            View {
                x,
                y: x,
                scale: y,
                pixel: x,
                built: 0.5,
            },
        ] {
            let mesh = a.draw(&view);
            assert!(mesh
                .vertices
                .iter()
                .all(|v| [v.x, v.y, v.u, v.v].iter().all(|n| n.is_finite())));
            assert!(mesh
                .indices
                .iter()
                .all(|&i| (i as usize) < mesh.vertices.len()));
        }
        let p = a.pose();
        assert!(p.yaw.abs() <= 60.0 && p.pitch.abs() <= 45.0 && p.roll.abs() <= 45.0);
    }
}

#[test]
fn test_dui19_the_outline_is_smooth_without_multisampling() {
    for at in [
        pose(0.0, 0.0, 0.0),
        pose(32.0, 10.0, -9.0),
        pose(-55.0, -30.0, 20.0),
    ] {
        let canvas = cover(posed(at).draw(&VIEW));
        let (mut hard, mut soft) = (0, 0);
        for y in 1..TILE[1] {
            for x in 1..TILE[0] {
                let here = canvas.at(x, y)[0];
                soft += usize::from((0.02..0.98).contains(&here));
                for beside in [canvas.at(x - 1, y)[0], canvas.at(x, y - 1)[0]] {
                    hard += usize::from(here.min(beside) < 0.02 && here.max(beside) > 0.98);
                }
            }
        }
        assert!(
            soft > 1_000 && hard * 50 < soft,
            "{at:?}: {hard} hard steps, {soft} soft pixels"
        );
    }
}

#[test]
fn test_dui19_no_gap_opens_where_a_fold_of_the_hair_ends() {
    for at in [
        pose(45.0, 0.0, 0.0),
        pose(20.0, -6.0, 5.0),
        pose(-38.0, 14.0, 0.0),
    ] {
        let canvas = cover(posed(at).draw(&VIEW));
        let whole = |x: usize, y: usize| canvas.at(x, y)[0] > 0.98;
        // Rows of the hair, where the back never shows through the head.
        let gaps: Vec<_> = (60..190)
            .flat_map(|y| (250..600).map(move |x| (x, y)))
            .filter(|&(x, y)| !whole(x, y) && whole(x - 4, y) && whole(x + 4, y))
            .filter(|&(x, y)| whole(x, y - 4) && whole(x, y + 4))
            .collect();
        assert!(gaps.is_empty(), "{at:?}: {gaps:?}");
    }
}

#[test]
fn test_dui19_the_far_half_of_the_ring_passes_behind_the_head() {
    let canvas = picture(posed(pose(0.0, 0.0, 0.0)).draw(&VIEW), 1.0);
    // The ring leans by 0.30 rad round the point 0.80 under the middle of the head.
    let ring = |angle: f32| {
        let (reach, side) = (1.12 * angle.cos(), 1.12 * angle.sin());
        on_screen(side, -0.80 - reach * 0.2955, reach * 0.9553)
    };
    let [x, y] = ring(2.8);
    let behind = rgb(&canvas, x, y);
    assert!(
        behind[0] > 190 && behind[0] > behind[1] + 15,
        "skin, not ring: {behind:?}"
    );
    let [x, y] = ring(2.2);
    let beside = rgb(&canvas, x, y);
    assert!(
        beside[0] < 160 && beside[2] > 200,
        "the ring beside the head: {beside:?}"
    );
}

#[test]
fn test_dui19_the_instrument_shows_the_angles_that_are_drawn() {
    let mut a = posed(pose(40.0, -30.0, 24.0));
    let canvas = picture(a.draw(&VIEW), 1.0);
    canvas.save("instrument");
    let near = |degrees: f32| {
        let (reach, side) = (
            1.12 * degrees.to_radians().cos(),
            1.12 * degrees.to_radians().sin(),
        );
        on_screen(side, -0.80 - reach * 0.2955, reach * 0.9553)
    };
    let right = |degrees: f32| {
        let a = degrees.to_radians();
        on_screen(1.30 * a.cos(), -1.30 * a.sin(), 0.0)
    };
    let above = |degrees: f32| {
        let a = degrees.to_radians();
        on_screen(1.22 * a.sin(), 1.22 * a.cos(), 0.0)
    };
    for (what, [x, y], blue) in [
        ("yaw, between zero and the angle", near(20.0), true),
        ("yaw, the angle", near(40.0), true),
        ("yaw, further", near(55.0), false),
        ("yaw, other side", near(-20.0), false),
        ("pitch, between zero and the angle", right(-15.0), true),
        ("pitch, further", right(-39.0), false),
        ("pitch, other side", right(20.0), false),
        ("roll, other side", above(-30.0), false),
    ] {
        let [r, g, b] = rgb(&canvas, x, y);
        assert_eq!(r < 30 && g < 100 && b > 150, blue, "{what}: {r} {g} {b}");
    }
}

#[test]
fn test_dui19_the_head_is_built_from_the_chin_up() {
    let mut a = posed(pose(0.0, 0.0, 0.0));
    // Runs of covered pixels down the middle of the face, away from the instrument.
    let mut runs = |built: f32| {
        let canvas = cover(a.draw(&View { built, ..VIEW }));
        canvas.save(&format!("built_{:.0}", built * 100.0));
        let column: Vec<bool> = (40..425).map(|y| canvas.at(440, y)[0] > 0.5).collect();
        let starts = column.windows(2).filter(|w| w[0] != w[1]).count();
        (column.iter().filter(|c| **c).count(), starts, column)
    };
    let (whole, _, _) = runs(1.0);
    let (none, lines, _) = runs(0.0);
    assert!(
        whole >= 378,
        "rows 45 to 424 in the approved picture: {whole}"
    );
    assert!(
        none * 3 < whole && lines > 50,
        "only lines: {none} covered, {lines} changes"
    );
    let (_, _, half) = runs(0.5);
    // The level stands at mix(-1.12, 1.22, 0.5) = 0.05, 9.5 pixels over the middle.
    assert!(half[230..].iter().all(|&c| c), "whole under the level");
    assert!(
        half[..190].windows(2).filter(|w| w[0] != w[1]).count() > 20,
        "lines over it"
    );
}

#[test]
fn test_dui19_the_level_is_a_thin_bright_band() {
    let mut a = posed(pose(-27.0, 2.0, 0.0));
    let canvas = picture(
        a.draw(&View {
            built: 0.34,
            ..VIEW
        }),
        1.0,
    );
    assert_tones(
        &canvas,
        &[
            (300, 338, [255, 255, 255]),
            (300, 346, [255, 223, 255]),
            (300, 354, [231, 197, 243]),
            (300, 370, [217, 177, 226]),
        ],
    );
}
