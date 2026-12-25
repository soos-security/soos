//! Contract of the glass of the tiles (matrix DUI4 picture, DUI5 bounds, DUI7 and DUI8 for the tiles that
//! arrive). The colours were read on the pictures of the approved prototype, where a tile shows its glass
//! and nothing else.

#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "test code works on small, checked sizes"
)]

mod common;

use common::{Canvas, Texture};
use soos_scene::{
    tile, tile_light, Bands, Fit, Glass, Mesh, Opening, Vertex, FRAME, GLASS_SIZE, OPENING_END_S,
};

const WHOLE: Fit = Fit {
    scale: 1.0,
    x: 0.0,
    y: 0.0,
};

/// Colour, 0 to 255, of a tile at one place of the design frame, painted the way egui does.
fn seen(glass: &Glass, fit: Fit, place: [f32; 2]) -> [f32; 3] {
    let at = fit.to_window(place);
    let corner = |dx: f32, dy: f32| {
        let [u, v] = Glass::uv(fit, [at[0] + dx, at[1] + dy]);
        let color = [255; 4];
        Vertex {
            x: 0.5 + dx,
            y: 0.5 + dy,
            u,
            v,
            color,
        }
    };
    let tile = Mesh {
        vertices: vec![corner(-2.0, -2.0), corner(6.0, -2.0), corner(-2.0, 6.0)],
        indices: vec![0, 1, 2],
    };
    let picture = Texture {
        size: GLASS_SIZE,
        pixels: glass.pixels(),
    };
    let mut pixel = Canvas::new(1, 1, [0.0; 3]);
    pixel.paint(&tile, 1.0, Some(&picture));
    let [r, g, b, _] = pixel.at(0, 0);
    [r, g, b].map(|k| k * 255.0)
}

type Seen = (f32, f32, [[u8; 3]; 4]);
/// Place in the design frame, colour at 0, 3, 7.5 and 12 seconds.
#[rustfmt::skip]
const APPROVED: [Seen; 17] = [
    // Left border of the camera tile, over the sky and the outermost band.
    (  80.0,  200.0, [[227, 216, 245], [227, 216, 245], [227, 216, 245], [227, 216, 245]]),
    (  80.0,  700.0, [[207, 209, 242], [207, 209, 242], [207, 209, 242], [207, 209, 242]]),
    (  80.0, 1300.0, [[198, 210, 243], [197, 209, 242], [199, 211, 243], [197, 210, 242]]),
    // Its top border: how far the blur spreads the edge of the cascade, which is at 680.
    ( 500.0,  130.0, [[230, 218, 246], [230, 218, 246], [230, 218, 246], [230, 218, 246]]),
    ( 560.0,  130.0, [[230, 218, 246], [230, 218, 246], [230, 218, 246], [230, 218, 246]]),
    ( 620.0,  130.0, [[225, 216, 245], [224, 216, 245], [226, 217, 245], [224, 216, 245]]),
    ( 680.0,  130.0, [[212, 212, 244], [209, 209, 242], [214, 214, 245], [209, 210, 242]]),
    ( 740.0,  130.0, [[197, 207, 242], [195, 204, 240], [202, 211, 245], [194, 203, 239]]),
    ( 800.0,  130.0, [[190, 203, 239], [191, 203, 240], [197, 209, 244], [187, 200, 238]]),
    ( 860.0,  130.0, [[188, 201, 239], [191, 204, 240], [196, 209, 244], [187, 201, 238]]),
    // Its bottom border, across the bands.
    ( 300.0, 1389.0, [[229, 230, 250], [230, 231, 251], [228, 230, 250], [230, 232, 251]]),
    ( 600.0, 1389.0, [[228, 225, 248], [235, 235, 252], [227, 225, 248], [234, 233, 251]]),
    (1200.0, 1389.0, [[228, 218, 245], [228, 219, 246], [234, 225, 248], [227, 216, 244]]),
    // Borders of the tiles on the right.
    (1786.0,  400.0, [[208, 214, 246], [200, 206, 240], [206, 212, 244], [202, 208, 242]]),
    (2479.0,  400.0, [[219, 214, 244], [219, 214, 244], [219, 214, 244], [219, 214, 244]]),
    (1786.0, 1000.0, [[229, 223, 248], [226, 217, 245], [226, 218, 245], [228, 220, 247]]),
    (2479.0, 1300.0, [[197, 210, 243], [197, 209, 242], [199, 211, 243], [197, 210, 242]]),
];

