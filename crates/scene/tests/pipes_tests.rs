//! Rows DUI10 to DUI12: the pipes follow the samples, the picture is the approved one, and the pipes of
//! the Profiles page look like the approved style sheet.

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
use soos_scene::{tube, Mesh, Pipes, Stage, Tube, PIPES};

/// The picture of the enrolment page in the design frame.
const WIDE: f32 = 1647.2;
const HIGH: f32 = 1243.2;
const FRAME_S: f32 = 1.0 / 60.0;

/// Higher than any pipe that waits for its sample.
const UP: f32 = 0.1;

fn up(pipes: &Pipes) -> usize {
    pipes.heights().iter().filter(|h| **h > UP).count()
}

/// Steps through `seconds` at 60 frames a second and returns the last answer.
fn run(pipes: &mut Pipes, stage: Stage, yaw: f32, seconds: f32) -> bool {
    let mut moving = true;
    for _ in 0..(seconds / FRAME_S).round() as usize {
        moving = pipes.step(stage, yaw, FRAME_S, false);
    }
    moving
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

/// How much of what lies under it a drawing hides, along a row of `count` pixels that starts at `at`.
fn hidden(mesh: &Mesh, at: [f32; 2], count: usize, zoom: f32) -> Vec<f32> {
    let [dark, light] = [0.0, 1.0].map(|back| close(mesh, at, [count, 1], zoom, back));
    let rows = dark.pixels.iter().zip(&light.pixels);
    rows.map(|(d, l)| 1.0 - (l[0] - d[0])).collect()
}

/// The face is never covered: a pipe under it stops 12 frame pixels short of it, at once when the face
/// comes down, and rises again on its spring when it goes up. The other pipes do not change.
#[test]
fn test_dui10_a_pipe_never_reaches_the_face() {
    let (left, right) = (0.40, 0.62);
    let under = |i: usize| {
        let axis = (i as f32 + 0.5) * 102.95;
        axis + 47.975 > left * WIDE && axis - 47.975 < right * WIDE
    };
    assert_eq!((0..PIPES).filter(|i| under(*i)).count(), 4);
    let mut free = Pipes::new();
    run(&mut free, Stage::Running { taken: 16 }, 0.0, 6.0);
    let free = *free.heights();
    for (stage, seconds) in [(Stage::Running { taken: 16 }, 6.0), (Stage::Done, 0.5)] {
        for still in [false, true] {
            let mut pipes = Pipes::new();
            run(&mut pipes, stage, 0.0, seconds);
            for foot in [0.5, 0.80, 0.86, 0.95, 0.999, 1.0, 0.7] {
                pipes.clear(Some([left, right, foot]));
                let most = (1.0 - foot - 12.0 / HIGH).max(0.0);
                for _ in 0..90 {
                    pipes.step(stage, 0.0, FRAME_S, still);
                    for i in (0..PIPES).filter(|i| under(*i)) {
                        assert!(pipes.heights()[i] <= most + 1e-6, "pipe {i} at {foot}");
                    }
                }
                for i in (0..PIPES).filter(|i| !under(*i) && stage != Stage::Done) {
                    assert!((pipes.heights()[i] - free[i]).abs() < 1e-3, "pipe {i}");
                }
            }
            pipes.clear(None);
            run(&mut pipes, Stage::Running { taken: 16 }, 0.0, 6.0);
            for (height, free) in pipes.heights().iter().zip(free) {
                assert!((height - free).abs() < 1e-3);
            }
        }
    }
    let mut pipes = Pipes::new();
    for wild in [f32::NAN, f32::INFINITY, -3.0, 7.0] {
        pipes.clear(Some([wild; 3]));
        pipes.step(Stage::Running { taken: 9 }, 0.0, FRAME_S, false);
        assert!(pipes.heights().iter().all(|h| h.is_finite()));
    }
}

#[test]
fn test_dui10_never_more_pipes_up_than_samples_taken() {
    let mut seed = 7_u32;
    let mut random = move |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) % n
    };
    for dt in [1.0 / 144.0, 1.0 / 60.0, 1.0 / 20.0, 0.4] {
        for most in [1, 4, 16] {
            let mut pipes = Pipes::new();
            let mut taken = 0_u8;
            for _ in 0..900 {
                if random(12) == 0 {
                    taken = (taken + 1 + random(most) as u8).min(16);
                }
                assert!(pipes.step(Stage::Running { taken }, 0.0, dt, false));
                assert!(up(&pipes) <= usize::from(taken), "{taken} samples");
            }
            assert_eq!((taken, up(&pipes)), (16, 16));
        }
    }
}

#[test]
fn test_dui10_the_last_samples_stand_up_one_by_one_before_the_last_chord() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 12 }, 0.0, 3.0);
    run(&mut pipes, Stage::Done, 0.0, 0.15);
    assert_eq!(up(&pipes), 14, "the last two are still to come");
    run(&mut pipes, Stage::Done, 0.0, 8.0);
    // Then they lie low, a little higher on the sides, away from the face.
    for (i, h) in pipes.heights().iter().enumerate() {
        let far = (i as f32 - 7.5).abs();
        assert!((h * HIGH - 92.0 - 2.1 * far * far).abs() < 0.5, "pipe {i}");
    }
}

#[test]
fn test_dui10_samples_of_one_burst_stand_up_one_after_the_other() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 0 }, 0.0, 1.0);
    let mut times = Vec::new();
    for k in 0..60 {
        pipes.step(Stage::Running { taken: 4 }, 0.0, FRAME_S, false);
        while times.len() < up(&pipes) {
            times.push(k as f32 * FRAME_S);
        }
    }
    assert_eq!(times.len(), 4);
    assert!(times[0] < 0.1, "the first one at once: {times:?}");
    assert!(times.windows(2).all(|t| t[1] - t[0] > 0.06), "{times:?}");
    assert!(times[3] < 0.45, "all of them soon: {times:?}");
}

