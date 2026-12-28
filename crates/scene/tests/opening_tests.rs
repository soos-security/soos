//! Contract of the opening (matrix DUI6 picture, DUI7 end, DUI8 arrival of the tiles and of the bar, DUI9
//! any number and size of the mesh). The colours were read on the pictures of the approved prototype,
//! 5 x 5 pixels each unless it is said, and the arrivals come from its formulas.

#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "test code works on small, checked sizes"
)]

mod common;

use common::Canvas;
use soos_scene::{
    bar, status_line, tile, tile_light, Arrival, Bands, Fit, Mesh, Opening, Vertex, BAR_AT_S,
    GLASS_PALE, OPENING_END_S, OPENING_START_S, STATUS_AT_S,
};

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
fn seen(opening: &mut Opening, at: f32, t: f64, [x, y]: [f32; 2]) -> [f32; 3] {
    opening.place(
        Fit {
            scale: 1.0,
            x: -x,
            y: -y,
        },
        1.0,
    );
    opening.light(at, t);
    let mut pixel = Canvas::new(1, 1, [0.0; 3]);
    pixel.paint(opening.mesh(), 1.0, None);
    let [r, g, b, _] = pixel.at(0, 0);
    [r, g, b].map(|k| k * 255.0)
}

fn finite(mesh: &Mesh) -> bool {
    mesh.vertices
        .iter()
        .all(|v| [v.x, v.y, v.u, v.v].iter().all(|k| k.is_finite()))
}

/// Largest difference between two colours.
fn step(a: &[u8; 4], b: &[u8; 4]) -> u8 {
    a.iter()
        .zip(b)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0)
}

/// The prototype was photographed with its light 20 seconds ahead of the clock of the start-up.
fn check(opening: &mut Opening, at: f32, places: &[(f32, f32, [u8; 3])], tolerance: f32) {
    for &(x, y, approved) in places {
        let got = seen(opening, at, f64::from(at) + 20.0, [x, y]);
        for (got, want) in got.into_iter().zip(approved) {
            let off = (got - f32::from(want)).abs();
            assert!(off <= tolerance, "{got} for {want} at {x} {y}, {at} s");
        }
    }
}

