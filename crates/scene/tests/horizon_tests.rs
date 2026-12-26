//! Rows DUI13 to DUI15: the figure is a real reading, nothing is left of the previous person, and the
//! relief is the approved one.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test code works on small, checked sizes"
)]

mod common;

use common::Canvas;
use soos_scene::{Horizon, Mesh, Reading};

/// The tile of the score in the design frame.
const WIDE: f32 = 692.0;
const HIGH: f32 = 189.0;
const FRAME_S: f32 = 1.0 / 60.0;
const POINT_S: f32 = 0.22;
const BACK: [f32; 3] = [0.82, 0.82, 0.94];

fn reading(score: f32) -> Reading {
    Reading {
        score,
        threshold: 0.5,
        accepted: score > 0.5,
    }
}

/// The same with the dots high in the tile, away from what a test looks at.
fn high_threshold(score: f32) -> Reading {
    Reading {
        threshold: 1.0,
        ..reading(score)
    }
}

/// One reading every two painted frames, for `seconds`.
fn play(relief: &mut Horizon, seconds: f32, score: impl Fn(f32) -> f32) {
    for k in 0..(seconds / FRAME_S).round() as usize {
        if k % 2 == 0 {
            relief.read(Some(reading(score(k as f32 * FRAME_S))));
        }
        assert!(relief.step(FRAME_S, false), "time always moves the relief");
    }
}

fn painted(relief: &mut Horizon) -> Canvas {
    let mut canvas = Canvas::new(WIDE as usize, HIGH as usize, BACK);
    canvas.paint(relief.draw(WIDE, HIGH, 1.0), 1.0, None);
    canvas
}

/// A part of a drawing seen from close: `zoom` pixels to a point, `size` pixels from the point `at`.
fn close(mesh: &Mesh, at: [f32; 2], size: [usize; 2], zoom: f32, back: f32) -> Canvas {
    let mut mesh = mesh.clone();
    for v in &mut mesh.vertices {
        v.x -= at[0];
        v.y -= at[1];
    }
    let mut canvas = Canvas::new(size[0], size[1], [back; 3]);
    canvas.paint(&mesh, zoom, None);
    canvas
}

/// White line of the near layer: the only thing as bright in every channel.
fn white(p: [f32; 4]) -> bool {
    p[0].min(p[1]).min(p[2]) > 0.85
}

/// Distance between a pixel and the empty tile, in steps of 255.
fn trace(canvas: &Canvas, x: usize, y: usize) -> f32 {
    let p = canvas.at(x, y);
    let gap = [0, 1, 2].map(|k| (p[k] - BACK[k]).abs());
    gap.iter().fold(0.0_f32, |a, b| a.max(*b)) * 255.0
}

#[test]
fn test_dui13_the_first_reading_is_shown_at_once() {
    let mut relief = Horizon::new();
    assert_eq!(relief.figure(), None);
    relief.read(Some(reading(0.826)));
    assert_eq!(relief.figure(), Some(83));
}

#[test]
fn test_dui13_the_figure_is_a_real_and_recent_reading() {
    let mut seed = 3_u32;
    let mut relief = Horizon::new();
    let mut recent: Vec<(f32, u8)> = Vec::new();
    let mut score = 0.8_f32;
    let mut changes = Vec::new();
    for k in 0..3600 {
        let now = k as f32 * FRAME_S;
        if k % 2 == 0 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 16) as f32 / 65_536.0 - 0.5;
            // Now and then another face: the score jumps.
            score = if seed.is_multiple_of(97) {
                1.1 - score
            } else {
                score + noise * 0.02
            };
            score = score.clamp(0.05, 0.98);
            relief.read(Some(reading(score)));
            recent.push((now, (score * 100.0).round() as u8));
        }
        let before = relief.figure();
        relief.step(FRAME_S, false);
        let figure = relief.figure().unwrap();
        if before != Some(figure) {
            changes.push(now);
            let real = recent.iter().any(|r| r.1 == figure && now - r.0 < 0.04);
            assert!(real, "{figure} was not read just now");
        }
        let known = recent.iter().any(|r| r.1 == figure && now - r.0 < 0.36);
        let held = recent
            .iter()
            .any(|r| (f32::from(r.1) - f32::from(figure)).abs() <= 1.0 && now - r.0 < 0.36);
        assert!(known || held, "{figure} at {now}");
    }
    assert!(changes.len() > 20);
    assert!(
        changes.windows(2).all(|t| t[1] - t[0] > 0.329),
        "at most every 330 ms"
    );
}