/// How far a damped spring has gone from 0 to 1 after `t` seconds.
fn sprung(stiffness: f32, damping: f32, t: f32) -> f32 {
    let half = damping / 2.0;
    let w = (stiffness - half * half).sqrt();
    1.0 - (-half * t).exp() * ((w * t).cos() + half / w * (w * t).sin())
}

#[test]
fn test_dui10_a_pipe_stands_up_with_the_approved_spring() {
    // The first sample raises the eighth pipe: straight away while running, softer at the end.
    for (stage, stiffness, damping) in [
        (Stage::Running { taken: 1 }, 120.0, 15.0),
        (Stage::Done, 70.0, 16.0),
    ] {
        let mut pipes = Pipes::new();
        for k in 1..=24 {
            pipes.step(stage, 0.0, FRAME_S, false);
            if [6, 12, 24].contains(&k) {
                let want = sprung(stiffness, damping, k as f32 * FRAME_S);
                let share = pipes.heights()[7] * HIGH / 286.44;
                assert!((share - want).abs() < 0.05, "{stage:?} {k}: {share} {want}");
            }
        }
    }
}

#[test]
fn test_dui10_only_the_group_that_waits_breathes() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 5 }, 0.0, 4.0);
    let (mut low, mut high) = ([f32::MAX; PIPES], [0.0_f32; PIPES]);
    for _ in 0..240 {
        pipes.step(Stage::Running { taken: 5 }, 0.0, FRAME_S, false);
        for (i, h) in pipes.heights().iter().enumerate() {
            low[i] = low[i].min(h * HIGH);
            high[i] = high[i].max(h * HIGH);
        }
    }
    // Three samples of the second angle, on the left, are still to come.
    for i in 2..5 {
        assert!(low[i] > 57.0 && low[i] < 60.0, "pipe {i}: {}", low[i]);
        assert!(high[i] < 91.0 && high[i] > 88.0, "pipe {i}: {}", high[i]);
    }
    for i in [0, 1, 10, 11, 12, 13, 14, 15] {
        assert!((low[i] - 40.0).abs() < 0.5 && (high[i] - 40.0).abs() < 0.5);
    }
}

#[test]
fn test_dui10_each_angle_raises_its_own_side() {
    let mut pipes = Pipes::new();
    let mut before = [false; PIPES];
    // Straight ahead, left, right, chin up.
    for places in [6..10, 2..6, 10..14, 0..16] {
        let taken = before.iter().filter(|b| **b).count() as u8 + 4;
        run(&mut pipes, Stage::Running { taken }, 0.0, 2.0);
        for (i, h) in pipes.heights().iter().enumerate() {
            let raised = *h > UP && !before[i];
            assert_eq!(raised, places.contains(&i) && !before[i], "pipe {i}");
            before[i] |= raised;
        }
    }
}

#[test]
fn test_dui10_a_refused_photo_takes_down_the_pipes_of_the_angle() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 7 }, 0.0, 2.0);
    assert_eq!(up(&pipes), 7);
    run(&mut pipes, Stage::Refused, 0.0, 2.0);
    let low = pipes.heights().iter().all(|h| *h > 0.0 && *h < 0.12);
    assert!(low, "no pipe stands: {:?}", pipes.heights());
    run(&mut pipes, Stage::Running { taken: 4 }, 0.0, 2.0);
    assert_eq!(up(&pipes), 4);
    run(&mut pipes, Stage::Running { taken: 0 }, 0.0, 2.0);
    assert_eq!(up(&pipes), 0, "a new session starts from nothing");
}

#[test]
fn test_dui10_a_lost_sample_takes_its_light_with_it() {
    // Four samples have just been lit, their sheet of light is gone, and their angle is emptied.
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 4 }, 0.0, 4.0);
    run(&mut pipes, Stage::Running { taken: 8 }, 0.0, 34.0 * FRAME_S);
    let brightest = |pipes: &mut Pipes| {
        // The foot of the four pipes, left of their bright line.
        let mesh = pipes.draw(WIDE, HIGH, 1.0);
        let pipes = (2..6).map(|i| (i as f32 + 0.5) * WIDE / 16.0 - 36.0);
        let light = pipes.map(|x| close(mesh, [x, HIGH - 8.0], [1, 1], 1.0, 0.0).at(0, 0)[1]);
        light.fold(0.0, f32::max)
    };
    let lit = brightest(&mut pipes);
    pipes.step(Stage::Running { taken: 4 }, 0.0, FRAME_S, false);
    let after = brightest(&mut pipes);
    run(&mut pipes, Stage::Running { taken: 4 }, 0.0, 4.0);
    let rest = brightest(&mut pipes);
    assert!(lit - rest > 0.08, "{lit} {rest}");
    assert!((after - rest).abs() < 0.03, "{after} instead of {rest}");
}

#[test]
fn test_dui10_samples_kept_through_a_refusal_are_not_lit_again() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 7 }, 0.0, 5.0);
    run(&mut pipes, Stage::Refused, 0.0, 1.0);
    run(&mut pipes, Stage::Running { taken: 7 }, 0.0, 0.5);
    let look = Look {
        on: 1.0 - 0.4 * (-1.5_f32).exp(),
        refused: (-3.5_f32).exp(),
        ..look_of(&pipes, 0.0)
    };
    let (mean, far) = difference(&mut pipes, &look, 0.25, "pipes-again");
    assert!(mean < 2.0 / 255.0 && far < 0.02, "{mean} {far}");
}

#[test]
fn test_dui10_the_last_chord_then_the_picture_is_given_back() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 13 }, 0.0, 2.0);
    let tall = pipes.heights()[1];
    run(&mut pipes, Stage::Done, 0.0, 0.7);
    assert_eq!(up(&pipes), 16, "the last samples stand up too");
    assert!(
        pipes.heights()[1] > tall * 1.01,
        "all of them rise a little"
    );
    assert!(!run(&mut pipes, Stage::Done, 0.0, 6.0));
    assert!(pipes.heights().iter().all(|h| *h < 0.18));
}