/// The bands on their way down. The star still hides this on the pictures of the prototype: the colours
/// were computed from its shaders.
#[rustfmt::skip]
const FALL: [(f32, f32, [u8; 3]); 8] = [
    (1263.0, 954.0, [10, 46, 135]), (1280.0, 500.0, [3, 26, 95]),
    (1144.0, 798.0, [19, 52, 144]), (1500.0, 430.0, [19, 45, 124]),
    (900.0, 330.0, [17, 44, 127]), (1807.0, 237.0, [19, 49, 136]),
    (742.0, 203.0, [24, 54, 141]), (636.0, 85.0, [21, 49, 132]),
];
/// Seen inside the star that opens the window: glass over the night, before any note.
#[rustfmt::skip]
const NIGHT: [(f32, f32, [u8; 3]); 8] = [
    (1280.0, 400.0, [2, 25, 95]), (1200.0, 900.0, [1, 32, 115]),
    (1090.0, 700.0, [2, 27, 101]), (980.0, 560.0, [2, 26, 97]),
    (900.0, 800.0, [2, 20, 86]), (1700.0, 520.0, [2, 26, 95]),
    (1530.0, 640.0, [1, 19, 82]), (1400.0, 900.0, [1, 32, 114]),
];
/// The pipes speak one after the other: some bands are lit, their neighbours still are not.
#[rustfmt::skip]
const PIPES: [(f32, f32, [u8; 3]); 8] = [
    (1280.0, 400.0, [101, 43, 176]), (1200.0, 900.0, [223, 128, 204]),
    (1090.0, 700.0, [13, 32, 132]), (980.0, 560.0, [66, 38, 164]),
    (900.0, 800.0, [11, 23, 110]), (1700.0, 520.0, [14, 31, 128]),
    (1530.0, 640.0, [65, 25, 140]), (1400.0, 900.0, [168, 86, 192]),
];
/// The light on the outer edges and in the folds, single pixels.
#[rustfmt::skip]
const EDGES: [(f32, f32, [u8; 3]); 8] = [
    (1163.0, 675.0, [255, 164, 239]), (1383.0, 445.0, [255, 166, 235]),
    (966.0, 556.0, [255, 137, 208]), (2100.0, 1130.0, [231, 120, 197]),
    (1181.0, 500.0, [255, 169, 248]), (1184.0, 500.0, [255, 145, 221]),
    (1379.0, 600.0, [255, 166, 241]), (1621.0, 742.0, [171, 76, 153]),
];
type Seen = (f32, f32, [[u8; 3]; 5]);
/// Place in the design frame, colour at 8, 8.35, 8.7, 9.1 and 9.6 seconds.
#[rustfmt::skip]
const SKY_TAKES_THE_NOTE: [Seen; 22] = [
    ( 200.0,  200.0, [[16, 32, 123], [19, 38, 140], [186, 90, 180], [229, 115, 189], [198, 142, 214]]),
    (2400.0,  900.0, [[16, 37, 135], [161, 70, 174], [242, 108, 178], [196, 99, 187], [90, 103, 199]]),
    ( 120.0, 1300.0, [[174, 77, 176], [246, 124, 178], [238, 100, 181], [178, 91, 185], [28, 80, 190]]),
    (1200.0,  100.0, [[97, 42, 175], [239, 108, 192], [226, 105, 194], [154, 110, 206], [80, 114, 213]]),
    (1300.0,  700.0, [[228, 119, 193], [230, 101, 183], [208, 90, 189], [150, 99, 199], [121, 122, 210]]),
    (1360.0, 1300.0, [[228, 119, 194], [230, 101, 182], [212, 92, 190], [164, 101, 200], [165, 125, 209]]),
    ( 700.0,  143.0, [[14, 32, 134], [19, 37, 154], [211, 110, 196], [164, 112, 203], [92, 110, 208]]),
    (1824.0,  565.0, [[11, 22, 110], [80, 27, 140], [191, 71, 152], [154, 93, 182], [143, 132, 213]]),
    ( 493.0, 1085.0, [[87, 44, 173], [245, 113, 185], [225, 102, 194], [182, 118, 208], [178, 151, 221]]),
    (2346.0, 1356.0, [[158, 80, 176], [215, 87, 165], [199, 82, 174], [163, 113, 197], [167, 170, 226]]),
    ( 833.0,  396.0, [[28, 28, 131], [220, 103, 166], [203, 84, 167], [152, 97, 190], [108, 111, 204]]),
    (1906.0, 1061.0, [[191, 104, 194], [232, 103, 187], [216, 96, 194], [184, 118, 209], [198, 165, 228]]),
    ( 431.0, 1393.0, [[225, 122, 177], [214, 86, 165], [198, 82, 174], [165, 114, 198], [175, 171, 227]]),
    (1591.0,  206.0, [[11, 21, 107], [61, 23, 133], [190, 74, 147], [123, 70, 166], [67, 82, 187]]),
    ( 811.0,  946.0, [[143, 64, 185], [240, 109, 188], [222, 101, 196], [182, 123, 212], [182, 161, 228]]),
    (1871.0, 1333.0, [[152, 63, 168], [208, 82, 166], [196, 80, 174], [167, 110, 196], [188, 171, 227]]),
    (1006.0,  563.0, [[222, 113, 187], [224, 96, 179], [209, 91, 185], [151, 96, 195], [104, 102, 200]]),
    (1612.0, 1129.0, [[198, 98, 161], [192, 67, 148], [180, 66, 158], [162, 96, 183], [177, 143, 214]]),
    (1097.0,  350.0, [[16, 35, 144], [251, 152, 202], [225, 103, 187], [144, 96, 197], [78, 96, 198]]),
    (1531.0, 1189.0, [[222, 128, 180], [212, 84, 165], [196, 79, 175], [166, 104, 194], [173, 140, 214]]),
    (1135.0, 1056.0, [[247, 139, 197], [232, 103, 187], [213, 94, 193], [162, 101, 201], [148, 119, 207]]),
    (1450.0, 1249.0, [[242, 149, 196], [228, 99, 180], [210, 91, 188], [168, 104, 201], [167, 127, 210]]),
];