#[test]
fn test_dui4_tiles_have_the_approved_glass_in_any_window() {
    let mut bands = Bands::new();
    let mut glass = Glass::new(&bands);
    for (k, t) in [0.0, 3.0, 7.5, 12.0].into_iter().enumerate() {
        bands.rest(t);
        glass.update(&bands);
        for (x, y, approved) in APPROVED {
            for fit in [WHOLE, Fit::cover(1280.0, 800.0)] {
                let got = seen(&glass, fit, [x, y]);
                for (got, want) in got.into_iter().zip(approved[k]) {
                    assert!(
                        (got - f32::from(want)).abs() <= 2.0,
                        "{got} for {want} at {x} {y}, {t} s"
                    );
                }
            }
        }
    }
}

#[test]
fn test_dui4_the_picture_is_opaque_and_does_not_depend_on_the_window() {
    let mut bands = Bands::new();
    let mut first = Glass::new(&bands);
    first.update(&bands);
    assert_eq!(first.pixels().len(), GLASS_SIZE[0] * GLASS_SIZE[1]);
    assert!(first.pixels().iter().all(|p| p[3] == 255));

    bands.place(
        Fit {
            scale: 0.3,
            x: -900.0,
            y: 55.0,
        },
        2.0,
    );
    let mut moved = Glass::new(&bands);
    moved.update(&bands);
    assert_eq!(first.pixels(), moved.pixels());
}

#[test]
fn test_dui4_a_glass_shows_the_drawing_it_is_given_whichever_it_was_made_from() {
    let (mut opening, bands) = (Opening::new(), Bands::new());
    opening.light(8.9, 28.9);
    let show = |mut glass: Glass| {
        glass.follow(&opening);
        let first = glass.pixels().to_vec();
        glass.update(&bands);
        let then = glass.pixels().to_vec();
        glass.follow(&opening);
        assert!(glass.pixels() == first, "and back");
        (first, then)
    };
    assert!(show(Glass::new(&bands)) == show(Glass::of_opening(&opening)));
}

#[test]
fn test_dui4_places_in_the_picture_stay_inside_it() {
    assert_eq!(Glass::uv(WHOLE, [0.0, 0.0]), [0.0, 0.0]);
    assert_eq!(Glass::uv(WHOLE, [2559.0, 1449.0]), [1.0, 1.0]);
    assert_eq!(Glass::uv(WHOLE, [-50.0, 4000.0]), [0.0, 1.0]);
    let odd = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        0.0,
        -3.0,
        f32::MAX,
    ];
    for a in odd {
        for b in odd {
            let uv = Glass::uv(
                Fit {
                    scale: a,
                    x: b,
                    y: a,
                },
                [b, a],
            );
            assert!(uv.iter().all(|k| (0.0..=1.0).contains(k)), "{uv:?}");
        }
    }
}