#[test]
fn test_dui10_idle_empties_the_picture() {
    for stage in [Stage::Running { taken: 9 }, Stage::Refused, Stage::Done] {
        let mut pipes = Pipes::new();
        run(&mut pipes, stage, 20.0, 1.3);
        assert!(!pipes.draw(WIDE, HIGH, 1.0).indices.is_empty());
        assert!(!run(&mut pipes, Stage::Idle, 0.0, 6.0));
        assert_eq!(pipes.heights(), &[0.0; PIPES]);
        assert!(pipes.draw(WIDE, HIGH, 1.0).indices.is_empty());
    }
}

#[test]
fn test_dui10_a_new_session_owes_nothing_to_the_one_before() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 8 }, 0.0, 2.0);
    run(&mut pipes, Stage::Idle, 0.0, 3.0);
    // Its first frame already brings eight samples: their pipes stand up one after the other again.
    run(&mut pipes, Stage::Running { taken: 8 }, 0.0, 0.2);
    let first = up(&pipes);
    assert!((1..=3).contains(&first), "{first} pipes up after 0.2 s");
    run(&mut pipes, Stage::Running { taken: 8 }, 0.0, 2.0);
    assert_eq!(up(&pipes), 8);
}

#[test]
fn test_dui10_reduced_motion_shows_the_final_state_at_once() {
    for stage in [
        Stage::Idle,
        Stage::Running { taken: 6 },
        Stage::Refused,
        Stage::Done,
    ] {
        let mut still = Pipes::new();
        assert!(!still.step(stage, 25.0, 0.0, true));
        let first = still.draw(WIDE, HIGH, 1.0).vertices.clone();
        assert_eq!(first.is_empty(), stage == Stage::Idle);
        assert!(!still.step(stage, 25.0, 0.7, true));
        assert_eq!(still.draw(WIDE, HIGH, 1.0).vertices, first);
        // The same heights as the ones the motion ends on; only the group that waits keeps breathing.
        let mut moved = Pipes::new();
        run(&mut moved, stage, 25.0, 8.0);
        for (a, b) in still.heights().iter().zip(moved.heights()) {
            assert!((a - b).abs() < 17.0 / HIGH, "{stage:?}: {a} {b}");
        }
    }
}

#[test]
fn test_dui10_reduced_motion_ends_a_light_on_its_way() {
    let stage = Stage::Running { taken: 6 };
    let [mut moved, mut still] = [Pipes::new(), Pipes::new()];
    run(&mut moved, stage, 25.0, 0.7);
    for pipes in [&mut moved, &mut still] {
        assert!(!pipes.step(stage, 25.0, FRAME_S, true));
    }
    let want = still.draw(WIDE, HIGH, 1.0).vertices.clone();
    assert_eq!(moved.draw(WIDE, HIGH, 1.0).vertices, want);
}

#[test]
fn test_dui10_a_head_that_moves_before_the_session_asks_for_no_frame() {
    let mut pipes = Pipes::new();
    let yaw = |k: usize| 4.0 + (k as f32 * 0.3).sin();
    for k in 0..300 {
        assert!(!pipes.step(Stage::Idle, yaw(k), FRAME_S, false), "{k}");
    }
    // Nor does it once a session is over and its pipes are gone.
    run(&mut pipes, Stage::Running { taken: 9 }, 20.0, 1.0);
    run(&mut pipes, Stage::Idle, 20.0, 4.0);
    for k in 0..300 {
        assert!(!pipes.step(Stage::Idle, yaw(k), FRAME_S, false), "{k}");
    }
    assert!(pipes.draw(WIDE, HIGH, 1.0).indices.is_empty());
}

#[test]
fn test_dui10_no_repaint_needed_means_the_same_picture() {
    for stage in [Stage::Idle, Stage::Refused, Stage::Done] {
        let mut pipes = Pipes::new();
        run(&mut pipes, Stage::Running { taken: 11 }, -20.0, 1.0);
        let mut frames = 0;
        while pipes.step(stage, 12.0, FRAME_S, false) {
            frames += 1;
            assert!(frames < 600, "{stage:?} never comes to rest");
        }
        let last = pipes.draw(WIDE, HIGH, 1.0).vertices.clone();
        assert_eq!(last.is_empty(), stage == Stage::Idle);
        for _ in 0..200 {
            assert!(!pipes.step(stage, 12.0, FRAME_S, false));
        }
        assert_eq!(pipes.draw(WIDE, HIGH, 1.0).vertices, last);
    }
}

/// What the approved fragment shader reads.
struct Look {
    /// Frame pixels.
    heights: [f32; PIPES],
    lights: [f32; PIPES],
    on: f32,
    refused: f32,
    lean: f32,
    /// Way of the sheet of light, 1 when it is gone.
    sheet: f32,
    to_left: bool,
}

