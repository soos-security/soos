//! The padlock of `./setup.sh`: a small character that lives below the page, looks around, takes a
//! few steps, says hello and falls asleep. Same drawings and scenes as `setup.sh` (ADR 2026-12-26
//! "Slats, Pixel Logo and Walking Padlock in `./setup.sh`"). It never covers text and takes no key.

#![allow(
    clippy::arithmetic_side_effects,
    reason = "small counters: a scene, a place below the width of a window, steps that wrap"
)]

use ratatui::buffer::Buffer;

use crate::style::{Look, Tone, BLUE, DOZE, PALE, PINK, WHITE};
use crate::ui::measure;

/// A cell in quarters: upper left 1, upper right 2, lower left 4, lower right 8.
const QUARTERS: [&str; 16] = [
    " ", "▘", "▝", "▀", "▖", "▌", "▞", "▛", "▗", "▚", "▐", "▜", "▄", "▙", "▟", "█",
];
/// Its drawing with the room for a jump, in cells.
const ROOM: (u16, u16) = (8, 4);

/// One drawing and how many steps it stays. The drawing is five signs, as in `setup.sh`: the shackle
/// (c closed, q pressed, o open), the eyes (d at the user, u at the page, l, r, s shut, b none: its
/// back), the arms
/// (= not seen, u up, w one up), the body (t tall, l low), and the height in half rows, below zero
/// when it is partly in the ground.
type Pose = (&'static str, u8);

const COMES_OUT: &[Pose] = &[
    ("cd=t-5", 6),
    ("cd=t-4", 5),
    ("cl=t-2", 7),
    ("cr=t-2", 7),
    ("cd=t-2", 5),
    ("qd=t-3", 2),
    ("cdut2", 2),
    ("cdut1", 1),
    ("qd=l0", 2),
    ("cd=t0", 4),
    ("cdwt0", 2),
    ("cd=t0", 2),
    ("cdwt0", 2),
    ("cd=t0", 2),
    ("cdwt0", 3),
    ("cd=t0", 10),
];
const JOY: &[Pose] = &[
    ("qd=l0", 2),
    ("osut1", 1),
    ("osut2", 2),
    ("osut1", 1),
    ("qd=l0", 2),
    ("osut1", 1),
    ("osut2", 2),
    ("osut1", 1),
    ("qd=l0", 2),
    ("cdut0", 4),
    ("cd=t0", 6),
];
const WORRY: &[Pose] = &[
    ("cu=t0", 12),
    ("qd=l0", 12),
    ("cd=l0", 1),
    ("qd=l0", 1),
    ("cd=l0", 1),
    ("qd=l0", 1),
    ("cd=l0", 1),
    ("qd=l0", 8),
];
/// It starts, and reads the choice.
const READS: &[Pose] = &[("qd=t0", 1), ("cu=t2", 1), ("cu=t0", 14), ("cd=t0", 6)];
const NODS_OFF: &[Pose] = &[
    ("cd=l0", 8),
    ("cs=l0", 5),
    ("qs=l0", 7),
    ("cd=t0", 2),
    ("cr=t0", 3),
    ("cl=t0", 3),
    ("cd=l0", 8),
];
const ASLEEP: &[Pose] = &[("cs=l0", 9), ("qs=l0", 9)];
/// What it does between two walks.
const IDEAS: [&[Pose]; 5] = [
    &[("cu=t0", 9), ("cd=t0", 12)],
    &[
        ("cd=t0", 6),
        ("cdwt0", 2),
        ("cd=t0", 2),
        ("cdwt0", 2),
        ("cd=t0", 12),
    ],
    &[
        ("cd=t0", 8),
        ("qd=t0", 1),
        ("cd=t2", 2),
        ("qd=t0", 1),
        ("cd=t2", 2),
        ("cd=t0", 12),
    ],
    &[("cl=t0", 7), ("cr=t0", 7), ("cd=t0", 10)],
    &[
        ("cd=l0", 12),
        ("qd=l0", 2),
        ("cd=l0", 2),
        ("qd=l0", 2),
        ("cd=l0", 12),
    ],
];
/// It looks where it goes first.
const LOOKS_LEFT: &[Pose] = &[("cl=t0", 3)];
const LOOKS_RIGHT: &[Pose] = &[("cr=t0", 3)];

/// The padlock. A step is a tenth of a second.
#[derive(Debug, Clone)]
pub struct Padlock {
    scene: &'static [Pose],
    held: u8,
    pose: &'static str,
    x: u16,
    goal: u16,
    hop: u8,
    idle: u32,
    ticks: u32,
    ideas: u32,
    chance: u32,
}

impl Padlock {
    /// It has not come out yet. `seed`: any number, so that it is not the same every time.
    pub fn new(seed: u32) -> Self {
        Self {
            scene: COMES_OUT,
            held: 0,
            pose: "cd=t-6",
            x: 0,
            goal: 0,
            hop: 0,
            idle: 0,
            ticks: 0,
            ideas: 0,
            chance: seed | 1,
        }
    }

    fn act(&mut self, scene: &'static [Pose]) {
        self.scene = scene;
        self.held = 0;
        self.goal = self.x;
    }

    /// Something went well.
    pub fn joy(&mut self) {
        self.idle = 0;
        self.act(JOY);
    }

    /// Something did not.
    pub fn worry(&mut self) {
        self.idle = 0;
        self.act(WORRY);
    }

    /// The user types a password: it turns its back.
    pub fn hides(&mut self) {
        self.act(&[]);
        self.pose = "cb=t0";
    }

    /// The user moved to another choice.
    pub fn reads(&mut self) {
        self.idle = 0;
        self.act(READS);
    }

    /// xorshift: enough for a walk.
    fn random(&mut self, below: u32) -> u32 {
        self.chance ^= self.chance << 13;
        self.chance ^= self.chance >> 17;
        self.chance ^= self.chance << 5;
        self.chance % below.max(1)
    }

    fn next_scene(&mut self, last: u16) {
        self.ideas = self.ideas.wrapping_add(1);
        if self.idle > 300 {
            self.act(ASLEEP);
        } else if self.idle > 260 {
            self.act(NODS_OFF);
        } else if self.ideas.is_multiple_of(2) {
            // A walk, away from an edge that is near.
            let steps = u16::try_from(3 + self.random(9)).unwrap_or(3);
            let right = self.x + steps <= last && (self.x < steps || self.random(2) == 0);
            let goal = if right {
                self.x + steps
            } else {
                self.x.saturating_sub(steps)
            };
            self.act(if right { LOOKS_RIGHT } else { LOOKS_LEFT });
            self.goal = goal;
        } else {
            let idea = usize::try_from(self.random(5)).unwrap_or(0);
            self.act(IDEAS.get(idea).copied().unwrap_or(LOOKS_LEFT));
        }
    }

    /// One step, on a page of `width` cells.
    pub fn step(&mut self, width: u16) {
        let last = width.saturating_sub(9);
        self.ticks = self.ticks.wrapping_add(1);
        self.idle = self.idle.saturating_add(1);
        // The window may be smaller than at the last step.
        self.x = self.x.min(last);
        self.goal = self.goal.min(last);
        if self.scene.is_empty() && self.x == self.goal {
            self.next_scene(last);
        }
        if let Some(&(pose, steps)) = self.scene.first() {
            self.hop = 0;
            self.pose = pose;
            self.held += 1;
            if self.held >= steps {
                self.scene = self.scene.get(1..).unwrap_or(&[]);
                self.held = 0;
            }
        } else {
            let right = self.x < self.goal;
            self.pose = match (self.hop % 4, right) {
                (0, true) => "qr=t0",
                (0, false) => "ql=t0",
                (1 | 2, _) => {
                    self.x = if right { self.x + 1 } else { self.x - 1 };
                    if right {
                        "cr=t2"
                    } else {
                        "cl=t2"
                    }
                }
                (_, true) => "cr=t0",
                (_, false) => "cl=t0",
            };
            self.hop = self.hop.wrapping_add(1);
        }
        // It blinks when it stands: it sleeps sitting.
        if self.ticks % 40 < 2 {
            self.pose = match self.pose {
                "cd=t0" | "cu=t0" | "cl=t0" | "cr=t0" => "cs=t0",
                "cdwt0" => "cswt0",
                pose => pose,
            };
        }
    }

    /// Draws it below the page, whose last row is before `below`, when the window has the room.
    pub fn draw(&self, buf: &mut Buffer, look: Look, below: u16) {
        let page = measure(buf.area, look);
        let free = page.rows.saturating_sub(below).min(5);
        if !look.coloured() || page.rows < 20 || page.cols < 60 || free < ROOM.1 {
            return;
        }
        let top = below + free - ROOM.1;
        let art = art(self.pose);
        for y in 0..ROOM.1 {
            for x in 0..ROOM.0 {
                let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| {
                    art.get(usize::from(2 * y + dy))
                        .and_then(|row| row.get(usize::from(2 * x + dx)))
                        .copied()
                        .unwrap_or(b' ')
                });
                if let Some(cell) = buf.cell_mut((page.left + 2 + self.x + x, top + y)) {
                    if four[0] == b'z' {
                        cell.set_symbol("z").set_fg(look.colour(DOZE));
                        continue;
                    }
                    let mut ink = four[0];
                    let mut bits = 0usize;
                    for (i, &part) in four.iter().enumerate() {
                        if part != four[0] {
                            ink = part;
                            bits |= 1 << i;
                        }
                    }
                    cell.set_symbol(QUARTERS.get(bits).copied().unwrap_or(" "))
                        .set_fg(look.colour(tone(ink)))
                        .set_bg(look.colour(tone(four[0])));
                }
            }
        }
    }
}