#[test]
fn test_dui5_the_glass_stays_between_its_bounds_and_comes_close_to_them() {
    let (dark, bright) = Glass::bounds();
    let (mut low, mut high) = ([255; 3], [0; 3]);
    let mut bands = Bands::new();
    let mut glass = Glass::new(&bands);
    // The two waves of light come back together after 1000 seconds; steps of 7.3 mix their phases.
    for frame in 0..137_u8 {
        bands.rest(f64::from(frame) * 7.3);
        glass.update(&bands);
        for pixel in glass.pixels() {
            for k in 0..3 {
                low[k] = low[k].min(pixel[k]);
                high[k] = high[k].max(pixel[k]);
            }
        }
    }
    for k in 0..3 {
        assert!(
            dark[k] <= low[k] && high[k] <= bright[k],
            "{low:?} {high:?}"
        );
        // Loose bounds would forbid colours of text that are in fact readable.
        assert!(
            low[k] - dark[k] <= 3 && bright[k] - high[k] <= 3,
            "{low:?} {high:?}"
        );
    }
}

type Fill = (f32, f32, f32, [[u8; 3]; 3]);
/// Place in the design frame, centre of its tile, colour at 8.7, 8.9 and 9.1 seconds.
#[rustfmt::skip]
const ARRIVING: [Fill; 9] = [
    ( 200.0,  300.0,  910.4, [[234, 153, 195], [239, 124, 184], [226, 126, 195]]),
    ( 420.0, 1000.0,  910.4, [[241, 107, 180], [225, 108, 188], [201, 114, 195]]),
    (1300.0,  300.0,  910.4, [[214, 97, 189], [190, 107, 195], [166, 121, 206]]),
    (1500.0, 1100.0,  910.4, [[193, 78, 171], [184, 95, 185], [175, 116, 199]]),
    (1900.0,  300.0, 2130.1, [[204, 112, 185], [233, 119, 186], [207, 120, 198]]),
    (2300.0,  300.0, 2130.1, [[206, 104, 184], [238, 121, 182], [226, 121, 194]]),
    (2300.0,  750.0, 2130.1, [[244, 112, 176], [229, 108, 185], [208, 112, 193]]),
    (1900.0, 1250.0, 2130.1, [[173, 60, 151], [173, 86, 173], [175, 116, 197]]),
    (2350.0, 1000.0, 2130.1, [[241, 106, 179], [224, 105, 185], [197, 108, 192]]),
];

/// Lays a premultiplied colour over another one, 0 to 255.
fn lay(under: [f32; 3], over: [u8; 4]) -> [f32; 3] {
    let left = 1.0 - f32::from(over[3]) / 255.0;
    [0, 1, 2].map(|k| under[k] * left + f32::from(over[k]))
}

/// Colour, 0 to 255, of one pixel of a tile that arrives: the opening behind it, then its two layers. The
/// prototype was photographed with its light 20 seconds ahead of the clock of the start-up.
fn fill(
    opening: &mut Opening,
    glass: &mut Glass,
    at: f32,
    centre: f32,
    place: [f32; 2],
) -> [f32; 3] {
    let fit = Fit {
        scale: 1.0,
        x: -place[0],
        y: -place[1],
    };
    opening.place(fit, 1.0);
    opening.light(at, f64::from(at) + 20.0);
    glass.follow(opening);
    let mut pixel = Canvas::new(1, 1, [0.0; 3]);
    pixel.paint(opening.mesh(), 1.0, None);
    let behind = pixel.at(0, 0);
    let picture = seen(glass, WHOLE, place);
    let (shown, over) = tile(at, centre).layers();
    let through = [0, 1, 2].map(|k| behind[k] * 255.0 * (1.0 - shown) + picture[k] * shown);
    lay(through, over)
}

#[test]
fn test_dui8_a_tile_of_the_opening_has_the_approved_glass() {
    let mut opening = Opening::new();
    let mut glass = Glass::of_opening(&opening);
    for (k, at) in [8.7_f32, 8.9, 9.1].into_iter().enumerate() {
        for (x, y, centre, approved) in ARRIVING {
            let got = fill(&mut opening, &mut glass, at, centre, [x, y]);
            for (got, want) in got.into_iter().zip(approved[k]) {
                assert!(
                    (got - f32::from(want)).abs() <= 4.0,
                    "{got} for {want} at {x} {y}, {at} s"
                );
            }
        }
    }
}