fn between(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn blend(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

/// The approved fragment shader for one point of the picture, over a flat colour.
fn approved(x: f32, down: f32, look: &Look, back: [f32; 3]) -> [f32; 3] {
    let (pitch, radius) = (WIDE / 16.0, WIDE / 32.0 - 3.5);
    let (y, v) = (HIGH - down, down / HIGH);
    let side = (x / WIDE - 0.5).abs() * 2.0;
    let q = look.on * (0.10 + 0.42 * between(0.35, 1.0, side)) * (1.0 - 0.5 * v);
    let (mut color, mut alpha) = ([0.02 * q, 0.10 * q, 0.36 * q], q);
    for i in 0..PIPES {
        let (dx, h) = (x - (i as f32 + 0.5) * pitch, look.heights[i]);
        if dx.abs() > pitch * 1.2 || h < 2.0 {
            continue;
        }
        let top = h - radius;
        let d = if y > top { dx.hypot(y - top) } else { dx.abs() } - radius;
        if d >= 0.0 {
            let shadow = between(26.0, 0.0, d) * 0.22 * (h / 120.0).min(1.0);
            color = color.map(|c| c * (1.0 - shadow));
            alpha = alpha * (1.0 - shadow) + shadow;
        }
        let a = between(0.9, -0.9, d);
        if a <= 0.0 {
            continue;
        }
        let n = dx / radius;
        let round = (1.0 - n * n).max(0.0).sqrt();
        let up = 1.0 - v;
        let mut c = blend(
            [0.93, 0.70, 0.89],
            [0.47, 0.44, 0.86],
            between(0.0, 0.55, up + 0.02),
        );
        c = blend(c, [0.0, 0.29, 0.76], between(0.30, 0.95, up));
        let hl = n + 0.44 - look.lean * 0.5;
        let shine = (-hl * hl * 30.0).exp();
        let warm = (-(n - 0.80).powi(2) * 46.0).exp() * 0.26;
        let rim = between(-5.0, -1.0, d) * if y >= top { 0.65 } else { 0.30 };
        let b = y - h * (1.0 - look.lights[i]) * 1.25;
        let light = look.lights[i] * (0.75 * (-b * b / 5200.0).exp() + 0.22);
        let o = a * (0.90 - 0.10 * (y / h.max(1.0)).clamp(0.0, 1.0));
        for k in 0..3 {
            let mut z = c[k] * (0.58 + 0.50 * round);
            z += [0.86, 0.92, 1.0][k] * shine * 0.42 + [0.95, 0.62, 0.86][k] * warm;
            z += (1.0 - z) * rim;
            z += [1.0, 0.90, 0.98][k] * light;
            let wine =
                [0.44, 0.12, 0.28][k] * (0.55 + 0.60 * round) + [0.9, 0.55, 0.68][k] * shine * 0.25;
            z += (wine - z) * look.refused;
            color[k] = color[k] * (1.0 - o) + z * o;
        }
        alpha = alpha * (1.0 - o) + o;
    }
    let way = if look.to_left {
        1.1 - 1.2 * look.sheet
    } else {
        1.2 * look.sheet - 0.1
    };
    let sl = x - way * WIDE + (down - 620.0) * 0.16;
    let behind = if look.to_left { sl } else { -sl };
    let soft = if behind > 0.0 { 26_000.0 } else { 2_600.0 };
    let g = (-sl * sl / soft).exp()
        * 0.34
        * look.on
        * between(1.0, 0.75, look.sheet)
        * between(0.0, 0.12, look.sheet);
    let tint = blend([0.74, 0.84, 1.0], [1.0, 0.82, 0.95], v);
    let alpha = alpha.max(g);
    [0, 1, 2].map(|k| {
        let c = color[k] * (1.0 - g * 0.5) + tint[k] * g;
        (c.min(1.0) + back[k] * (1.0 - alpha)).min(1.0)
    })
}

/// Mean difference with the approved picture, and share of the pixels more than `far` away from it.
fn difference(pipes: &mut Pipes, look: &Look, scale: f32, name: &str) -> (f32, f32) {
    let back = [0.62, 0.66, 0.74];
    let mut canvas = Canvas::new((WIDE * scale) as usize, (HIGH * scale) as usize, back);
    canvas.paint(pipes.draw(WIDE * scale, HIGH * scale, 1.0), 1.0, None);
    canvas.save(name);
    let (mut sum, mut far) = (0.0_f32, 0_usize);
    for y in 0..canvas.height {
        for x in 0..canvas.width {
            let (px, py) = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
            let want = approved(px, py, look, back);
            let got = canvas.at(x, y);
            let gap = [0, 1, 2].map(|k| (got[k].min(1.0) - want[k]).abs());
            sum += gap.iter().sum::<f32>() / 3.0;
            far += usize::from(gap.iter().any(|g| *g > 12.0 / 255.0));
        }
    }
    let pixels = (canvas.width * canvas.height) as f32;
    (sum / pixels, far as f32 / pixels)
}

fn look_of(pipes: &Pipes, yaw: f32) -> Look {
    Look {
        heights: pipes.heights().map(|h| h * HIGH),
        lights: [0.0; PIPES],
        on: 1.0,
        refused: 0.0,
        lean: yaw / 30.0,
        sheet: 1.0,
        to_left: false,
    }
}

#[test]
fn test_dui11_the_picture_is_the_approved_one() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 13 }, 27.0, 7.0);
    let look = look_of(&pipes, 27.0);
    let (mean, far) = difference(&mut pipes, &look, 0.5, "pipes-13");
    assert!(mean < 1.2 / 255.0 && far < 0.01, "{mean} {far}");

    // A sample was taken 14 frames ago: its light climbs and the sheet crosses the picture.
    let mut look = look;
    run(
        &mut pipes,
        Stage::Running { taken: 14 },
        27.0,
        14.0 * FRAME_S,
    );
    look.heights = pipes.heights().map(|h| h * HIGH);
    look.lights[14] = (-2.4 * 14.0 * FRAME_S).exp();
    look.sheet = 14.0 * FRAME_S / 0.55;
    let (mean, far) = difference(&mut pipes, &look, 0.5, "pipes-light");
    assert!(mean < 1.5 / 255.0 && far < 0.01, "{mean} {far}");

    run(&mut pipes, Stage::Refused, -10.0, 8.0);
    let look = Look {
        on: 0.6,
        refused: 1.0,
        ..look_of(&pipes, -10.0)
    };
    let (mean, far) = difference(&mut pipes, &look, 0.5, "pipes-refused");
    assert!(mean < 1.2 / 255.0 && far < 0.01, "{mean} {far}");
}