#[test]
fn test_dui13_a_small_move_holds_the_figure_and_a_jump_has_no_step_between() {
    let mut relief = Horizon::new();
    let mut seen = Vec::new();
    for k in 0..1200 {
        let base = if k < 600 { 0.901 } else { 0.142 };
        relief.read(Some(reading(base + 0.006 * (k as f32).sin())));
        relief.step(FRAME_S, false);
        if seen.last() != relief.figure().as_ref() {
            seen.push(relief.figure().unwrap());
        }
    }
    assert_eq!(seen, [90, 14]);
}

#[test]
fn test_dui13_the_figure_moves_from_eight_tenths_of_a_point() {
    for (score, figure) in [(0.8375, 83), (0.8385, 84), (0.8225, 83), (0.8215, 82)] {
        let mut relief = Horizon::new();
        relief.read(Some(reading(0.826)));
        relief.step(FRAME_S, false);
        relief.read(Some(reading(score)));
        for _ in 0..30 {
            relief.step(FRAME_S, false);
        }
        assert_eq!(relief.figure(), Some(figure), "83, then {score}");
    }
}

#[test]
fn test_dui13_a_silent_analysis_leaves_nothing_on_screen() {
    // The second time, the window was away for ten minutes and no reading comes after it.
    for (still, away) in [(false, 0.0), (true, 0.0), (false, 600.0), (true, 600.0)] {
        let mut relief = Horizon::new();
        relief.read(Some(reading(0.87)));
        relief.step(FRAME_S, still);
        assert_eq!(relief.step(away, still), !still, "the caller paints again");
        let mut seconds = 0.0;
        while relief.figure().is_some() {
            relief.step(FRAME_S, still);
            seconds += FRAME_S;
            assert!(seconds < 1.1, "an old reading is shown as a live one");
        }
        assert!(seconds > 0.5, "a late reading is not a missing one");
        assert!(relief.draw(WIDE, HIGH, 1.0).vertices.is_empty());
        assert!(!relief.step(FRAME_S, still), "nothing moves any more");
    }
}

#[test]
fn test_dui13_a_slow_analysis_is_not_a_silent_one() {
    let mut relief = Horizon::new();
    for k in 0..480 {
        if k % 48 == 0 {
            relief.read(Some(reading(0.8)));
        }
        assert!(relief.step(FRAME_S, false));
        assert_eq!(relief.figure(), Some(80), "a reading every 0.8 s");
    }
    // The time since the frame painted before is not the age of a reading that has just come.
    relief.read(Some(reading(0.8)));
    relief.step(0.9, false);
    for _ in 0..30 {
        relief.step(FRAME_S, false);
        assert_eq!(relief.figure(), Some(80));
    }
}

#[test]
fn test_dui13_a_long_pause_never_leaves_an_old_figure() {
    let mut relief = Horizon::new();
    relief.read(Some(reading(0.9)));
    relief.step(FRAME_S, false);
    relief.read(Some(reading(0.2)));
    relief.step(30.0, false);
    assert_eq!(relief.figure(), Some(20));
}

#[test]
fn test_dui14_no_reading_empties_everything_at_once() {
    let mut relief = Horizon::new();
    play(&mut relief, 5.0, |_| 0.8);
    assert!(!relief.draw(WIDE, HIGH, 1.0).indices.is_empty());
    relief.read(None);
    assert_eq!(relief.figure(), None);
    assert!(relief.draw(WIDE, HIGH, 1.0).vertices.is_empty());
    assert!(!relief.step(FRAME_S, false), "nothing moves any more");
    assert!(relief.draw(WIDE, HIGH, 1.0).vertices.is_empty());
}

#[test]
fn test_dui14_the_next_person_starts_without_a_trace_of_the_previous_one() {
    let mut relief = Horizon::new();
    play(&mut relief, 14.0, |_| 0.9);
    relief.read(None);
    play(&mut relief, 0.5, |_| 0.2);
    assert_eq!(relief.figure(), Some(20));
    let canvas = painted(&mut relief);
    let dots = 116..=118;
    for y in (0..HIGH as usize).filter(|y| !dots.contains(y)) {
        // Half a second is 29 pixels of relief: there is nothing to its left, and nothing above the
        // third layer of the new person.
        for x in 0..WIDE as usize - 32 {
            assert!(trace(&canvas, x, y) < 0.5, "{x} {y}");
        }
        if y < 140 {
            assert!(trace(&canvas, WIDE as usize - 2, y) < 0.5, "{y}");
        }
    }
    let p = canvas.at(WIDE as usize - 2, 180);
    assert!(p[2] - p[0] < 0.25, "grey at once: {p:?}");

    let mut fresh = Horizon::new();
    play(&mut fresh, 0.5, |_| 0.2);
    let vertices = &fresh.draw(WIDE, HIGH, 1.0).vertices;
    assert_eq!(&relief.draw(WIDE, HIGH, 1.0).vertices, vertices);
}

