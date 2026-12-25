//! Contract of the cascade at rest (matrix DUI2 geometry, DUI3 light). The colours were read on the
//! pictures of the approved prototype, 5 x 5 pixels each.

#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "test code works on small, checked sizes"
)]

mod common;

use common::Canvas;
use soos_scene::{Bands, Fit, Mesh, FRAME};

const WHOLE: Fit = Fit {
    scale: 1.0,
    x: 0.0,
    y: 0.0,
};
const ODD: [f32; 6] = [
    f32::NAN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    -7.0,
    0.0,
    f32::MAX,
];

/// Colour of one pixel of the design frame, 0 to 255, painted the way egui does.
fn seen(bands: &mut Bands, x: f32, y: f32) -> [f32; 3] {
    bands.place(
        Fit {
            scale: 1.0,
            x: -x,
            y: -y,
        },
        1.0,
    );
    let mut pixel = Canvas::new(1, 1, [0.0; 3]);
    pixel.paint(bands.mesh(), 1.0, None);
    let [r, g, b, _] = pixel.at(0, 0);
    [r, g, b].map(|k| k * 255.0)
}

fn finite(mesh: &Mesh) -> bool {
    mesh.vertices
        .iter()
        .all(|v| [v.x, v.y, v.u, v.v].iter().all(|k| k.is_finite()))
}

fn colors(bands: &mut Bands, t: f64) -> Vec<[u8; 4]> {
    bands.rest(t);
    bands.mesh().vertices.iter().map(|v| v.color).collect()
}