#[test]
fn test_dui11_a_picture_on_its_way_is_the_approved_one() {
    // All the pipes wait: they are low, and so is their shadow.
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 0 }, 0.0, 6.0);
    let look = look_of(&pipes, 0.0);
    let (mean, far) = difference(&mut pipes, &look, 0.5, "pipes-wait");
    assert!(mean < 1.2 / 255.0 && far < 0.01, "{mean} {far}");

    // A sample was taken 18 frames ago; for the last 8 of them a photo is refused and the head turns.
    run(&mut pipes, Stage::Running { taken: 14 }, 0.0, 6.0);
    run(
        &mut pipes,
        Stage::Running { taken: 15 },
        0.0,
        10.0 * FRAME_S,
    );
    run(&mut pipes, Stage::Refused, 45.0, 8.0 * FRAME_S);
    let eased = |speed: f32| 1.0 - (-speed * 8.0 * FRAME_S).exp();
    let mut look = Look {
        on: 1.0 - 0.4 * eased(3.0),
        refused: eased(7.0),
        sheet: 18.0 * FRAME_S / 0.55,
        ..look_of(&pipes, 45.0 * eased(8.0))
    };
    look.lights[0] = (-2.4 * 18.0 * FRAME_S).exp();
    let (mean, far) = difference(&mut pipes, &look, 0.5, "pipes-refusal");
    assert!(mean < 1.5 / 255.0 && far < 0.01, "{mean} {far}");
}

#[test]
fn test_dui11_the_sides_go_quiet_little_by_little_and_come_back() {
    let mut pipes = Pipes::new();
    let mut quiet = |stage: Stage, seconds: f32, on: f32| {
        run(&mut pipes, stage, 0.0, seconds);
        let mesh = pipes.draw(WIDE, HIGH, 1.0);
        // High on the left side, above every pipe.
        let got = close(mesh, [40.0, 30.0], [1, 1], 1.0, 0.7).at(0, 0);
        let look = Look {
            on,
            ..look_of(&pipes, 0.0)
        };
        let want = approved(40.5, 30.5, &look, [0.7; 3]);
        for k in 0..3 {
            assert!(
                (got[k] - want[k]).abs() < 0.012,
                "{stage:?}: {got:?} {want:?}"
            );
        }
    };
    let waits = Stage::Running { taken: 0 };
    quiet(waits, 0.1, 1.0 - (-0.3_f32).exp());
    quiet(waits, 0.3, 1.0 - (-1.2_f32).exp());
    quiet(waits, 4.0, 1.0);
    quiet(Stage::Refused, 4.0, 0.6);
    quiet(Stage::Done, 6.0, 0.25);
}

/// When the sheet of light passes at three places above the pipes, from left to right, in frames.
fn sheets(pipes: &mut Pipes, frames: usize, taken: impl Fn(usize) -> u8) -> [Vec<usize>; 3] {
    let (mut passed, mut last) = ([const { Vec::new() }; 3], [0.0_f32; 3]);
    let mut rising = [false; 3];
    for frame in 0..frames {
        let stage = Stage::Running {
            taken: taken(frame),
        };
        pipes.step(stage, 0.0, FRAME_S, false);
        let mesh = pipes.draw(WIDE, HIGH, 1.0);
        for (i, x) in [0.12, 0.5, 0.88].into_iter().enumerate() {
            let light = close(mesh, [x * WIDE, 20.0], [1, 1], 1.0, 0.0).at(0, 0)[0];
            if rising[i] && light < last[i] {
                passed[i].push(frame);
            }
            rising[i] = light > last[i].max(0.1);
            last[i] = light;
        }
    }
    passed
}

#[test]
fn test_dui11_samples_that_arrive_together_share_one_sheet_of_light() {
    // The four samples of an angle: on the same frame, one every other frame, one every 0.43 s.
    for (every, count) in [(0, 1), (2, 1), (26, 4)] {
        let mut pipes = Pipes::new();
        run(&mut pipes, Stage::Running { taken: 0 }, 0.0, 3.0);
        let taken = |frame: usize| (frame.checked_div(every).unwrap_or(4) + 1).min(4) as u8;
        let passed = sheets(&mut pipes, 3 * every + 40, taken);
        for place in &passed {
            assert_eq!(place.len(), count, "one every {every} frames: {passed:?}");
        }
    }
}

#[test]
fn test_dui11_no_sheet_of_light_for_more_samples_than_pipes() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 16 }, 0.0, 4.0);
    let passed = sheets(&mut pipes, 90, |_| 200);
    assert!(passed.iter().all(Vec::is_empty), "{passed:?}");
}

#[test]
fn test_dui11_the_sheet_of_light_comes_from_the_side_that_the_head_turns_away_from() {
    for (before, from_the_right) in [(0, false), (4, true), (8, false), (12, false)] {
        let mut pipes = Pipes::new();
        run(&mut pipes, Stage::Running { taken: before }, 0.0, 4.0);
        let [left, middle, right] = sheets(&mut pipes, 40, |_| before + 1);
        assert_eq!([left.len(), middle.len(), right.len()], [1, 1, 1]);
        let order = [left[0] < middle[0], middle[0] < right[0]];
        assert_eq!(order, [!from_the_right; 2], "sample {}", before + 1);
    }
}

#[test]
fn test_dui11_an_edge_fades_over_one_physical_pixel() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 16 }, 0.0, 6.0);
    for (scale, pixels_per_point) in [(0.5, 1.0), (0.5, 2.0), (1.0, 1.0)] {
        // The opacity is what separates the same drawing over black and over white.
        let zoom = scale * pixels_per_point;
        let mesh = pipes.draw(WIDE * scale, HIGH * scale, 1.0 / pixels_per_point);
        // The right side of the fourth pipe, above the head of the fifth one.
        let row = ((HIGH - 700.0) * zoom).floor() / pixels_per_point;
        let edge = ((4.0 * WIDE / 16.0 - 3.5) * zoom).floor() / pixels_per_point;
        let start = edge - 5.0 / pixels_per_point;
        let around = hidden(mesh, [start, row], 11, pixels_per_point);
        let partial = around.iter().filter(|a| **a > 0.5 && **a < 0.8).count();
        assert!(around[0] > 0.8 && around[10] < 0.5, "{around:?}");
        assert!(partial <= 1, "{around:?}");
    }
}