#[test]
fn test_dui14_a_new_person_has_the_colours_of_the_new_verdict_at_once() {
    // How blue the strongest colour of the relief is, two frames after the first reading.
    let blue = |score: f32, accepted: bool| {
        let mut relief = Horizon::new();
        for accepted in [!accepted, accepted] {
            relief.read(None);
            for _ in 0..2 {
                relief.read(Some(Reading {
                    score,
                    threshold: 0.5,
                    accepted,
                }));
                relief.step(FRAME_S, false);
            }
        }
        // The foot of the relief; it is still as pale as it is young.
        let foot = |v: &&soos_scene::Vertex| v.y == HIGH && v.color[3] > 0;
        let vertices = &relief.draw(WIDE, HIGH, 1.0).vertices;
        let v = vertices.iter().filter(foot).max_by_key(|v| v.color[3]);
        let [r, _, b, a] = v.unwrap().color.map(f32::from);
        (b - r) / a
    };
    let (yes, no) = (blue(0.3, true), blue(0.9, false));
    assert!(yes > 0.6 && no < 0.3, "{yes} {no}");
}

#[test]
fn test_dui14_nothing_is_left_of_a_curve_from_before_a_long_gap() {
    // A minimised window or a sleeping PC: the frame before is ten minutes old.
    for still in [false, true] {
        let mut relief = Horizon::new();
        play(&mut relief, 14.0, |_| 0.9);
        relief.read(Some(reading(0.2)));
        relief.step(600.0, still);
        assert_eq!(relief.figure(), Some(20));
        let canvas = painted(&mut relief);
        for y in (0..HIGH as usize).filter(|y| !(116..=118).contains(y)) {
            for x in 0..WIDE as usize - 2 {
                assert!(trace(&canvas, x, y) < 0.5, "{x} {y}");
            }
        }
    }
}

#[test]
fn test_dui14_the_analysis_decides_the_colours_and_not_the_score() {
    // How blue the foot of the relief is, `seconds` after the verdict changed to `accepted`.
    let blue = |score: f32, accepted: bool, seconds: f32| {
        let mut relief = Horizon::new();
        for (accepted, seconds) in [(!accepted, 2.0), (accepted, seconds)] {
            for _ in 0..(seconds / FRAME_S) as usize {
                relief.read(Some(Reading {
                    score,
                    threshold: 0.5,
                    accepted,
                }));
                relief.step(FRAME_S, false);
            }
        }
        let p = painted(&mut relief).at(WIDE as usize - 2, 185);
        p[2] - p[0]
    };
    let (yes, no) = (blue(0.3, true, 3.0), blue(0.9, false, 3.0));
    assert!(yes > 0.6 && no < 0.3, "{yes} {no}");
    // The change is a cross-fade of a fraction of a second.
    let halfway = blue(0.3, true, 0.12);
    assert!(halfway > no + 0.1 && halfway < yes - 0.1, "{halfway}");
    assert!((blue(0.3, true, 1.0) - yes).abs() < 0.01);
}