/// Camera tile and lowest tile on its right, at rest: left, top, right and bottom.
const TILES: [[f32; 4]; 2] = [
    [71.4, 122.0, 1749.4, 1396.0],
    [1772.6, 884.1, 2487.6, 1396.0],
];
type Lit = (f32, usize, [f32; 2], [u8; 3]);
/// Seconds, tile, place in the design frame, colour of that pixel.
#[rustfmt::skip]
const LIT: [Lit; 11] = [
    // Lower edge of the camera tile: over the light, deeper inside, and far on its left.
    (8.7, 0, [1300.0, 1376.0], [215, 102, 194]),
    (8.9, 0, [1300.0, 1380.0], [204, 125, 206]),
    (8.9, 0, [1300.0, 1366.0], [197, 111, 200]),
    (8.9, 0, [ 900.0, 1380.0], [195, 110, 196]),
    (9.1, 0, [1300.0, 1387.0], [200, 152, 217]),
    (9.1, 0, [1300.0, 1380.0], [186, 129, 209]),
    (9.3, 0, [1300.0, 1389.0], [191, 157, 221]),
    // Left edge of the tile on the right.
    (9.1, 1, [1760.0, 1250.0], [186, 131, 204]),
    (9.3, 1, [1772.0, 1250.0], [188, 155, 217]),
    // Edges that look away from the light.
    (9.1, 0, [ 105.0,  900.0], [202, 112, 193]),
    (9.1, 1, [2300.0,  900.0], [202, 110, 192]),
];

#[test]
fn test_dui8_the_opening_lights_the_edges_of_the_tiles_that_face_it() {
    let mut opening = Opening::new();
    let mut glass = Glass::of_opening(&opening);
    for (at, k, place, approved) in LIT {
        let [left, top, right, bottom] = TILES[k];
        let centre = (left + right) / 2.0;
        let arrival = tile(at, centre);
        let x = |x: f32| (x - FRAME[0] / 2.0) * arrival.scale + FRAME[0] / 2.0;
        let y = |y: f32| (y - FRAME[1] / 2.0) * arrival.scale + FRAME[1] / 2.0 + arrival.rise;
        // The centre of the pixel, and the nearest edge of the tile where it stands at that moment.
        let p = place.map(|k| k + 0.5);
        let edges = [
            (p[0] - x(left), [-1.0, 0.0]),
            (x(right) - p[0], [1.0, 0.0]),
            (p[1] - y(top), [0.0, -1.0]),
            (y(bottom) - p[1], [0.0, 1.0]),
        ];
        let near = edges.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
        let (deep, out) = near.unwrap_or_default();
        let dark = fill(&mut opening, &mut glass, at, centre, place);
        let got = lay(dark, arrival.edge_light(tile_light(at), p, out, deep));
        for (got, want) in got.into_iter().zip(approved) {
            let off = (got - f32::from(want)).abs();
            assert!(off <= 3.0, "{got} for {want} at {place:?}, {at} s");
        }
    }
}

#[test]
fn test_dui7_the_glass_of_the_opening_ends_on_the_glass_at_rest() {
    let (mut opening, mut bands) = (Opening::new(), Bands::new());
    let mut arriving = Glass::of_opening(&opening);
    let mut still = Glass::new(&bands);
    let (shown, over) = tile(OPENING_END_S, 910.4).layers();
    assert_eq!(shown, 1.0);
    for t in [0.0, 30.0] {
        opening.light(OPENING_END_S, t);
        arriving.follow(&opening);
        bands.rest(t);
        still.update(&bands);
        for (a, b) in arriving.pixels().iter().zip(still.pixels()) {
            for part in 0..3 {
                let left = f32::from(a[part]) * (1.0 - f32::from(over[3]) / 255.0);
                assert!((left + f32::from(over[part]) - f32::from(b[part])).abs() <= 1.5);
            }
        }
    }
}