#[test]
fn test_dui6_the_pipes_and_the_sky_have_the_approved_colours() {
    let mut opening = Opening::new();
    check(&mut opening, 7.0, &FALL, 3.0);
    check(&mut opening, 7.5, &NIGHT, 3.0);
    check(&mut opening, 7.8, &PIPES, 4.0);
    check(&mut opening, 8.2, &EDGES, 4.0);
    for (k, at) in [8.0, 8.35, 8.7, 9.1, 9.6].into_iter().enumerate() {
        let places = SKY_TAKES_THE_NOTE.map(|(x, y, approved)| (x, y, approved[k]));
        check(&mut opening, at, &places, 4.0);
    }
}

#[test]
fn test_dui6_the_bands_come_down_over_the_night() {
    let mut opening = Opening::new();
    opening.place(WHOLE, 1.0);
    // The sky comes first in the mesh, and it is all that shows at the start.
    let all = &opening.mesh().vertices;
    let sky = all.iter().filter(|v| v.color[3] == 255).count();
    let total = all.len();
    let mut cascade = |at: f32| -> Vec<(f32, u8)> {
        opening.light(at, 1.0);
        let corners = opening.mesh().vertices.iter().skip(sky);
        corners.map(|v| (v.y, v.color[3])).collect()
    };
    let mut before = cascade(OPENING_START_S);
    assert!(before.iter().all(|&(_, alpha)| alpha == 0), "only the sky");
    for at in [6.8, 7.0, 7.2, 7.4, 7.6] {
        let now = cascade(at);
        let mut pairs = now.iter().zip(&before);
        assert!(pairs.all(|(now, before)| now.1 >= before.1), "{at}");
        before = now;
    }
    let whole = before.iter().filter(|c| c.1 == 255).count();
    assert!(whole > (total - sky) * 9 / 10, "when the first pipe speaks");

    let halfway = cascade(7.0);
    let opacity = |rows: std::ops::Range<f32>| {
        let some = halfway.iter().filter(|c| rows.contains(&c.0));
        let (sum, n) = some.fold((0.0, 0.0), |(sum, n), c| (sum + f32::from(c.1), n + 1.0));
        sum / n
    };
    let (top, bottom) = (opacity(0.0..300.0), opacity(1150.0..1449.0));
    assert!(top > 100.0 && bottom < 20.0, "{top} {bottom}");
}

#[test]
fn test_dui7_the_opening_ends_on_the_cascade_at_rest() {
    let mut opening = Opening::new();
    let mut bands = Bands::new();
    let fit = Fit::cover(853.0, 483.0);
    opening.place(fit, 1.0);
    bands.place(fit, 1.0);
    for t in [0.0, 30.0, 1_000_044.4] {
        opening.light(OPENING_END_S, t);
        bands.rest(t);
        // The opening has every corner of the cascade at rest, in the same order, and more between them.
        let mut corners = opening.mesh().vertices.iter();
        for rest in bands.mesh().vertices.iter().filter(|v| v.color[3] == 255) {
            let near = |v: &&Vertex| (v.x - rest.x).hypot(v.y - rest.y) < 0.01 && v.color[3] == 255;
            let end = corners.find(near).map(|v| v.color);
            let steps = end.map(|end| step(&end, &rest.color));
            assert!(matches!(steps, Some(0 | 1)), "{end:?} for {rest:?}, {t} s");
        }
        // Painted, so that what lies between the corners counts too.
        let mut end = Canvas::new(853, 483, [0.0; 3]);
        end.paint(opening.mesh(), 1.0, None);
        let mut rest = Canvas::new(853, 483, [0.0; 3]);
        rest.paint(bands.mesh(), 1.0, None);
        for (k, (a, b)) in end.pixels.iter().zip(&rest.pixels).enumerate() {
            for (a, b) in a.iter().zip(b) {
                let off = (a - b).abs() * 255.0;
                assert!(off <= 1.5, "{off} at {} {}, {t} s", k % 853, k / 853);
            }
        }
    }
}