const fn tone(sign: u8) -> Tone {
    match sign {
        b'P' => PINK,
        b'B' => BLUE,
        b'W' => WHITE,
        b'S' => DOZE,
        _ => PALE,
    }
}

/// The drawing of a pose in quarters of cells: 8 rows of 16. A cell holds two colours only.
fn art(pose: &str) -> [Vec<u8>; 8] {
    let sign = |i: usize| pose.as_bytes().get(i).copied().unwrap_or(b' ');
    let height: i32 = pose.get(4..).and_then(|h| h.parse().ok()).unwrap_or(0);
    let (eyes, nose) = match sign(1) {
        b'l' => ("BWWBWWBB", "BBBPPBBBBB"),
        b'r' => ("BBWWBWWB", "BBBBBPPBBB"),
        b's' => ("BSSBBSSB", "BBBBPPBBBB"),
        // The keyhole.
        b'b' => ("BBBPPBBB", "BBBBPPBBBB"),
        _ => ("BWWBBWWB", "BBBBPPBBBB"),
    };
    let left = if sign(2) == b'u' { 'B' } else { ' ' };
    let right = if matches!(sign(2), b'u' | b'w') {
        'B'
    } else {
        ' '
    };
    let mut lock = vec!["  PPPPPP  ".to_string()];
    if sign(1) == b'u' {
        // It stretches to look up.
        lock.extend([
            " BBBBBBBB ".to_string(),
            format!(" {eyes} "),
            nose.to_string(),
            "BBBBBBBBBB".to_string(),
            " BBBBBBBB ".to_string(),
        ]);
    } else {
        match sign(0) {
            b'c' => lock.push(format!("{left} PP  PP {right}")),
            b'o' => lock.push(format!("{left} PP     {right}")),
            _ => {}
        }
        lock.push(format!("{left}BBBBBBBB{right}"));
        lock.push(format!("B{eyes}B"));
        if sign(3) == b't' {
            lock.extend([nose.to_string(), " BBBBBBBB ".to_string()]);
        } else {
            lock.push("BBBBBBBBBB".to_string());
        }
    }
    let rows = i32::try_from(lock.len()).unwrap_or(0);
    // Its breath, higher with the shackle.
    let breath = match (sign(1), sign(3), sign(0)) {
        (b's', b'l', b'c') => 2,
        (b's', b'l', _) => 4,
        _ => 8,
    };
    std::array::from_fn(|i| {
        let y = i32::try_from(i).unwrap_or(0) - 8 + rows + height;
        let row = usize::try_from(y).ok().and_then(|y| lock.get(y));
        let mut line = format!("  {:<14}", row.map_or("", String::as_str)).into_bytes();
        if i == breath || i == breath + 1 {
            line.truncate(14);
            line.extend(*b"zz");
        }
        line
    })
}