#[test]
fn test_dui11_the_drawing_has_the_round_corners_of_the_picture() {
    // The picture of the design frame, then the one of a full HD window.
    for (width, height, radius) in [(1647.0, 1243.0, 13.0), (1270.0, 953.0, 8.0)] {
        let [mut square, mut round] = [Pipes::new(), Pipes::new()];
        round.round(radius);
        for pipes in [&mut square, &mut round] {
            // The last sample has just come: its sheet of light starts in the corners on the left.
            run(pipes, Stage::Running { taken: 15 }, 0.0, 6.0);
            run(pipes, Stage::Running { taken: 16 }, 0.0, 5.0 * FRAME_S);
        }
        for at in [
            [0.0, 0.0],
            [width - 16.0, 0.0],
            [0.0, height - 16.0],
            [width - 16.0, height - 16.0],
        ] {
            let look = |pipes: &mut Pipes, back: f32| {
                close(pipes.draw(width, height, 1.0), at, [16, 16], 1.0, back)
            };
            let [dark, light] = [0.0, 1.0].map(|back| look(&mut round, back));
            let [whole_dark, whole_light] = [0.0, 1.0].map(|back| look(&mut square, back));
            let (mut gaps, mut edge) = (0.0, 0.0);
            for y in 0..16 {
                for x in 0..16 {
                    // How much of this pixel the picture covers.
                    let place = [at[0] + x as f32 + 0.5, at[1] + y as f32 + 0.5];
                    let side = |p: f32, long: f32| (radius - p.min(long - p)).max(0.0);
                    let away = side(place[0], width).hypot(side(place[1], height)) - radius;
                    let cover = (0.5 - away).clamp(0.0, 1.0);
                    let (got, want) = (dark.at(x, y)[1], whole_dark.at(x, y)[1] * cover);
                    let hides = 1.0 - (light.at(x, y)[1] - got);
                    let whole = 1.0 - (whole_light.at(x, y)[1] - whole_dark.at(x, y)[1]);
                    let gap = (got - want).abs().max((hides - whole * cover).abs());
                    assert!(gap < 0.4, "{place:?}: {gap}");
                    assert!(cover > 0.0 || gap < 0.004, "{place:?} is outside: {hides}");
                    if cover > 0.0 && cover < 1.0 {
                        (gaps, edge) = (gaps + gap, edge + 1.0);
                    }
                }
            }
            assert!(gaps / edge < 0.1, "{at:?}: {}", gaps / edge);
        }
    }
}