fn blend(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

/// The approved path through `points` (from left to right), cut in short segments.
fn path(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mid = |a: [f32; 2], b: [f32; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let mut out = vec![points[0]];
    for w in points[1..].windows(2) {
        let (from, to) = (*out.last().unwrap(), mid(w[0], w[1]));
        out.extend((1..=32).map(|k| {
            let t = k as f32 / 32.0;
            [0, 1].map(|i| (1.0 - t) * ((1.0 - t) * from[i] + 2.0 * t * w[0][i]) + t * t * to[i])
        }));
    }
    out.push(*points.last().unwrap());
    out
}

/// Height and slope of a path at `x`.
fn at(path: &[[f32; 2]], x: f32) -> (f32, f32) {
    let k = path.partition_point(|p| p[0] < x).clamp(1, path.len() - 1);
    let (a, b) = (path[k - 1], path[k]);
    let run = (b[0] - a[0]).max(1e-6);
    let slope = (b[1] - a[1]) / run;
    (a[1] + slope * (x - a[0]), slope)
}

#[test]
fn test_dui15_the_relief_is_the_approved_one() {
    // Steady, then a fall under the threshold and a return, so that the layers cross.
    let score = |t: f32| {
        let fall = if (9.0..11.0).contains(&t) { 0.62 } else { 0.0 };
        0.84 - fall + 0.03 * (t * 1.4).sin() + 0.02 * (t * 4.1).sin()
    };
    let mut relief = Horizon::new();
    let (mut points, mut age, mut last) = (Vec::new(), 0.0_f32, 0.0);
    for k in 0..960 {
        if k % 2 == 0 {
            last = score(k as f32 * FRAME_S);
            relief.read(Some(Reading {
                score: last,
                threshold: 0.5,
                accepted: true,
            }));
        }
        if k == 0 {
            points.push(last);
        }
        relief.step(FRAME_S, false);
        age += FRAME_S;
        if age >= POINT_S {
            age -= POINT_S;
            points.push(last);
        }
    }
    let points = &points[points.len() - 64..];
    let mean = |i: usize, n: usize| {
        let part = &points[i.saturating_sub(n - 1)..=i];
        part.iter().sum::<f32>() / part.len() as f32
    };
    let layer = |n: usize, lift: f32| {
        let mut line: Vec<[f32; 2]> = (0..64)
            .map(|i| {
                let x = WIDE - (age + (63 - i) as f32 * POINT_S) / 12.0 * WIDE;
                [x, 190.0 - mean(i, n) * 146.0 - lift]
            })
            .collect();
        let head = if n == 1 {
            last
        } else {
            mean(63, n) * 0.7 + last * 0.3
        };
        line.push([WIDE, 190.0 - head * 146.0 - lift]);
        path(&line)
    };
    let layers = [layer(24, 18.0), layer(10, 9.0), layer(1, 0.0)];
    let hex = |c: [f32; 3]| c.map(|b| b / 255.0);
    let colors = [
        (hex([244.0, 190.0, 232.0]), hex([229.0, 155.0, 220.0]), 0.55),
        (hex([196.0, 140.0, 222.0]), hex([118.0, 116.0, 214.0]), 0.70),
        (hex([120.0, 104.0, 214.0]), hex([0.0, 71.0, 187.0]), 0.92),
    ];
    let mut canvas = Canvas::new(2 * WIDE as usize, 2 * HIGH as usize, BACK);
    canvas.paint(relief.draw(WIDE, HIGH, 0.5), 2.0, None);
    canvas.save("relief");
    let mut compared = 0;
    for x in 0..canvas.width - 26 {
        let px = (x as f32 + 0.5) / 2.0;
        let curves = [0, 1, 2].map(|k| at(&layers[k], px));
        let mask = if px < 220.0 {
            ((px - 150.0) / 70.0).max(0.0) * 0.05
        } else {
            (0.05 + (px - 220.0) / 210.0 * 0.95).min(1.0)
        };
        for y in 0..canvas.height {
            let py = (y as f32 + 0.5) / 2.0;
            let (front, lean) = curves[2];
            let line = 1.5 * lean.hypot(1.0);
            // Next to an edge the colour is a mix; the dots of the threshold have their own test.
            let near = |y: f32, slope: f32| (py - y).abs() < 0.5 * slope.hypot(1.0) + 0.3;
            if near(curves[0].0, curves[0].1)
                || near(curves[1].0, curves[1].1)
                || near(front - line, lean)
                || near(front + line, lean)
                || (py - front).abs() < 0.2 * lean.hypot(1.0)
                || (py - 117.0).abs() < 2.0
            {
                continue;
            }
            let (mut color, mut alpha) = ([0.0; 3], 0.0);
            for ((top, base, a), curve) in colors.iter().zip(curves) {
                if py > curve.0 {
                    let c = blend(*top, *base, ((py - 20.0) / 169.0).clamp(0.0, 1.0));
                    color = blend(color, c, *a);
                    alpha += (1.0 - alpha) * a;
                }
            }
            // Another layer may end under the white line: its edge shows a little there.
            let mut most = 1.5;
            if (py - front).abs() < line {
                color = blend(color, [1.0; 3], 0.9);
                alpha += (1.0 - alpha) * 0.9;
                most = 8.0;
            }
            let got = canvas.at(x, y);
            for k in 0..3 {
                let want = BACK[k] * (1.0 - alpha * mask) + color[k] * mask;
                let gap = (got[k] - want).abs() * 255.0;
                assert!(gap < most, "{x} {y}: {got:?} instead of {want} for {k}");
            }
            compared += 1;
        }
    }
    let share = compared as f32 / (canvas.width * canvas.height) as f32;
    assert!(share > 0.85, "{share}");
}

#[test]
fn test_dui15_the_edges_are_soft_over_one_physical_pixel() {
    // A steady score, so the layers are flat: the near one starts at `top`, the others 9 and 18 above.
    // How much of the tile each row hides, and how bright it is over black.
    let rows = |top: f32| {
        let mut relief = Horizon::new();
        play(&mut relief, 16.0, |_| (190.0 - top) / 146.0);
        let mesh = relief.draw(WIDE, HIGH, 1.0);
        let [dark, light] = [0.0, 1.0].map(|back| close(mesh, [600.0, 0.0], [1, 189], 1.0, back));
        move |y: usize| {
            let (d, l) = (dark.at(0, y)[0], light.at(0, y)[0]);
            (1.0 - (l - d), d)
        }
    };
    let near = |a: f32, b: f32| (a - b).abs() < 0.015;
    // The far layer covers a quarter of row 60, then the middle one a quarter of row 69.
    let row = rows(78.75);
    for (y, hidden) in [(59, 0.0), (60, 0.1375), (61, 0.55), (68, 0.55)] {
        assert!(near(row(y).0, hidden), "{y}: {}", row(y).0);
    }
    for (y, hidden) in [(69, 0.62875), (70, 0.865), (76, 0.865)] {
        assert!(near(row(y).0, hidden), "{y}: {}", row(y).0);
    }
    // The white line covers a quarter of row 76, then three quarters of row 79.
    let row = rows(78.25);
    let part = |y: usize, k: f32| near(row(y).1, row(y - 1).1 + (row(y + 1).1 - row(y - 1).1) * k);
    assert!(
        part(76, 0.25) && part(79, 0.25),
        "{:?} {:?}",
        row(76),
        row(79)
    );
}

#[test]
fn test_dui15_a_stretched_tile_keeps_one_thickness_of_line() {
    // The score falls half a second before the end: the line is flat, then very steep.
    let mut relief = Horizon::new();
    for k in 0..900 {
        relief.read(Some(high_threshold(if k < 870 { 0.9 } else { 0.1 })));
        relief.step(FRAME_S, false);
    }
    for [width, height] in [[WIDE, HIGH], [429.2, 147.3], [429.2, 233.7], [600.0, 90.0]] {
        let unit = [width / WIDE, height / HIGH];
        let mesh = relief.draw(width, height, 1.0 / 8.0);
        let flat = close(mesh, [width * 0.9, 0.0], [1, height as usize * 8], 8.0, 0.5);
        let steep = [width * 0.92, (190.0 - 73.0) * unit[1]];
        let steep = close(mesh, steep, [(width * 0.08) as usize * 8, 1], 8.0, 0.5);
        for (name, canvas) in [("flat", flat), ("steep", steep)] {
            let thick = canvas.pixels.iter().filter(|p| white(**p)).count() as f32 / 8.0;
            let want = 3.0 * unit[0].min(unit[1]);
            assert!(
                (thick - want).abs() < 0.25,
                "{name}: {thick} instead of {want}"
            );
        }
    }
}

#[test]
fn test_dui15_the_relief_stays_clear_of_the_figure() {
    // Windows of 2559 x 1449 (the design), 900 x 600, 1920 x 1080, 2560 x 1440 and 2560 x 1600 points.
    let mut relief = Horizon::new();
    play(&mut relief, 16.0, |_| 0.84);
    for [width, height] in [
        [WIDE, HIGH],
        [276.9, 78.9],
        [429.2, 147.3],
        [429.2, 207.1],
        [429.2, 233.7],
    ] {
        let mut canvas = Canvas::new(width as usize, height as usize, BACK);
        canvas.paint(relief.draw(width, height, 1.0), 1.0, None);
        // The figure has the scale of the height. At that scale "84 %" ends 200 frame pixels from the left.
        let end = (200.0 * height / HIGH) as usize;
        for y in 0..canvas.height {
            let most = (0..end).map(|x| trace(&canvas, x, y)).fold(0.0, f32::max);
            assert!(most < 10.0, "{width} x {height}, row {y}: {most}");
        }
        let p = canvas.at(canvas.width - 12, canvas.height - 12);
        assert!(p[2] - p[0] > 0.6, "whole at its right end: {p:?}");
    }
}

#[test]
fn test_dui15_the_right_end_follows_the_reading_like_a_spring() {
    let mut relief = Horizon::new();
    for _ in 0..54 {
        relief.read(Some(high_threshold(0.8)));
        relief.step(FRAME_S, false);
    }
    // A point was added one frame ago, and the next one comes after these: only the end moves. That of the
    // layers behind stays nearer to their mean.
    for k in 1..=11 {
        relief.read(Some(high_threshold(0.4)));
        relief.step(FRAME_S, false);
        // The curve falls to the right: the lowest white of the last column is its end, a little under it.
        let mesh = relief.draw(WIDE, HIGH, 0.25);
        let canvas = close(mesh, [WIDE - 0.25, 0.0], [1, 4 * HIGH as usize], 4.0, 0.5);
        let end = (0..canvas.height).rev().find(|y| white(canvas.at(0, *y)));
        let share = (190.0 + 0.75 - end.unwrap() as f32 / 4.0) / 146.0;
        // Stiffness 70, damping 15.
        let (t, w) = (k as f32 * FRAME_S, 13.75_f32.sqrt());
        let swing = (-7.5 * t).exp() * ((w * t).cos() + 7.5 / w * (w * t).sin());
        assert!((share - 0.4 - 0.4 * swing).abs() < 0.02, "{t}: {share}");
        // Below the dots.
        let far = (4 * 48..canvas.height).find(|y| canvas.at(0, *y)[0] > 0.51);
        let share = (190.0 - 18.0 - far.unwrap() as f32 / 4.0) / 146.0;
        assert!(
            (share - 0.8 + 0.3 * 0.4 * (1.0 - swing)).abs() < 0.02,
            "{t}: {share}"
        );
    }
}

#[test]
fn test_dui15_a_relief_that_does_not_fill_the_tile_yet_begins_softly() {
    let mut relief = Horizon::new();
    play(&mut relief, 3.0, |_| 0.8);
    let mesh = relief.draw(WIDE, HIGH, 1.0);
    // Its first reading is three seconds old.
    let start = WIDE * (1.0 - 3.0 / 12.0);
    for (x, share) in [
        (-2.0, 0.0),
        (9.5, 0.25),
        (19.0, 0.5),
        (28.5, 0.75),
        (40.0, 1.0),
    ] {
        let place = [start + x - 0.5, 170.0];
        let [dark, light] = [0.0, 1.0].map(|back| close(mesh, place, [1, 1], 1.0, back));
        let hidden = 1.0 - (light.at(0, 0)[0] - dark.at(0, 0)[0]);
        assert!((hidden - share).abs() < 0.03, "{x}: {hidden}");
    }
}

#[test]
fn test_dui15_the_relief_keeps_the_real_time_at_any_frame_rate() {
    // Where the score fell four seconds ago, from the left.
    for frame in [FRAME_S, 0.05, 0.125, 0.2, 0.5] {
        let mut relief = Horizon::new();
        for k in 0..(12.0 / frame).round() as usize {
            let before = (k as f32 + 0.5) * frame < 8.0;
            relief.read(Some(reading(if before { 0.9 } else { 0.2 })));
            relief.step(frame, false);
        }
        let canvas = painted(&mut relief);
        // This row is under the near layer before the fall, over it after.
        let near = |x: &usize| trace(&canvas, *x, 100) > 60.0;
        let fall = (0..WIDE as usize).rev().find(near).unwrap() as f32;
        let want = WIDE * (1.0 - 4.0 / 12.0);
        assert!((fall - want).abs() < 13.0 + 58.0 * frame, "{frame}: {fall}");
    }
}

#[test]
fn test_dui15_a_point_holds_the_last_reading_and_never_an_average() {
    let mut relief = Horizon::new();
    relief.read(Some(reading(0.8)));
    let mut age = 0.0_f32;
    for _ in 0..900 {
        age += FRAME_S;
        // Low readings during the whole interval, a high one just before the point is made.
        let score = if age + FRAME_S >= POINT_S { 0.8 } else { 0.2 };
        relief.read(Some(reading(score)));
        relief.step(FRAME_S, false);
        if age >= POINT_S {
            age -= POINT_S;
        }
    }
    let canvas = painted(&mut relief);
    // Under the height of 80 % and over the height of 20 % the near layer covers the tile.
    for x in (440..WIDE as usize - 16).step_by(5) {
        assert!(trace(&canvas, x, 100) > 60.0, "{x}");
    }
}

#[test]
fn test_dui15_the_threshold_is_a_dotted_line_at_its_own_height() {
    for (threshold, scale) in [(0.5_f32, 1.0_f32), (0.36, 1.0), (0.5, 2.0)] {
        let mut relief = Horizon::new();
        relief.read(Some(Reading {
            score: 0.05,
            threshold,
            accepted: false,
        }));
        relief.step(FRAME_S, false);
        let mut canvas = Canvas::new((WIDE * scale) as usize, (HIGH * scale) as usize, [0.0; 3]);
        canvas.paint(relief.draw(WIDE, HIGH, 1.0 / scale), scale, None);
        let row = ((190.0 - 146.0 * threshold) * scale) as usize;
        let light = |x: usize| {
            (row - 1..=row + 1)
                .map(|y| canvas.at(x, y)[0])
                .fold(0.0, f32::max)
        };
        for k in 44..68 {
            let (on, off) = (
                light(((k * 10 + 1) as f32 * scale) as usize),
                light(((k * 10 + 6) as f32 * scale) as usize),
            );
            assert!(on > 0.35 && off < 0.01, "{k}: {on} {off}");
        }
    }
}

#[test]
fn test_dui15_a_dot_of_the_threshold_has_the_light_of_the_approved_one() {
    let mut relief = Horizon::new();
    relief.read(Some(reading(0.05)));
    relief.step(FRAME_S, false);
    let mesh = relief.draw(WIDE, HIGH, 1.0);
    for k in 44..68 {
        let canvas = close(mesh, [(k * 10 - 3) as f32, 112.0], [8, 10], 1.0, 0.0);
        let light: f32 = canvas.pixels.iter().map(|p| p[0]).sum();
        // White at 75 %, 2 long and 1.5 high with round ends.
        let want = 0.75 * (2.0 * 1.5 + std::f32::consts::PI * 0.75 * 0.75);
        assert!((light / want - 1.0).abs() < 0.03, "{k}: {light} {want}");
    }
}

#[test]
fn test_dui15_the_relief_has_the_round_corner_of_the_tile() {
    for (width, height, radius) in [(692.0, 189.0, 12.5), (429.0, 147.0, 8.0)] {
        // A high score, and one so low that the white line itself ends in the corner.
        for score in [0.84, 0.03] {
            let [mut square, mut round] = [Horizon::new(), Horizon::new()];
            round.round(radius);
            for relief in [&mut square, &mut round] {
                play(relief, 4.0, |_| score);
            }
            let at = [width - 16.0, height - 16.0];
            let look = |relief: &mut Horizon| {
                [0.0, 1.0]
                    .map(|back| close(relief.draw(width, height, 1.0), at, [16, 16], 1.0, back))
            };
            let ([dark, light], [whole_dark, whole_light]) = (look(&mut round), look(&mut square));
            let (mut gaps, mut edge) = (0.0, 0.0);
            for y in 0..16 {
                for x in 0..16 {
                    // How much of this pixel the tile covers.
                    let side = |p: usize| (p as f32 + 0.5 + radius - 16.0).max(0.0);
                    let cover = (0.5 + radius - side(x).hypot(side(y))).clamp(0.0, 1.0);
                    let hides = 1.0 - (light.at(x, y)[2] - dark.at(x, y)[2]);
                    let whole = 1.0 - (whole_light.at(x, y)[2] - whole_dark.at(x, y)[2]);
                    let gap = (hides - whole * cover).abs();
                    assert!(gap < 0.3, "{score}, {x} {y}: {gap}");
                    assert!(cover > 0.0 || gap < 0.004, "{x} {y} is outside: {hides}");
                    if cover > 0.0 && cover < 1.0 {
                        (gaps, edge) = (gaps + gap, edge + 1.0);
                    }
                }
            }
            assert!(gaps / edge < 0.1, "{score}: {}", gaps / edge);
        }
    }
}

#[test]
fn test_dui15_nothing_leaves_the_tile() {
    for (low, high) in [(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
        for (width, height) in [(WIDE, HIGH), (342.0, 90.45), (200.0, 400.0)] {
            let mut relief = Horizon::new();
            play(
                &mut relief,
                13.0,
                |t| if t % 1.0 < 0.5 { low } else { high },
            );
            let mesh = relief.draw(width, height, 1.0);
            assert!(!mesh.vertices.is_empty());
            for v in &mesh.vertices {
                let inside = (0.0..=width).contains(&v.x) && (0.0..=height).contains(&v.y);
                assert!(inside, "{v:?} in {width} x {height}");
            }
        }
    }
}

#[test]
fn test_dui15_time_scrolls_without_a_jump_when_a_point_is_added() {
    let mut relief = Horizon::new();
    play(&mut relief, 14.0, |t| 0.6 + 0.3 * (t * 1.7).sin());
    let front = |relief: &mut Horizon, x: usize| {
        let canvas = painted(relief);
        (0..HIGH as usize)
            .find(|y| trace(&canvas, x, *y) > 8.0)
            .unwrap() as f32
    };
    // The top of the relief at one place, frame after frame: a slope, never a step.
    let mut last = front(&mut relief, 500);
    for k in 0..60 {
        relief.read(Some(reading(0.6)));
        relief.step(FRAME_S, false);
        let now = front(&mut relief, 500);
        assert!((now - last).abs() <= 2.0, "frame {k}: {last} {now}");
        last = now;
    }
}

#[test]
fn test_dui15_reduced_motion_moves_one_point_at_a_time() {
    let mut relief = Horizon::new();
    relief.read(Some(reading(0.9)));
    relief.step(FRAME_S, true);
    relief.read(Some(reading(0.3)));
    assert!(
        !relief.step(0.05, true),
        "the next reading brings the next picture"
    );
    let first = relief.draw(WIDE, HIGH, 1.0).vertices.clone();
    relief.step(0.05, true);
    relief.step(0.05, true);
    assert_eq!(
        relief.draw(WIDE, HIGH, 1.0).vertices,
        first,
        "no slide, no spring, no fade"
    );
    relief.step(0.1, true);
    assert_ne!(
        relief.draw(WIDE, HIGH, 1.0).vertices,
        first,
        "one point more"
    );
}

#[test]
fn test_dui15_any_radius_keeps_the_relief_in_the_tile() {
    let mut relief = Horizon::new();
    play(&mut relief, 13.0, |t| if t % 1.0 < 0.5 { 0.0 } else { 0.9 });
    for radius in STRANGE.into_iter().chain([12.5, 100.0, 700.0]) {
        relief.round(radius);
        for (width, height) in [(WIDE, HIGH), (342.0, 90.45), (200.0, 400.0), (90.0, 20.0)] {
            let mesh = relief.draw(width, height, 1.0);
            assert!(!mesh.indices.is_empty());
            for v in &mesh.vertices {
                let inside = (0.0..=width).contains(&v.x) && (0.0..=height).contains(&v.y);
                assert!(inside, "{v:?} in {width} x {height}, {radius}");
            }
        }
    }
}

const STRANGE: [f32; 9] = [
    f32::NAN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::MAX,
    f32::MIN_POSITIVE,
    -1.0,
    0.0,
    1e-30,
    1e30,
];

#[test]
fn test_dui15_any_number_gives_a_finite_picture() {
    let finite = |mesh: &Mesh| {
        let corners = mesh.vertices.len() as u32;
        mesh.vertices
            .iter()
            .all(|v| v.x.is_finite() && v.y.is_finite())
            && mesh.indices.iter().all(|i| *i < corners)
    };
    let mut relief = Horizon::new();
    for a in STRANGE {
        for b in STRANGE {
            relief.read(Some(Reading {
                score: a,
                threshold: b,
                accepted: true,
            }));
            relief.step(b, false);
            relief.step(a, true);
            assert!(relief.figure().is_none_or(|f| f <= 100));
            let mesh = relief.draw(WIDE, HIGH, 1.0);
            assert!(finite(mesh) && mesh.indices.is_empty() != a.is_finite());
            assert!(finite(relief.draw(a, b, 1.0)));
            assert!(finite(relief.draw(WIDE, b, a)));
        }
    }
    relief.read(Some(reading(f32::NAN)));
    assert_eq!(
        relief.figure(),
        None,
        "what is not a number is not a reading"
    );
}

#[test]
fn test_dui15_a_frame_allocates_nothing_after_the_first_one() {
    let mut relief = Horizon::new();
    let place = |m: &Mesh| {
        let v = (m.vertices.as_ptr(), m.vertices.capacity());
        (v, (m.indices.as_ptr(), m.indices.capacity()))
    };
    let first = place(relief.draw(WIDE, HIGH, 1.0));
    for k in 0..1200_u16 {
        let score = 0.5 + 0.45 * (f32::from(k) * 0.37).sin();
        relief.read((k % 900 != 899).then(|| reading(score)));
        relief.step(FRAME_S, k % 100 == 0);
        let size = 0.3 + f32::from(k % 7) * 0.2;
        relief.round(f32::from(k % 3) * 8.0);
        assert_eq!(
            place(relief.draw(WIDE * size, HIGH * size, 1.0 / size)),
            first,
            "frame {k}"
        );
    }
    assert!(!relief.draw(WIDE, HIGH, 1.0).indices.is_empty());
}