/// Largest change of a colour between two pictures of the same mesh.
fn step(a: &[[u8; 4]], b: &[[u8; 4]]) -> u8 {
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

#[test]
fn test_dui2_the_frame_fills_any_window_without_distortion() {
    for [w, h] in [
        [2559.0, 1449.0],
        [1920.0, 1080.0],
        [800.0, 1300.0],
        [3440.0, 600.0],
    ] {
        let fit = Fit::cover(w, h);
        let (a, b) = (fit.to_window([0.0, 0.0]), fit.to_window(FRAME));
        assert!(a[0] <= 0.01 && a[1] <= 0.01 && b[0] >= w - 0.01 && b[1] >= h - 0.01);
        assert!(a[0].abs().min(a[1].abs()) < 0.01, "one side fits exactly");
        assert!(
            (a[0] + b[0] - w).abs() < 0.01 && (a[1] + b[1] - h).abs() < 0.01,
            "centred"
        );
        let ratio = (b[0] - a[0]) / (b[1] - a[1]);
        assert!((ratio - FRAME[0] / FRAME[1]).abs() < 1e-4);
        let there = fit.to_frame(fit.to_window([700.0, 300.0]));
        assert!((there[0] - 700.0).abs() < 0.01 && (there[1] - 300.0).abs() < 0.01);
    }
}

#[test]
fn test_dui2_sizes_and_places_accept_any_number() {
    let mut bands = Bands::new();
    for a in ODD {
        for b in ODD {
            let fit = Fit::cover(a, b);
            for fit in [
                fit,
                Fit {
                    scale: a,
                    x: b,
                    y: a,
                },
            ] {
                for p in [fit.to_window([a, b]), fit.to_frame([b, a])] {
                    assert!(p[0].is_finite() && p[1].is_finite(), "{fit:?}");
                }
                bands.place(fit, b);
                assert!(finite(bands.mesh()), "{fit:?} {b}");
            }
        }
    }
}

#[test]
fn test_dui2_the_mesh_is_whole_and_within_its_budget() {
    let mut bands = Bands::new();
    bands.place(WHOLE, 1.0);
    let mesh = bands.mesh();
    assert!(mesh.vertices.len() < 12_000, "{}", mesh.vertices.len());
    assert!(mesh.indices.len().is_multiple_of(3));
    let last = mesh.vertices.len() as u32;
    assert!(mesh.indices.iter().all(|&i| i < last));

    // Painted on pure green, no pixel of the window keeps any of it: no hole, not even on the border.
    let mut small = Canvas::new(320, 181, [0.0, 1.0, 0.0]);
    bands.place(Fit::cover(320.0, 181.0), 1.0);
    small.paint(bands.mesh(), 1.0, None);
    assert!(small.pixels.iter().all(|p| p[2] > 0.7));

    // The sky, which comes first, would hide a hole in the bands. Without it, every column is glass from
    // the outermost edge down to the last row.
    let mut cascade = bands.mesh().clone();
    cascade.indices.drain(..6);
    let mut small = Canvas::new(320, 181, [0.0, 1.0, 0.0]);
    small.paint(&cascade, 1.0, None);
    let beside = [0, 319].map(|x| small.at(x, 160)[2]);
    assert_eq!(beside, [0.0; 2], "no sky is left");
    for x in 0..320 {
        let glass = (0..181).map(|y| small.at(x, y)[2] > 0.7);
        let below: Vec<_> = glass.skip_while(|glass| !glass).collect();
        assert!(!below.is_empty() && below.iter().all(|&glass| glass), "{x}");
    }
}

#[test]
fn test_dui2_outer_edges_fade_over_one_physical_pixel() {
    let mut bands = Bands::new();
    for (scale, pixel) in [(1.0, 1.0), (0.5, 1.0), (0.75, 0.5)] {
        bands.place(Fit { scale, ..WHOLE }, pixel);
        let corners = &bands.mesh().vertices;
        assert!(corners.iter().all(|v| matches!(v.color[3], 0 | 255)));
        let clear = corners.iter().enumerate().filter(|(_, v)| v.color[3] == 0);
        let mut edges = Vec::new();
        for (k, v) in clear {
            assert_eq!(v.color, [0; 4], "premultiplied");
            // The opaque side of the strip is the corner before or after.
            let wide = [k - 1, k + 1]
                .iter()
                .filter_map(|&n| corners.get(n).filter(|n| n.color[3] == 255))
                .map(|n| (n.x - v.x).hypot(n.y - v.y))
                .fold(f32::MAX, f32::min);
            assert!((wide - pixel).abs() < 0.01, "{wide} at {pixel}");
            if v.y == 0.0 {
                edges.push(v.x / scale);
            }
        }
        // At the top: six bands on the left, both sides of the middle one, six bands on the right.
        edges.sort_by(f32::total_cmp);
        let left = [680.0, 780.0, 880.0, 980.0, 1080.0, 1180.0, 1180.0];
        let right = [1380.0, 1380.0, 1480.0, 1580.0, 1680.0, 1780.0, 1880.0];
        assert_eq!(edges.len(), 14);
        for (edge, place) in edges.into_iter().zip(left.into_iter().chain(right)) {
            assert!((edge - place).abs() < 1.1, "{edge} for {place}");
        }
    }
}

#[test]
fn test_dui2_corners_sit_on_the_bend_of_every_gradient() {
    let mut bands = Bands::new();
    bands.place(WHOLE, 1.0);
    // The gradient of a band bends at 67 % of the height of that band, not of the window.
    for tall in [1449.0, 1549.0, 1649.0, 1749.0, 1849.0, 1949.0, 2050.0_f32] {
        let on = |x: std::ops::Range<f32>| {
            let on = |v: &&soos_scene::Vertex| (v.y - 0.67 * tall).abs() < 0.02 && x.contains(&v.x);
            bands.mesh().vertices.iter().filter(on).count()
        };
        if tall == 2050.0 {
            assert!(on(1179.0..1381.0) >= 2);
        } else {
            assert!(on(0.0..1280.0) >= 5 && on(1280.0..2560.0) >= 5, "{tall}");
        }
    }
}

type Seen = (f32, f32, [[u8; 3]; 4]);
/// Place in the design frame, colour at 0, 3, 7.5 and 12 seconds.
#[rustfmt::skip]
const APPROVED: [Seen; 29] = [
    // Sky.
    ( 200.0,  200.0, [[197, 143, 215], [197, 143, 215], [197, 143, 215], [197, 143, 215]]),
    (2400.0,  900.0, [[87, 103, 199], [87, 103, 199], [87, 103, 199], [87, 103, 199]]),
    ( 120.0, 1300.0, [[24, 80, 190], [24, 80, 190], [24, 80, 190], [24, 80, 190]]),
    // Middle band.
    (1200.0,  100.0, [[62, 111, 210], [37, 88, 194], [29, 81, 190], [28, 81, 190]]),
    (1300.0,  700.0, [[117, 116, 204], [145, 146, 221], [105, 102, 197], [152, 155, 225]]),
    (1360.0, 1300.0, [[195, 136, 211], [203, 151, 217], [216, 166, 224], [195, 136, 211]]),
    // Outermost band, then inwards, on both sides.
    ( 700.0,  143.0, [[73, 107, 205], [47, 82, 188], [90, 123, 216], [50, 85, 190]]),
    (1824.0,  565.0, [[153, 149, 223], [124, 113, 202], [129, 120, 206], [134, 125, 209]]),
    ( 493.0, 1085.0, [[194, 155, 219], [221, 202, 242], [194, 155, 219], [215, 187, 234]]),
    (2346.0, 1356.0, [[202, 198, 238], [196, 192, 235], [202, 198, 238], [203, 198, 238]]),
    ( 833.0,  396.0, [[103, 116, 207], [84, 96, 194], [117, 131, 216], [86, 97, 195]]),
    (1906.0, 1061.0, [[214, 159, 222], [224, 186, 235], [209, 156, 220], [227, 187, 235]]),
    ( 431.0, 1393.0, [[200, 187, 233], [224, 212, 243], [199, 187, 233], [216, 204, 240]]),
    (1591.0,  206.0, [[52, 83, 188], [62, 92, 194], [75, 106, 203], [52, 83, 189]]),
    ( 811.0,  946.0, [[213, 201, 244], [182, 137, 212], [189, 150, 219], [192, 160, 224]]),
    (1871.0, 1333.0, [[206, 176, 228], [226, 202, 239], [201, 172, 226], [228, 202, 239]]),
    (1006.0,  563.0, [[101, 102, 196], [117, 120, 207], [130, 134, 215], [100, 101, 196]]),
    (1612.0, 1129.0, [[216, 181, 232], [185, 132, 209], [198, 149, 217], [194, 149, 217]]),
    (1097.0,  350.0, [[83, 109, 203], [93, 119, 210], [66, 92, 194], [98, 124, 213]]),
    (1531.0, 1189.0, [[208, 160, 222], [189, 134, 210], [215, 170, 227], [191, 138, 211]]),
    (1135.0, 1056.0, [[168, 126, 207], [180, 146, 216], [193, 161, 224], [168, 126, 206]]),
    (1450.0, 1249.0, [[200, 144, 214], [200, 147, 216], [225, 181, 231], [194, 135, 210]]),
    // Last rows of the window: the bands go on to its border.
    ( 300.0, 1446.0, [[208, 201, 239], [217, 210, 242], [206, 199, 238], [216, 209, 242]]),
    (1280.0, 1446.0, [[209, 151, 217], [216, 165, 223], [235, 188, 232], [207, 148, 216]]),
    (1660.0, 1446.0, [[242, 218, 244], [205, 166, 224], [213, 176, 228], [217, 183, 231]]),
    // Six pixels inside an outer edge, where some light always stays (3 x 3 pixels).
    ( 686.0,  143.0, [[85, 118, 212], [58, 92, 194], [103, 134, 223], [61, 95, 196]]),
    (1674.0,  100.0, [[35, 83, 191], [44, 92, 197], [77, 119, 214], [36, 84, 192]]),
    ( 605.0, 1133.0, [[214, 168, 225], [231, 213, 246], [211, 165, 224], [231, 204, 242]]),
    (1554.0, 1065.0, [[194, 156, 221], [187, 146, 216], [214, 190, 237], [184, 141, 213]]),
];

#[test]
fn test_dui3_the_cascade_at_rest_has_the_approved_colours() {
    let mut bands = Bands::new();
    for (k, t) in [0.0, 3.0, 7.5, 12.0].into_iter().enumerate() {
        bands.rest(t);
        for (x, y, approved) in APPROVED {
            let got = seen(&mut bands, x, y);
            for (got, want) in got.into_iter().zip(approved[k]) {
                assert!(
                    (got - f32::from(want)).abs() <= 3.0,
                    "{got} for {want} at {x} {y}, {t} s"
                );
            }
        }
    }
}

#[test]
fn test_dui3_the_light_is_as_smooth_after_days_as_at_the_start() {
    let mut bands = Bands::new();
    // Both waves are back at the same place every 1000 seconds.
    for t in [0.0, 3.7, 512.2] {
        let first = colors(&mut bands, t);
        assert!(step(&first, &colors(&mut bands, t + 1000.0)) <= 1);
        assert!(step(&first, &colors(&mut bands, t + 1e6)) <= 1);
        assert!(
            step(&first, &colors(&mut bands, t + 4.0)) > 20,
            "the light moves"
        );
    }
    for start in [0.0, 1e6] {
        let mut last = colors(&mut bands, start);
        for frame in 1..200 {
            let now = colors(&mut bands, start + f64::from(frame) / 20.0);
            assert!(step(&last, &now) <= 4, "a jump at {start} s, frame {frame}");
            last = now;
        }
    }
}

#[test]
fn test_dui3_the_light_accepts_any_time() {
    let mut bands = Bands::new();
    for t in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
        -3.0,
    ] {
        let now = colors(&mut bands, t);
        assert!(finite(bands.mesh()));
        // Whatever the time, the light only adds a little to the colours of the glass.
        assert!(now.iter().all(|c| c[3] == 0 || c[2] > 150), "{t}");
    }
    // A time that is not one is the moment 0.
    assert_eq!(colors(&mut bands, f64::NAN), colors(&mut bands, 0.0));
}

#[test]
fn test_dui3_a_frame_at_rest_allocates_nothing() {
    let mut bands = Bands::new();
    let memory = |b: &Bands| {
        let m = b.mesh();
        (
            m.vertices.as_ptr(),
            m.vertices.capacity(),
            m.indices.as_ptr(),
            m.indices.capacity(),
        )
    };
    let first = memory(&bands);
    for frame in 0..200_u16 {
        bands.place(Fit::cover(900.0 + f32::from(frame), 700.0), 0.5);
        bands.rest(f64::from(frame) * 1.7);
        assert_eq!(memory(&bands), first);
    }
}
