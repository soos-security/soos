//! The grid of the window (matrix DUI30 to DUI32): the design frame on a window of any size.

#![allow(
    unknown_lints,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual integration tests use assertions and indexing"
)]

use eframe::egui::{pos2, vec2, Rect};
use soos_gui::interface::grid::{Grid, Tiles, Unit, GUTTER};

/// The windows a person can have: the smallest one, usual ones, low, tall, wide and 4K.
const WINDOWS: [[f32; 2]; 10] = [
    [900.0, 600.0],
    [1120.0, 780.0],
    [1280.0, 725.0],
    [1512.0, 982.0],
    [1800.0, 700.0],
    [1600.0, 600.0],
    [900.0, 1400.0],
    [1920.0, 1080.0],
    [2560.0, 1440.0],
    [3840.0, 2160.0],
];

fn grid(size: [f32; 2], notices: f32) -> Grid {
    Grid::new(
        Rect::from_min_size(pos2(0.0, 0.0), vec2(size[0], size[1])),
        notices,
    )
}

fn pages(grid: &Grid) -> [(&'static str, Tiles); 4] {
    [
        ("live", grid.live(6)),
        ("enroll", grid.enroll(6)),
        ("profiles", grid.profiles()),
        ("settings", grid.settings()),
    ]
}

#[test]
fn test_dui30_the_design_frame_gives_the_design_places() {
    let grid = grid([2559.0 / 2.0, 1449.0 / 2.0], 0.0);
    assert!((grid.unit.u - 0.5).abs() < 1e-4);
    let expected: [&[[f32; 4]]; 4] = [
        &[
            [71.4, 122.0, 1678.0, 1274.0],
            [1772.6, 122.0, 715.0, 504.2],
            [1772.6, 649.3, 715.0, 211.7],
            [1772.6, 884.1, 715.0, 511.9],
        ],
        &[
            [71.4, 122.0, 1678.0, 1274.0],
            [1772.6, 122.0, 715.0, 739.0],
            [1772.6, 884.1, 715.0, 511.9],
        ],
        &[
            [71.4, 122.0, 1678.0, 1274.0],
            [1772.6, 122.0, 715.0, 739.0],
            [1772.6, 884.1, 715.0, 511.9],
        ],
        &[[71.4, 122.0, 715.0, 1274.0], [809.5, 122.0, 1678.1, 1274.0]],
    ];
    for ((page, tiles), wanted) in pages(&grid).into_iter().zip(expected) {
        assert_eq!(tiles.iter().count(), wanted.len(), "{page}");
        for (tile, [x, y, w, h]) in tiles.iter().zip(wanted) {
            let wanted = Rect::from_min_size(pos2(x * 0.5, y * 0.5), vec2(w * 0.5, h * 0.5));
            assert!(
                (tile.min - wanted.min).length() < 0.2 && (tile.max - wanted.max).length() < 0.2,
                "{page}: {tile:?} instead of {wanted:?}"
            );
        }
    }
    // The avatar is shared by Live and Enrollment and does not move between them.
    let (live, enroll) = (grid.live(6).get(3), grid.enroll(6).get(2));
    assert!(
        (live.min - enroll.min).length() < 0.01,
        "{live:?} {enroll:?}"
    );
    for (index, x) in [71.4, 440.4, 1772.6, 2141.7].into_iter().enumerate() {
        let tab = grid.tab(index);
        assert!((tab.min.x - x * 0.5).abs() < 0.2, "tab {index}: {tab:?}");
        assert!((tab.width() - 345.9 * 0.5).abs() < 0.2);
    }
}

#[test]
fn test_dui31_tiles_meet_the_tabs_and_never_overlap_in_any_window() {
    for size in WINDOWS {
        for notices in [0.0, 40.0] {
            let grid = grid(size, notices);
            let gap = grid.unit.px(GUTTER);
            assert_eq!(grid.tab(0).min.x, grid.body.min.x);
            assert!((grid.tab(3).max.x - grid.body.max.x).abs() < 0.01);
            assert!(grid.tab(1).max.x < grid.notch().min.x, "{size:?}");
            assert!(grid.tab(2).min.x > grid.notch().max.x, "{size:?}");
            for (page, tiles) in pages(&grid) {
                let all: Vec<Rect> = tiles.iter().collect();
                for tile in &all {
                    assert!(tile.width() > 0.0 && tile.height() > 0.0, "{page} {size:?}");
                    assert!(
                        grid.body.expand(0.01).contains_rect(*tile),
                        "{page} {size:?}: {tile:?}"
                    );
                }
                for (i, a) in all.iter().enumerate() {
                    for b in all.iter().skip(i + 1) {
                        let apart =
                            a.max.x + gap <= b.min.x + 0.01 || a.max.y + gap <= b.min.y + 0.01;
                        assert!(apart, "{page} {size:?}: {a:?} touches {b:?}");
                    }
                }
                let bottom = all.iter().map(|t| t.max.y).fold(0.0, f32::max);
                assert!((bottom - grid.body.max.y).abs() < 0.01, "{page} {size:?}");
            }
        }
    }
}

/// The guarantees of GUX11 and GUX12 on the new layout: the picture keeps its least size in the
/// smallest window with a notice, and the decoration leaves before a function loses its place.
#[test]
fn test_dui32_the_picture_keeps_its_size_and_the_decoration_leaves_first() {
    for (size, least) in [
        ([1120.0, 780.0], [500.0, 350.0]),
        ([900.0, 600.0], [450.0, 300.0]),
    ] {
        let grid = grid(size, 40.0);
        let picture = grid.picture(grid.live(6).get(0), 4.0 / 3.0);
        assert!(
            picture.width() >= least[0] && picture.height() >= least[1],
            "{size:?}: {picture:?}"
        );
        let wide = grid.picture(grid.enroll(6).get(0), 16.0 / 9.0);
        assert!(wide.width() >= 450.0 && wide.height() >= 250.0, "{wide:?}");
    }
    for size in WINDOWS {
        for rows in [6, 11] {
            let grid = grid(size, 40.0);
            let tiles = grid.live(rows);
            let need = grid.unit.line(44.0) * rows as f32;
            assert!(
                tiles.get(1).height() >= need.min(grid.body.height() * 0.6),
                "{size:?}"
            );
            assert!(tiles.all[2].is_some(), "{size:?}: the score never leaves");
        }
    }
    // A low window: no avatar, and the function above takes its place.
    let low = grid([1600.0, 600.0], 120.0);
    let tiles = low.live(11);
    assert!(tiles.all[3].is_none());
    assert!((tiles.get(2).max.y - low.body.max.y).abs() < 0.01);
}

#[test]
fn test_dui32_units_are_bounded_for_any_window() {
    for size in [
        [0.0, 0.0],
        [-5.0, 10.0],
        [f32::NAN, 600.0],
        [f32::INFINITY, f32::INFINITY],
        [1e9, 1e9],
    ] {
        let unit = Unit::new(vec2(size[0], size[1]));
        assert!((0.40..=0.62).contains(&unit.u), "{size:?}: {unit:?}");
        assert!(unit.text >= unit.u && unit.text >= 0.46);
    }
    // The smallest letters of the design (24) stay readable in the smallest window.
    assert!(Unit::new(vec2(900.0, 600.0)).font(24.0).size >= 11.0);
}