#[test]
fn test_dui8_tiles_rise_from_the_middle_outwards_and_text_follows_the_glass() {
    let close = |a: f32, b: f32| (a - b).abs() < 2e-3;
    // The camera tile and the narrow tiles on its right: glass, text, rise, scale of the prototype.
    for (centre, at, want) in [
        (910.4, 8.5, [0.0, 0.0, 50.0, 0.8982]),
        (910.4, 8.9, [0.6814, 0.0, 25.062, 0.946_25]),
        (910.4, 9.3, [1.0, 0.3333, 2.870, 0.993_54]),
        (2130.1, 8.9, [0.4450, 0.0, 33.261, 0.929_89]),
        (2130.1, 9.3, [1.0, 0.1682, 5.502, 0.987_68]),
        (2130.1, 9.6, [1.0, 0.7604, 0.312, 0.999_29]),
    ] {
        let Arrival {
            glass,
            text,
            rise,
            scale,
        } = tile(at, centre);
        for (got, want) in [glass, text, rise, scale].into_iter().zip(want) {
            assert!(close(got, want), "{got} for {want}, {centre} at {at}");
        }
    }
    for centre in [100.0, 910.4, 1280.0, 2130.1, 2559.0] {
        let mut last = tile(OPENING_START_S, centre);
        assert_eq!((last.glass, last.text), (0.0, 0.0));
        for k in 0..=350_u16 {
            let now = tile(OPENING_START_S + f32::from(k) / 100.0, centre);
            assert!(now.text <= now.glass, "no text without its glass");
            assert!(now.glass >= last.glass && now.text >= last.text);
            assert!(now.rise <= last.rise && now.scale >= last.scale);
            last = now;
        }
        let there = tile(OPENING_END_S, centre);
        let still = Arrival {
            glass: 1.0,
            text: 1.0,
            rise: 0.0,
            scale: 1.0,
        };
        assert_eq!(there, still);
    }
}

#[test]
fn test_dui8_the_fill_is_as_opaque_as_the_glass_and_turns_pale_with_its_content() {
    for glass in [0.0, 0.2, 0.5, 0.9, 1.0] {
        let fill = |text: f32| {
            let arrival = Arrival {
                glass,
                text,
                rise: 0.0,
                scale: 1.0,
            };
            let (picture, [.., over]) = arrival.layers();
            let over = f32::from(over) / 255.0;
            let behind = (1.0 - picture) * (1.0 - over);
            assert!((behind + glass - 1.0).abs() < 3e-3, "{glass} {text}");
            over
        };
        let [clear, half, pale] = [0.0, 0.5 * glass, glass].map(fill);
        assert!(clear <= half && half <= pale, "{glass}");
        assert!((pale - GLASS_PALE * glass).abs() < 3e-3, "{glass}");
    }
}

#[test]
fn test_dui8_the_light_on_the_tiles_comes_before_them_and_leaves_before_the_end() {
    for (at, light) in [
        (OPENING_START_S, 0.0),
        (8.3, 0.0),
        (8.7, 0.448),
        (8.8, 0.5),
        (9.0, 0.5),
        (9.3, 0.3418),
        (9.8, 0.0),
        (OPENING_END_S, 0.0),
    ] {
        assert!((tile_light(at) - light).abs() < 2e-3, "{at}");
    }
}