#[test]
fn test_dui11_nothing_leaves_the_picture() {
    let mut pipes = Pipes::new();
    for k in 0..240 {
        let stage = match k {
            0..60 => Stage::Running { taken: 8 },
            60..120 => Stage::Refused,
            _ => Stage::Done,
        };
        pipes.step(stage, 45.0, 0.03, false);
        for (w, h) in [(WIDE, HIGH), (640.0, 360.0), (300.0, 900.0)] {
            let mesh = pipes.draw(w, h, 1.0);
            assert!(!mesh.vertices.is_empty());
            for v in &mesh.vertices {
                let inside = (0.0..=w * 1.0001).contains(&v.x) && (0.0..=h * 1.0001).contains(&v.y);
                assert!(inside, "{v:?} in {w} x {h}");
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

fn finite(mesh: &Mesh) -> bool {
    let corners = mesh.vertices.len() as u32;
    mesh.vertices
        .iter()
        .all(|v| v.x.is_finite() && v.y.is_finite())
        && mesh.indices.iter().all(|i| *i < corners)
        && mesh.indices.len().is_multiple_of(3)
}

#[test]
fn test_dui11_any_number_gives_a_finite_picture() {
    let mut pipes = Pipes::new();
    let stages = [
        Stage::Running { taken: 255 },
        Stage::Refused,
        Stage::Done,
        Stage::Idle,
    ];
    for stage in stages {
        for a in STRANGE {
            for b in STRANGE {
                pipes.step(stage, a, b, false);
                assert!(pipes.heights().iter().all(|h| h.is_finite() && *h >= 0.0));
                assert!(finite(pipes.draw(WIDE, HIGH, a)));
                assert!(finite(pipes.draw(a, b, 1.0)));
                assert!(finite(pipes.draw(a, HIGH, b)));
            }
        }
        pipes.step(stage, f32::NAN, f32::NAN, true);
        let mesh = pipes.draw(WIDE, HIGH, 1.0);
        assert!(finite(mesh) && (stage == Stage::Idle || !mesh.indices.is_empty()));
    }
}

#[test]
fn test_dui11_any_radius_keeps_the_drawing_in_the_picture() {
    let mut pipes = Pipes::new();
    run(&mut pipes, Stage::Running { taken: 13 }, 0.0, 1.5);
    for radius in STRANGE.into_iter().chain([13.0, 100.0, 700.0]) {
        pipes.round(radius);
        for (w, h) in [(WIDE, HIGH), (640.0, 360.0), (300.0, 6.0)] {
            let mesh = pipes.draw(w, h, 1.0);
            assert!(finite(mesh) && !mesh.indices.is_empty());
            for v in &mesh.vertices {
                let inside = (0.0..=w * 1.0001).contains(&v.x) && (0.0..=h * 1.0001).contains(&v.y);
                assert!(inside, "{v:?} in {w} x {h}, {radius}");
            }
        }
    }
}

#[test]
fn test_dui11_a_frame_allocates_nothing_after_the_first_one() {
    let place = |m: &Mesh| {
        let v = (m.vertices.as_ptr(), m.vertices.capacity());
        (v, (m.indices.as_ptr(), m.indices.capacity()))
    };
    let mut pipes = Pipes::new();
    pipes.step(Stage::Idle, 0.0, FRAME_S, false);
    let first = place(pipes.draw(WIDE, HIGH, 1.0));
    for k in 0..400_u16 {
        let stage = match k / 100 {
            0 => Stage::Running {
                taken: (k / 8) as u8,
            },
            1 => Stage::Refused,
            2 => Stage::Done,
            _ => Stage::Running { taken: 16 },
        };
        pipes.step(
            stage,
            f32::from(k % 90) - 45.0,
            0.01 + f32::from(k % 5) * 0.01,
            k % 50 == 49,
        );
        let size = 0.3 + f32::from(k % 7) * 0.2;
        pipes.round(f32::from(k % 3) * 8.0);
        let now = place(pipes.draw(WIDE * size, HIGH * size, 1.0 / size));
        assert_eq!(now, first, "frame {k}");
    }
    assert!(!pipes.draw(WIDE, HIGH, 1.0).indices.is_empty());
}

/// Colours of the approved style sheet at `x`, `y` (shares of the box): `[r, g, b]` over an opaque base.
fn sheet_style(x: f32, y: f32, chosen: bool, old: bool) -> [f32; 3] {
    let hex = |c: u32| [c >> 16, c >> 8, c].map(|b| (b & 255) as f32 / 255.0);
    let stops = |t: f32, list: &[(f32, [f32; 4])]| {
        let k = list.iter().position(|s| t < s.0).unwrap_or(list.len());
        if k == 0 || k == list.len() {
            return list[k.min(list.len() - 1)].1;
        }
        let (a, b) = (list[k - 1], list[k]);
        let t = (t - a.0) / (b.0 - a.0);
        [0, 1, 2, 3].map(|i| a.1[i] + (b.1[i] - a.1[i]) * t)
    };
    // Colours of a gradient are mixed premultiplied.
    let glaze = |c: u32, alpha: u32| {
        let a = alpha as f32 / 255.0;
        let c = hex(c);
        [c[0] * a, c[1] * a, c[2] * a, a]
    };
    let solid = |c: u32| glaze(c, 255);
    let none = [0.0; 4];
    let (over, under) = match (chosen, old) {
        (false, _) => (
            [
                (0.14, none),
                (0.27, glaze(0xffffff, 0x80)),
                (0.46, none),
                (1.0, glaze(0x0047bb, 0x1f)),
            ],
            [
                (0.0, solid(0xc9d4fb)),
                (0.60, solid(0xe9e2fa)),
                (1.0, solid(0xf1e4f7)),
            ],
        ),
        (true, false) => (
            [
                (0.12, none),
                (0.26, glaze(0xffffff, 0x59)),
                (0.46, none),
                (1.0, glaze(0x002066, 0x38)),
            ],
            [
                (0.0, solid(0x0047bb)),
                (0.48, solid(0x5d63d6)),
                (1.0, solid(0xc78ade)),
            ],
        ),
        (true, true) => (
            [
                (0.12, none),
                (0.26, glaze(0xffffff, 0x45)),
                (0.46, none),
                (1.0, glaze(0x101820, 0x30)),
            ],
            [
                (0.0, solid(0x55627f)),
                (0.60, solid(0x8b95b3)),
                (1.0, solid(0xb9bfd4)),
            ],
        ),
    };
    let (over, under) = (stops(x, &over), stops(y, &under));
    [0, 1, 2].map(|i| over[i] + under[i] * (1.0 - over[3]))
}

/// Distance to the edge of the approved shape (positive inside), for a point near its border or not.
fn inside(t: &Tube, x: f32, y: f32, inset: f32) -> bool {
    let half = (t.right - t.left) / 2.0 - inset;
    let (x, y) = ((x - (t.left + t.right) / 2.0).abs(), y - t.top - inset);
    let high = t.bottom - t.top - 2.0 * inset;
    let rx = (110.0 * t.scale).min((t.right - t.left) / 2.0) - inset;
    let ry = (110.0 * t.scale).min((t.bottom - t.top) / 2.0) - inset;
    let foot = 9.0 * t.scale - inset;
    if x > half || y < 0.0 || y > high {
        return false;
    }
    let (cx, cy) = (x - (half - rx), ry - y);
    let (bx, by) = (x - (half - foot), y - (high - foot));
    !(cx > 0.0 && cy > 0.0 && (cx / rx).powi(2) + (cy / ry).powi(2) > 1.0)
        && !(bx > 0.0 && by > 0.0 && bx.hypot(by) > foot)
}

#[test]
fn test_dui12_a_profile_pipe_is_the_one_of_the_style_sheet() {
    // One, two, three and five people on the page; full size and half size.
    for (width, high, scale) in [
        (556.0, 371.0, 1.0),
        (178.7, 347.0, 1.0),
        (103.0, 215.0, 1.0),
        (178.7, 237.0, 0.5),
        (218.0, 120.0, 1.0),
    ] {
        for (chosen, old) in [
            (0.0, false),
            (0.0, true),
            (1.0, false),
            (1.0, true),
            (0.4, true),
        ] {
            let t = Tube {
                left: 8.25,
                right: 8.25 + width * scale,
                top: 6.5,
                bottom: 6.5 + high * scale,
                scale,
                chosen,
                old,
            };
            let back = [0.80, 0.80, 0.95];
            let mut canvas = Canvas::new(
                (width * scale) as usize + 20,
                (high * scale) as usize + 20,
                back,
            );
            let mut mesh = Mesh::default();
            tube(&mut mesh, &t, 1.0);
            canvas.paint(&mesh, 1.0, None);
            canvas.save(&format!("tube-{width}-{scale}-{chosen}-{old}"));
            for py in 0..canvas.height {
                for px in 0..canvas.width {
                    let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                    let got = canvas.at(px, py);
                    let near = |d: f32| {
                        [
                            (-1.0, 0.0),
                            (1.0, 0.0),
                            (0.0, -1.0),
                            (0.0, 1.0),
                            (0.7, 0.7),
                            (-0.7, -0.7),
                            (0.7, -0.7),
                            (-0.7, 0.7),
                        ]
                        .map(|(a, b)| inside(&t, x + a * d, y + b * d, 0.0))
                    };
                    let want = if near(1.2).iter().all(|i| !i) {
                        back
                    } else if near(1.5 * scale + 1.2).iter().all(|i| *i) {
                        let (u, v) = ((x - t.left) / (width * scale), (y - t.top) / (high * scale));
                        blend(
                            sheet_style(u, v, false, old),
                            sheet_style(u, v, true, old),
                            chosen,
                        )
                    } else {
                        continue; // the edge itself has its own test
                    };
                    for k in 0..3 {
                        let gap = (got[k] - want[k]).abs() * 255.0;
                        assert!(gap < 3.0, "{t:?} at {x} {y}: {got:?} {want:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn test_dui12_the_edge_of_a_profile_pipe_is_soft_over_one_pixel() {
    let mut mesh = Mesh::default();
    let t = Tube {
        left: 8.25,
        right: 188.25,
        top: 8.25,
        bottom: 356.25,
        scale: 1.0,
        chosen: 0.0,
        old: false,
    };
    tube(&mut mesh, &t, 1.0);
    let near = |a: f32, b: f32| (a - b).abs() < 0.03;
    let side = hidden(&mesh, [6.0, 250.0], 184, 1.0);
    // Three quarters of pixel 8 on the left, a quarter of pixel 188 on the right.
    assert!(near(side[1], 0.0) && near(side[2], 0.75) && near(side[3], 1.0));
    assert!(near(side[181], 1.0) && near(side[182], 0.25) && near(side[183], 0.0));
    let place = |y: f32| hidden(&mesh, [98.0, y], 1, 1.0)[0];
    assert!(near(place(7.0), 0.0) && near(place(8.0), 0.75) && near(place(9.0), 1.0));
    assert!(near(place(355.0), 1.0) && near(place(356.0), 0.25) && near(place(357.0), 0.0));
}

#[test]
fn test_dui12_only_the_quiet_look_has_a_light_outline() {
    let quiet = Tube {
        left: 10.0,
        right: 188.0,
        top: 10.0,
        bottom: 357.0,
        scale: 1.0,
        chosen: 0.0,
        old: false,
    };
    // Row in the straight part: outside, on the outline, inside.
    let colors = |t: &Tube| {
        let mut canvas = Canvas::new(200, 370, [0.0; 3]);
        let mut mesh = Mesh::default();
        tube(&mut mesh, t, 1.0);
        canvas.paint(&mesh, 1.0, None);
        [8, 10, 14].map(|x| canvas.at(x, 250))
    };
    let [outside, line, body] = colors(&quiet);
    assert_eq!(outside[0], 0.0);
    assert!(line[0] > body[0] + 0.03, "{line:?} {body:?}");
    let [_, line, body] = colors(&Tube {
        chosen: 1.0,
        ..quiet
    });
    assert!((line[0] - body[0]).abs() < 0.02, "{line:?} {body:?}");
}

#[test]
fn test_dui12_the_light_outline_is_a_whole_number_of_physical_pixels() {
    // The style sheet asks for 1.5 frame pixels; the approved captures show one physical pixel at the
    // sizes 1 and 0.75.
    for (zoom, wide) in [(0.5, 1), (0.75, 1), (1.0, 1), (1.5, 2), (2.0, 3)] {
        let t = Tube {
            left: 8.0,
            right: 188.0,
            top: 8.0,
            bottom: 356.0,
            scale: 1.0,
            chosen: 0.0,
            old: false,
        };
        let mut mesh = Mesh::default();
        tube(&mut mesh, &t, 1.0 / zoom);
        let mut canvas = Canvas::new((200.0 * zoom) as usize, (370.0 * zoom) as usize, [0.0; 3]);
        canvas.paint(&mesh, zoom, None);
        let side = (8.0 * zoom) as usize;
        let red = |x: usize| canvas.at(x, (250.0 * zoom) as usize)[0];
        let body = red(side + wide + 3);
        assert!(red(side - 1) < 0.001, "{zoom}: {}", red(side - 1));
        for x in side..side + wide {
            assert!(red(x) > body + 0.05, "{zoom}: {} {body}", red(x));
        }
        assert!((red(side + wide) - body).abs() < 0.01, "{zoom}: too wide");
    }
}

#[test]
fn test_dui12_any_number_gives_a_finite_pipe_and_keeps_the_mesh() {
    let mut mesh = Mesh::default();
    for a in STRANGE {
        for b in STRANGE {
            for t in [[a, b, 0.0, 100.0], [0.0, 100.0, a, b], [a, 50.0, b, 50.0]] {
                let [left, right, top, bottom] = t;
                let t = Tube {
                    left,
                    right,
                    top,
                    bottom,
                    scale: b,
                    chosen: a,
                    old: true,
                };
                tube(&mut mesh, &t, a);
                tube(&mut mesh, &Tube { scale: 1.0, ..t }, 1.0);
            }
        }
    }
    assert!(finite(&mesh));
    let before = mesh.vertices.clone();
    let good = Tube {
        left: 0.0,
        right: 90.0,
        top: 0.0,
        bottom: 200.0,
        scale: 0.5,
        chosen: 0.0,
        old: false,
    };
    tube(&mut mesh, &good, 1.0);
    assert!(mesh.vertices.len() > before.len() && mesh.vertices.starts_with(&before));
    assert!(finite(&mesh));
}