#[test]
fn test_dui8_the_bar_comes_from_above_and_the_status_line_is_drawn_last() {
    let close = |a: f32, b: f32| (a - b).abs() < 2e-3;
    for (at, glass, rise) in [
        (BAR_AT_S, 0.0, -120.0),
        (8.8, 0.3578, -87.189),
        (9.0, 0.9036, -40.017),
        (9.5, 1.0, -0.275),
        (OPENING_END_S, 1.0, 0.0),
    ] {
        let now = bar(at);
        assert!(
            close(now.glass, glass) && close(now.rise, rise),
            "{now:?} at {at}"
        );
        assert_eq!(
            (now.text, now.scale),
            (now.glass, 1.0),
            "the bar keeps its size"
        );
    }
    for (at, length) in [
        (STATUS_AT_S, 0.0),
        (9.6, 0.256),
        (9.65, 0.5),
        (9.8, 0.968),
        (9.9, 1.0),
    ] {
        assert!(close(status_line(at), length), "{at}");
    }
    assert_eq!(status_line(OPENING_START_S), 0.0);
    assert_eq!(status_line(OPENING_END_S), 1.0);
}

#[test]
fn test_dui9_the_opening_accepts_any_number() {
    let mut opening = Opening::new();
    for a in ODD {
        for b in ODD {
            opening.place(
                Fit {
                    scale: a,
                    x: b,
                    y: a,
                },
                b,
            );
            opening.light(b, f64::from(a) * 10.0);
            assert!(finite(opening.mesh()), "{a} {b}");
            for Arrival {
                glass,
                text,
                rise,
                scale,
            } in [tile(a, b), bar(a)]
            {
                assert!((0.0..=1.0).contains(&glass) && (0.0..=1.0).contains(&text));
                assert!((-120.0..=50.0).contains(&rise) && (0.8..=1.0).contains(&scale));
            }
            assert!((0.0..=1.0).contains(&status_line(a)));
        }
    }
    // Before the start and after the end, the first and the last picture stay.
    opening.place(WHOLE, 1.0);
    let mut show = |at: f32, t: f64| {
        opening.light(at, t);
        opening.mesh().vertices.clone()
    };
    for (at, same) in [
        (-3.0, OPENING_START_S),
        (f32::NAN, OPENING_START_S),
        (99.0, OPENING_END_S),
        (f32::INFINITY, OPENING_END_S),
    ] {
        assert_eq!(show(at, 5.0), show(same, 5.0), "{at}");
    }
    // A time that is not one is the moment 0.
    for t in [f64::NAN, f64::INFINITY] {
        assert_eq!(show(8.5, t), show(8.5, 0.0), "{t}");
    }
}

#[test]
fn test_dui9_the_fill_and_the_light_of_a_tile_accept_any_number() {
    for a in ODD {
        for b in ODD {
            let arrival = Arrival {
                glass: a,
                text: b,
                rise: b,
                scale: a,
            };
            let (picture, over) = arrival.layers();
            assert!((0.0..=1.0).contains(&picture), "{a} {b}");
            assert!((0.0..=0.5).contains(&tile_light(a)));
            for light in [a, 0.5] {
                let light = arrival.edge_light(light, [a, b], [b, a], b);
                for [red, green, blue, alpha] in [over, light] {
                    assert!(red.max(green).max(blue) <= alpha, "premultiplied, {a} {b}");
                }
            }
        }
    }
}

#[test]
fn test_dui9_the_flames_are_as_smooth_after_days_as_at_the_start() {
    let mut opening = Opening::new();
    let mut same = |s: f64, t: f64| {
        let [a, b] = [s, t].map(|t| {
            opening.light(8.7, t);
            opening.mesh().vertices.clone()
        });
        a.iter().zip(&b).all(|(a, b)| step(&a.color, &b.color) <= 1)
    };
    // The flames and the waves of light are all back at the same place after 1,024,000 seconds.
    for t in [0.0, 28.7, 512.2] {
        assert!(same(t, t + 1_024_000.0), "{t} s");
        assert!(!same(t, t + 0.2), "the flames move");
    }
    // And they get there without a jump.
    assert!(same(1_023_999.999_8, 1_024_000.000_2));
}

#[test]
fn test_dui9_the_mesh_is_whole_and_within_its_budget() {
    let opening = Opening::new();
    let mesh = opening.mesh();
    assert!(mesh.vertices.len() < 20_000, "{}", mesh.vertices.len());
    let last = mesh.vertices.len() as u32;
    assert!(mesh.indices.len().is_multiple_of(3));
    assert!(mesh.indices.iter().all(|&i| i < last));
}
