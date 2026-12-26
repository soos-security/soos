//! The organ pipes: sixteen for the sixteen samples of an enrolment, and one for each person of the
//! Profiles page.

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::paint::{clamp01, finite, mix, mix3, seg, sm, Mesh, Rgb, Spring, Vertex};

/// Samples of an enrolment, four for each of its four angles. Each one has its pipe.
pub const PIPES: usize = 16;
const SAMPLES: u8 = 16;

/// The picture in the design frame, in frame pixels.
const WIDE: f32 = 1647.2;
const HIGH: f32 = 1243.2;
/// Width that one pipe takes, and its radius, in frame pixels.
const PITCH: f32 = 102.95;
const RADIUS: f32 = 47.975;
/// Radius inside the bright rim.
const INNER: f32 = RADIUS - 5.0;

/// The pipes from left to right: height with its sample, height when a photo is refused (frame pixels)
/// and rank of its sample. Straight ahead raises the middle, left and right their own side, chin up the
/// outer ones, so the face stays clear.
const PLACES: [(f32, f32, u8); PIPES] = [
    (1086.24, 70.0, 14),
    (1041.6, 106.0, 12),
    (939.3, 142.0, 7),
    (790.5, 88.0, 6),
    (621.24, 124.0, 5),
    (465.0, 70.0, 4),
    (349.68, 106.0, 2),
    (286.44, 142.0, 0),
    (286.44, 88.0, 1),
    (349.68, 124.0, 3),
    (465.0, 70.0, 8),
    (621.24, 106.0, 9),
    (790.5, 142.0, 10),
    (939.3, 88.0, 11),
    (1041.6, 124.0, 13),
    (1086.24, 70.0, 15),
];

/// Room between the head of a pipe and the face above it, in frame pixels.
const CLEAR: f32 = 12.0;

/// Longest step of time that is played; a longer stall is a pause.
const LONGEST_S: f32 = 0.05;
/// Time between two pipes that stand up, when their samples arrive together.
const APART_S: f32 = 0.09;
/// Time for the sheet of light to cross the picture.
const SHEET_S: f32 = 0.55;
/// The last pipe has left the last chord by then.
const CHORD_END_S: f32 = 1.0;

/// What the enrolment is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Idle,
    /// `taken`: the samples that the session really holds.
    Running {
        taken: u8,
    },
    /// A photo or a screen was shown to the camera.
    Refused,
    Done,
}

#[derive(Clone, Copy, Debug, Default)]
struct Pipe {
    /// Share of the picture height.
    height: Spring,
    /// Light of its sample: 1 when it is taken, then it climbs the pipe and fades.
    light: f32,
}

/// What lies over the whole picture.
#[derive(Clone, Copy, Debug)]
struct Air {
    /// How quiet the sides of the picture are.
    veil: f32,
    /// 1 when a photo is refused.
    wine: f32,
    /// How far the head turns, 1 for 30 degrees.
    lean: f32,
    /// Way of the sheet of light, 1 when it is gone.
    sheet: f32,
    to_left: bool,
}

/// The organ front of the enrolment. Sixteen pipes stand up one by one with the real samples.
#[derive(Debug)]
pub struct Pipes {
    pipes: [Pipe; PIPES],
    heights: [f32; PIPES],
    air: Air,
    /// Radius of the corners of the picture, in points.
    radius: f32,
    /// Left side, right side and lower edge of the face, as shares of the picture.
    face: Option<[f32; 3]>,
    /// Samples whose pipe has been sent up.
    shown: u8,
    /// Time before the next one may be.
    wait: f32,
    /// Phase of the group that waits for its samples.
    breath: f32,
    /// Time since the last chord began.
    chord: f32,
    rows: Vec<f32>,
    mesh: Mesh,
}

impl Default for Pipes {
    fn default() -> Self {
        Self::new()
    }
}

impl Pipes {
    pub fn new() -> Self {
        let mesh = Mesh {
            vertices: Vec::with_capacity(MOST_CORNERS),
            indices: Vec::with_capacity(MOST_CORNERS * 6),
        };
        Self {
            pipes: [Pipe::default(); PIPES],
            heights: [0.0; PIPES],
            air: Air {
                veil: 0.0,
                wine: 0.0,
                lean: 0.0,
                sheet: 1.0,
                to_left: false,
            },
            radius: 0.0,
            face: None,
            shown: 0,
            wait: 0.0,
            breath: 0.0,
            chord: 0.0,
            rows: Vec::with_capacity(MOST_ROWS),
            mesh,
        }
    }

    /// Gives the drawing the round corners of the picture under it: their radius, in points. They are
    /// square until then.
    pub fn round(&mut self, radius: f32) {
        self.radius = finite(radius).max(0.0);
    }

    /// Says where the face is, as shares of the picture: its left side, its right side and its lower edge.
    /// From the next step on, no pipe reaches it.
    pub fn clear(&mut self, face: Option<[f32; 3]>) {
        self.face = face.map(|face| face.map(|side| clamp01(finite(side))));
    }

    /// Highest place that the pipe `i` may take under the face, as a share of the picture height.
    fn most(face: Option<[f32; 3]>, i: usize) -> f32 {
        let axis = (i as f32 + 0.5) * PITCH;
        match face {
            Some([left, right, foot])
                if axis + RADIUS > left * WIDE && axis - RADIUS < right * WIDE =>
            {
                (1.0 - foot - CLEAR / HIGH).max(0.0)
            }
            _ => 1.0,
        }
    }

    /// Moves everything towards `stage`. `yaw`, in degrees, leans the highlight of the pipes. `still`
    /// shows the final state at once. False: the picture stays as it is until something else is asked.
    pub fn step(&mut self, stage: Stage, yaw: f32, dt: f32, still: bool) -> bool {
        let dt = finite(dt).clamp(0.0, LONGEST_S);
        let (taken, veil) = match stage {
            Stage::Idle => (0, 0.0),
            Stage::Running { taken } => (taken.min(SAMPLES), 1.0),
            // A refusal does not say how many samples are left: the next stage does.
            Stage::Refused => (self.shown, 0.6),
            Stage::Done => (SAMPLES, 0.25),
        };
        self.wait = (self.wait - dt).max(0.0);
        if still || taken < self.shown {
            self.shown = taken;
        } else if self.shown < taken && self.wait <= 0.0 {
            self.stand_up();
        }

        let air = &mut self.air;
        air.sheet = (air.sheet + if still { 1.0 } else { dt / SHEET_S }).min(1.0);
        self.breath = (self.breath + dt * 3.1) % TAU;
        let chord = stage == Stage::Done && self.shown == SAMPLES;
        self.chord = match (chord, still) {
            (false, _) => 0.0,
            (true, true) => CHORD_END_S,
            (true, false) => (self.chord + dt).min(CHORD_END_S),
        };

        let mut moving = matches!(stage, Stage::Running { .. }) || air.sheet < 1.0;
        moving |= stage == Stage::Done && self.chord < CHORD_END_S;
        let mut ease = |value: &mut f32, to: f32, speed: f32| {
            *value = to + (*value - to) * (-dt * speed).exp();
            if still || (*value - to).abs() < 0.001 {
                *value = to;
            }
            moving |= *value != to;
        };
        let lean = finite(yaw).clamp(-90.0, 90.0) / 30.0;
        if stage == Stage::Idle && air.veil == 0.0 {
            // Nothing is drawn: a head that moves asks for no frame.
            air.lean = lean;
        }
        ease(&mut air.veil, veil, 3.0);
        ease(&mut air.wine, f32::from(stage == Stage::Refused), 7.0);
        ease(&mut air.lean, lean, 8.0);

        let (stiffness, damping) = if stage == Stage::Done {
            (70.0, 16.0)
        } else {
            (120.0, 15.0)
        };
        let places = self.pipes.iter_mut().zip(&mut self.heights).zip(PLACES);
        for (i, ((pipe, height), (tall, refused, rank))) in places.enumerate() {
            let far = (i as f32 - 7.5).abs();
            let goal = match stage {
                Stage::Idle => 0.0,
                Stage::Refused => refused,
                // The last chord, then the pipes step back and give the picture back.
                Stage::Done if self.chord > 0.55 + far * 0.035 => 92.0 + far * far * 2.1,
                Stage::Done if chord => tall * 1.03,
                _ if rank < self.shown => tall,
                _ if rank / 4 == self.shown / 4 && still => 74.0,
                _ if rank / 4 == self.shown / 4 => 74.0 + 16.0 * (self.breath - far * 0.7).sin(),
                _ => 40.0,
            } / HIGH;
            let most = Self::most(self.face, i);
            let goal = goal.min(most);
            pipe.height.step(goal, stiffness, damping, dt);
            if pipe.height.value > most {
                pipe.height = Spring::at(most);
            }
            pipe.height.value = pipe.height.value.max(0.0);
            pipe.light *= (-dt * 2.4).exp();
            if still || pipe.height.rests_at(goal, 1e-4) {
                pipe.height = Spring::at(goal);
            }
            // A sample that is lost takes its light with it.
            if still || pipe.light < 0.003 || rank >= self.shown {
                pipe.light = 0.0;
            }
            moving |= pipe.height.value != goal || pipe.light > 0.0;
            *height = pipe.height.value;
        }
        moving && !still
    }

    /// Sends up the pipe of the next sample, with its light.
    fn stand_up(&mut self) {
        for (pipe, place) in self.pipes.iter_mut().zip(PLACES) {
            if place.2 == self.shown {
                pipe.light = 1.0;
            }
        }
        // Samples that arrive together share one sheet of light: it is never cut before it begins to fade.
        if self.air.sheet > 0.75 {
            self.air.sheet = 0.0;
            self.air.to_left = self.shown / 4 == 1;
        }
        self.shown = self.shown.saturating_add(1);
        self.wait = APART_S;
    }

    /// Height of each pipe from left to right, as a share of the picture height.
    pub fn heights(&self) -> &[f32; PIPES] {
        &self.heights
    }

    /// The drawing that goes over a picture of `width` x `height` points, 0,0 at its top left. It never
    /// leaves the picture. `pixel` is the size of a physical pixel in points.
    pub fn draw(&mut self, width: f32, height: f32, pixel: f32) -> &Mesh {
        let mesh = &mut self.mesh;
        mesh.clear();
        let sizes = [width, height, pixel];
        if sizes.iter().all(|x| x.is_finite() && *x > 0.0) {
            let unit = width / WIDE;
            let high = height / unit;
            let page = Page {
                air: self.air,
                power: self.air.power(),
                unit,
                high,
                // Wider than this, the fading edge would eat the pipe.
                edge: (pixel / unit).min(10.0) / 2.0,
                // Larger than this, it would reach the next column of the veil.
                radius: (self.radius / unit).min(60.0).min(high / 2.0),
            };
            page.veil(mesh);
            page.sheet(mesh);
            let head = page.head();
            let mut axis = PITCH / 2.0;
            for pipe in self.pipes {
                page.pipe(mesh, pipe, axis, &head, &mut self.rows);
                axis += PITCH;
            }
        }
        mesh
    }
}

impl Air {
    /// How much the picture is dimmed at `x`, `v` being 0 at its top and 1 at its foot.
    fn dim(self, x: f32, v: f32) -> f32 {
        let side = (x / WIDE - 0.5).abs() * 2.0;
        self.veil * (0.10 + 0.42 * sm(0.35, 1.0, side)) * (1.0 - 0.5 * v)
    }

    /// Light of the sheet on its brightest line.
    fn power(self) -> f32 {
        0.34 * self.veil * sm(1.0, 0.75, self.sheet) * sm(0.0, 0.12, self.sheet)
    }

    /// How far `x` lies ahead of the brightest line of the sheet, which leans.
    fn ahead(self, x: f32, v: f32) -> f32 {
        let way = mix(-0.1, 1.1, self.sheet);
        let lean = (v * HIGH - 620.0) * 0.16;
        if self.to_left {
            (1.0 - way) * WIDE - lean - x
        } else {
            x - way * WIDE + lean
        }
    }
}

/// Fall of the light of the sheet: sharp ahead of its brightest line, trailing behind it.
fn fall(ahead: f32) -> f32 {
    let soft = if ahead > 0.0 { 2_600.0 } else { 26_000.0 };
    (-ahead * ahead / soft).exp()
}

fn sheet_color(v: f32) -> Rgb {
    mix3([0.74, 0.84, 1.0], [1.0, 0.82, 0.95], v)
}

/// Where a round corner turns, as shares of its radius: one column for every 11.25 degrees.
pub(crate) const TURNS: [f32; 8] = [0.019, 0.076, 0.169, 0.293, 0.444, 0.617, 0.805, 1.0];

/// Distance from one side of a picture to the arc of its round corner, at `x` from the other side. `out`
/// moves the arc outwards.
pub(crate) fn notch(x: f32, radius: f32, out: f32) -> f32 {
    let (across, arc) = (radius - x, radius + out);
    if across <= 0.0 {
        return 0.0;
    }
    (radius - (arc * arc - across * across).max(0.0).sqrt()).max(0.0)
}

/// `a` with `k` times `b` added.
pub(crate) fn plus(a: Rgb, b: Rgb, k: f32) -> Rgb {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

/// Bytes of a colour already multiplied by its alpha. It may be stronger than its alpha: the rest is
/// light added to the picture.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast from f32 to u8 stops at 0 and 255"
)]
pub(crate) fn bytes(color: Rgb, alpha: f32) -> [u8; 4] {
    [color[0], color[1], color[2], alpha].map(|x| (x * 255.0 + 0.5) as u8)
}

/// Joins the corners added since `first`, rows of `across` corners, with two triangles for each cell.
pub(crate) fn cells(mesh: &mut Mesh, first: usize, across: usize) {
    let end = mesh.vertices.len().saturating_sub(across);
    for row in (first..end).step_by(across.max(1)) {
        for corner in row..row.saturating_add(across).saturating_sub(1) {
            let a = u32::try_from(corner).unwrap_or(u32::MAX);
            let c = u32::try_from(corner.saturating_add(across)).unwrap_or(u32::MAX);
            let (b, d) = (a.saturating_add(1), c.saturating_add(1));
            mesh.indices.extend_from_slice(&[a, b, c, c, b, d]);
        }
    }
}

/// One corner of the pattern that every pipe repeats, around the centre of its round head.
#[derive(Clone, Copy, Debug, Default)]
struct Knot {
    x: f32,
    y: f32,
    /// Distance to the centre in the round head, to the axis in the straight body.
    ring: f32,
    /// Share of the colour of the pipe, and light added to it.
    shade: f32,
    glow: Rgb,
    /// What the pipe and its shadow cover here.
    body: f32,
    shadow: f32,
}

/// Rings of the shadow, of the fading edge and of the bright rim, on each side of a pipe.
const RINGS: usize = 9;
/// Columns between the rims, as shares of the radius: some stay, the others follow the highlight. Drawn
/// with straight lines between them, the light is within 5 steps of 255 of its curve.
const FIXED: [f32; 8] = [-0.75, -0.57, -0.11, 0.22, 0.53, 0.61, 0.765, 0.825];
const SHINE: [f32; 7] = [-0.273, -0.152, -0.076, 0.0, 0.076, 0.152, 0.273];
const CORE: usize = FIXED.len() + SHINE.len();
const ACROSS: usize = 2 * RINGS + CORE;
/// Rows of the round head, from its top to the shoulder.
const HEAD: usize = 13;
/// Rows of the straight body: steps of the gradient, and places around the light that climbs.
const STEPS: u8 = 12;
const CLIMB: [f32; 11] = [
    -150.0, -105.0, -72.0, -45.0, -22.0, 0.0, 22.0, 45.0, 72.0, 105.0, 150.0,
];
const MOST_ROWS: usize = 2 + STEPS as usize + CLIMB.len();
const MOST_CORNERS: usize = 650 + PIPES * (HEAD + MOST_ROWS) * ACROSS;

/// The round head from its top to the shoulder, then one row of the straight body.
type Head = [[Knot; ACROSS]; HEAD + 1];

/// One frame of the picture of the enrolment. Lengths are in frame pixels, upwards from its foot.
#[derive(Clone, Copy)]
struct Page {
    air: Air,
    /// Light of the sheet in this frame.
    power: f32,
    /// Points in a frame pixel.
    unit: f32,
    /// Height of the picture.
    high: f32,
    /// Half a physical pixel.
    edge: f32,
    /// Radius of the corners of the picture.
    radius: f32,
}

impl Page {
    fn corner(self, x: f32, y: f32, color: Rgb, alpha: f32) -> Vertex {
        let down = self.high - y.max(0.0).min(self.high);
        Vertex {
            x: finite(x.clamp(0.0, WIDE) * self.unit),
            y: finite(down * self.unit),
            color: bytes(color, alpha),
            ..Vertex::default()
        }
    }

    /// Keeps a corner of the drawing inside the round corners of the picture, or `out` outside their arc.
    fn trimmed(self, corner: Vertex, out: f32) -> Vertex {
        let x = corner.x / self.unit;
        let cut = notch(x.min(WIDE - x), self.radius, out);
        let y = corner
            .y
            .max(cut * self.unit)
            .min((self.high - cut) * self.unit);
        Vertex {
            y: finite(y),
            ..corner
        }
    }

    /// The picture goes quieter on its sides while someone enrols.
    fn veil(self, mesh: &mut Mesh) {
        /// Where the light bends on each side, 1 being the border of the picture and 0 its middle.
        const SIDES: [f32; 8] = [0.92, 0.84, 0.76, 0.67, 0.59, 0.51, 0.43, 0.35];
        const COLUMNS: usize = 2 * (1 + TURNS.len() + SIDES.len()) + 1;
        if self.air.veil <= 0.0 {
            return;
        }
        let turns = TURNS.map(|turn| turn * self.radius);
        let sides = SIDES.map(|side| (1.0 - side) / 2.0 * WIDE);
        let left = [0.0].into_iter().chain(turns).chain(sides);
        let right = left.clone().rev().map(|x| WIDE - x);
        let columns = left.chain([WIDE / 2.0]).chain(right);
        let first = mesh.vertices.len();
        // The first and the last row fade out over the round corners, and take no place elsewhere.
        for (v, on, out) in [
            (0.0, 0.0, self.edge),
            (0.0, 1.0, -self.edge),
            (0.25, 1.0, -self.edge),
            (0.5, 1.0, -self.edge),
            (0.75, 1.0, -self.edge),
            (1.0, 1.0, -self.edge),
            (1.0, 0.0, self.edge),
        ] {
            mesh.vertices.extend(columns.clone().map(|x| {
                let dim = self.air.dim(x, v) * on;
                let color = plus([0.0; 3], [0.02, 0.10, 0.36], dim);
                self.trimmed(self.corner(x, (1.0 - v) * self.high, color, dim), out)
            }));
        }
        cells(mesh, first, COLUMNS);
    }

    /// The sheet of light on the picture. The pipes stand before it and carry their own share of it.
    fn sheet(self, mesh: &mut Mesh) {
        const AHEAD: [f32; 12] = [
            -400.0, -300.0, -220.0, -150.0, -80.0, 0.0, 14.0, 30.0, 48.0, 70.0, 95.0, 130.0,
        ];
        if self.power <= 0.0 {
            return;
        }
        let top = [0.0]
            .into_iter()
            .chain(TURNS.map(|turn| turn * self.radius / self.high));
        let rows = top
            .clone()
            .chain([0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875]);
        let first = mesh.vertices.len();
        for v in rows.chain(top.rev().map(|v| 1.0 - v)) {
            // The round corners narrow the first and the last rows.
            let cut = notch(v.min(1.0 - v) * self.high, self.radius, -self.edge);
            // Distance ahead of the left border; it grows to the left when the sheet comes from the right.
            let border = self.air.ahead(0.0, v);
            mesh.vertices.extend(AHEAD.map(|ahead| {
                let x = if self.air.to_left {
                    border - ahead
                } else {
                    ahead - border
                };
                let x = x.max(cut).min(WIDE - cut);
                let light = self.power * fall(self.air.ahead(x, v));
                // It hides the picture only where it is stronger than the veil. Elsewhere it adds to it.
                let dim = self.air.dim(x, v);
                let cover = (light - dim).max(0.0) / (1.0 - dim);
                let color = plus([0.0; 3], sheet_color(v), light);
                self.corner(x, (1.0 - v) * self.high, color, cover)
            }));
        }
        cells(mesh, first, AHEAD.len());
    }

    /// The pattern of the pipes in this frame.
    fn head(self) -> Head {
        let edge = self.edge;
        let rings = [26.0, 20.8, 5.2, edge, -edge, -1.0, -1.8, -4.2, -5.0]
            .map(|out: f32| RADIUS + if out < 0.0 { out.min(-edge) } else { out });
        let mut core = [0.0; CORE];
        let peak = self.air.lean * 0.5 - 0.44;
        let columns = FIXED.into_iter().chain(SHINE.map(|n| peak + n));
        for (x, n) in core.iter_mut().zip(columns) {
            *x = n * RADIUS;
        }
        core.sort_unstable_by(f32::total_cmp);

        let mut rows = [[Knot::default(); ACROSS]; HEAD + 1];
        for (k, row) in rows.iter_mut().enumerate() {
            let turn = k as f32 * FRAC_PI_2 / (HEAD - 1) as f32;
            let (sin, cos, rim) = if k == HEAD {
                (1.0, 0.0, 0.30)
            } else {
                (turn.sin(), turn.cos(), 0.65)
            };
            let half = INNER * sin;
            let left = rings.iter().map(|ring| (-ring * sin, *ring));
            let middle = core.iter().map(|x| (x.max(-half).min(half), INNER));
            let right = rings.iter().rev().map(|ring| (ring * sin, *ring));
            for (knot, (x, ring)) in row.iter_mut().zip(left.chain(middle).chain(right)) {
                *knot = self.knot(x, ring * cos, ring, rim);
            }
        }
        rows
    }

    /// The light on a pipe at one corner. `rim`: how white its edge is.
    fn knot(self, x: f32, y: f32, ring: f32, rim: f32) -> Knot {
        let out = ring - RADIUS;
        let n = x / RADIUS;
        let round = (1.0 - n * n).max(0.0).sqrt();
        let shine = n + 0.44 - self.air.lean * 0.5;
        let shine = (-shine * shine * 30.0).exp();
        let warm = (-(n - 0.80) * (n - 0.80) * 46.0).exp();
        let white = sm(-5.0, -1.0, out) * rim;
        let keep = (1.0 - white) * (1.0 - self.air.wine);

        let glow = [white * (1.0 - self.air.wine); 3];
        let glow = plus(glow, [0.86, 0.92, 1.0], shine * 0.42 * keep);
        let glow = plus(glow, [0.95, 0.62, 0.86], warm * 0.26 * keep);
        let glow = plus(
            glow,
            [0.44, 0.12, 0.28],
            (0.55 + 0.60 * round) * self.air.wine,
        );
        Knot {
            x,
            y,
            ring,
            shade: (0.58 + 0.50 * round) * keep,
            glow: plus(glow, [0.9, 0.55, 0.68], shine * 0.25 * self.air.wine),
            body: f32::from(out < 0.0),
            shadow: if out < 0.0 { 0.0 } else { sm(26.0, 0.0, out) },
        }
    }

    fn pipe(self, mesh: &mut Mesh, pipe: Pipe, axis: f32, head: &Head, rows: &mut Vec<f32>) {
        let real = pipe.height.value * HIGH;
        if real < 2.0 {
            return;
        }
        let first = mesh.vertices.len();
        let tall = pipe.height.value * self.high;
        let shoulder = tall - RADIUS;
        let dark = 0.22 * (real / 120.0).min(1.0);
        // Centre of the light: it climbs as it fades, and leaves by the head.
        let light = tall * (1.0 - pipe.light) * 1.25;
        let spread = self.high / HIGH;
        rows.clear();
        if shoulder > 0.0 {
            let steps = (1..=STEPS).map(|k| f32::from(k) / f32::from(STEPS) * self.high);
            let climb = CLIMB.iter().map(|y| light + y * spread);
            rows.extend(climb.filter(|_| pipe.light > 0.0).chain(steps));
            rows.retain(|y| *y > 0.0 && *y < shoulder);
            rows.extend([0.0, shoulder]);
            rows.sort_unstable_by(|a, b| b.total_cmp(a));
        }

        let round = head.iter().take(HEAD).map(|knots| (knots, shoulder));
        let straight = head
            .iter()
            .skip(HEAD)
            .flat_map(|knots| rows.iter().map(move |y| (knots, *y)));
        for (knots, base) in round.chain(straight) {
            let y = (base + knots[ACROSS / 2].y).max(0.0);
            let up = y / self.high;
            let tint = mix3(
                [0.93, 0.70, 0.89],
                [0.47, 0.44, 0.86],
                sm(0.0, 0.55, up + 0.02),
            );
            let tint = mix3(tint, [0.0, 0.29, 0.76], sm(0.30, 0.95, up));
            let climb = (y - light) / spread;
            let climb = pipe.light * (0.75 * (-climb * climb / 5_200.0).exp() + 0.22);
            let climb = climb * (1.0 - self.air.wine);
            let cover = 0.90 - 0.10 * clamp01(y / tall);
            let corners = knots.iter().map(|knot| {
                let (mut x, mut y) = (knot.x, base + knot.y);
                if y < 0.0 {
                    // The foot of the picture cuts the round head.
                    let half = (knot.ring * knot.ring - base * base).max(0.0).sqrt();
                    (x, y) = (x.max(-half).min(half), 0.0);
                }
                let color = plus(knot.glow, tint, knot.shade);
                let color = plus(color, [1.0, 0.90, 0.98], climb);
                let cover = cover * knot.body;
                (
                    axis + x,
                    y,
                    plus([0.0; 3], color, cover),
                    cover + dark * knot.shadow,
                )
            });

            let v = 1.0 - up;
            let ahead = self.air.ahead(axis, v);
            if self.power <= 0.0 || !(-480.0..210.0).contains(&ahead) {
                let corners = corners.map(|(x, y, color, alpha)| self.corner(x, y, color, alpha));
                mesh.vertices.extend(corners);
                continue;
            }
            let dim = self.air.dim(axis, v);
            mesh.vertices.extend(corners.map(|(x, y, color, alpha)| {
                let light = self.power * fall(self.air.ahead(x, v));
                // The sheet is already on the picture behind: what covers it must take its place.
                let under = 1.0 - light.max(dim);
                let left = ((1.0 - dim) * (1.0 - alpha)).min(1.0 - light);
                let alpha = 1.0 - left / under;
                let color = plus([0.0; 3], color, 1.0 - light / 2.0);
                self.corner(x, y, plus(color, sheet_color(v), light * alpha), alpha)
            }));
        }
        if !(PITCH..WIDE - PITCH).contains(&axis) {
            // The first and the last pipe stand in a round corner. Their foot fades out over it.
            let foot = mesh.vertices.len().saturating_sub(ACROSS);
            for corner in mesh.vertices.iter_mut().skip(first) {
                *corner = self.trimmed(*corner, -self.edge);
            }
            mesh.vertices.extend_from_within(foot..);
            for corner in mesh.vertices.iter_mut().rev().take(ACROSS) {
                let clear = Vertex {
                    y: self.high * self.unit,
                    color: [0; 4],
                    ..*corner
                };
                *corner = self.trimmed(clear, self.edge);
            }
        }
        cells(mesh, first, ACROSS);
    }
}

/// One pipe of the Profiles page, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tube {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// Points in a pixel of the design frame: the round corners and the outline have their own size.
    pub scale: f32,
    /// 0 is the quiet look, 1 the look of the person that is selected.
    pub chosen: f32,
    /// The profile was made with an older model: selected, it is grey.
    pub old: bool,
}

/// Colours of a tube: a glaze from left to right (premultiplied) over a gradient from top to foot.
struct Look {
    glaze: [(f32, [f32; 4]); 4],
    body: [(f32, Rgb); 3],
}

const NONE: [f32; 4] = [0.0; 4];
const QUIET: Look = Look {
    glaze: [
        (0.14, NONE),
        (0.27, [0.502, 0.502, 0.502, 0.502]),
        (0.46, NONE),
        (1.0, [0.0, 0.0338, 0.0892, 0.1216]),
    ],
    body: [
        (0.0, [0.788, 0.831, 0.984]),
        (0.60, [0.914, 0.886, 0.980]),
        (1.0, [0.945, 0.894, 0.969]),
    ],
};
const CHOSEN: Look = Look {
    glaze: [
        (0.12, NONE),
        (0.26, [0.349, 0.349, 0.349, 0.349]),
        (0.46, NONE),
        (1.0, [0.0, 0.0276, 0.0878, 0.2196]),
    ],
    body: [
        (0.0, [0.0, 0.278, 0.733]),
        (0.48, [0.365, 0.388, 0.839]),
        (1.0, [0.780, 0.541, 0.871]),
    ],
};
const OLD: Look = Look {
    glaze: [
        (0.12, NONE),
        (0.26, [0.2706, 0.2706, 0.2706, 0.2706]),
        (0.46, NONE),
        (1.0, [0.0118, 0.0177, 0.0236, 0.1882]),
    ],
    body: [
        (0.0, [0.333, 0.384, 0.498]),
        (0.60, [0.545, 0.584, 0.702]),
        (1.0, [0.725, 0.749, 0.831]),
    ],
};

/// The colour at `t` of a list of places and colours in order.
fn stops<const N: usize>(list: &[(f32, [f32; N])], t: f32) -> [f32; N] {
    let mut out = list.first().map_or([0.0; N], |stop| stop.1);
    for (from, to) in list.iter().zip(list.iter().skip(1)) {
        for (a, b) in out.iter_mut().zip(to.1) {
            *a = mix(*a, b, seg(t, from.0, to.0));
        }
    }
    out
}

impl Look {
    /// `x` and `y` are shares of the width and of the height.
    fn at(&self, x: f32, y: f32) -> Rgb {
        let [r, g, b, a] = stops(&self.glaze, x);
        plus([r, g, b], stops(&self.body, y), 1.0 - a)
    }
}

/// Adds one pipe of the Profiles page to `mesh`. `pixel` is the size of a physical pixel in points: sides
/// placed on whole pixels are sharp.
pub fn tube(mesh: &mut Mesh, tube: &Tube, pixel: f32) {
    /// Where the glaze bends, and corners between, from left to right.
    const COLUMNS: [f32; 9] = [0.12, 0.14, 0.20, 0.26, 0.27, 0.36, 0.46, 0.64, 0.82];
    /// The bends of the glaze again, as distances from the middle, for the flat edges.
    const BENDS: [f32; 5] = [0.04, 0.23, 0.24, 0.36, 0.38];
    /// Corners across the edge and the outline.
    const RIM: usize = 4;
    const CORNERS: usize = 2 * RIM + COLUMNS.len();
    let (width, height) = (tube.right - tube.left, tube.bottom - tube.top);
    let sizes = [width, height, pixel, tube.scale];
    if !sizes.iter().all(|x| x.is_finite() && *x > 0.0) {
        return;
    }
    let half = width / 2.0;
    // The style sheet asks for a radius of 110 frame pixels at the top, at most half of each side, and
    // for 9 at the foot.
    let (rx, ry) = (
        (110.0 * tube.scale).min(half),
        (110.0 * tube.scale).min(height / 2.0),
    );
    let foot = (9.0 * tube.scale).min(half).min(height / 2.0);

    // The right half of the outline, from the middle of the top to the middle of the foot: place and
    // outward direction.
    let quarter = |k: u8, of: u8| (f32::from(k) / f32::from(of) * FRAC_PI_2).sin_cos();
    let flat = |limit: f32| move |bend: &f32| (bend * width).min(limit);
    let top = BENDS
        .iter()
        .map(flat(half - rx))
        .map(|x| (x, 0.0, (0.0, -1.0)));
    let round = (0..=12).map(|k| {
        let (sin, cos) = quarter(k, 12);
        let long = (sin * ry).hypot(cos * rx).max(f32::MIN_POSITIVE);
        let out = (sin * ry / long, -cos * rx / long);
        (half - rx + rx * sin, ry - ry * cos, out)
    });
    let side = [0.40, 0.48, 0.60, 0.80].map(|share| {
        (
            half,
            (share * height).max(ry).min(height - foot),
            (1.0, 0.0),
        )
    });
    let corner = (0..=4).map(|k| {
        let (sin, cos) = quarter(k, 4);
        (
            half - foot + foot * cos,
            height - foot + foot * sin,
            (cos, sin),
        )
    });
    let base = BENDS
        .iter()
        .rev()
        .map(flat(half - foot))
        .map(|x| (x, height, (0.0, 1.0)));
    let outline = [(0.0, 0.0, (0.0, -1.0))]
        .into_iter()
        .chain(top)
        .chain(round)
        .chain(side);
    let outline = outline
        .chain(corner)
        .chain(base)
        .chain([(0.0, height, (0.0, 1.0))]);

    // The light outline lies inside the edge: 1.5 frame pixels, rounded down to whole physical pixels, one
    // at least, so that it is as sharp on every side.
    let line = (1.5 * tube.scale / pixel).floor().max(1.0) * pixel;
    let edge = pixel / 2.0;
    let depths: [_; RIM] = [
        (-edge, 0.0, 0.0),
        (edge, 1.0, 0.702),
        (line - edge, 1.0, 0.702),
        (line + edge, 1.0, 0.0),
    ];
    let selected = if tube.old { &OLD } else { &CHOSEN };
    let first = mesh.vertices.len();
    for (x, y, out) in outline {
        let place = |depth: f32| (x - out.0 * depth, y - out.1 * depth);
        let (inner, level) = place(line + edge);
        let right = depths.iter().rev().map(|(depth, body, white)| {
            let (x, y) = place(*depth);
            (x, y, *body, *white)
        });
        let left = right
            .clone()
            .rev()
            .map(|(x, y, body, white)| (-x, y, body, white));
        let inside = COLUMNS.iter().map(|share| {
            let x = (share * width - half).max(-inner).min(inner);
            (x, level, 1.0, 0.0)
        });
        for (x, y, body, white) in left.chain(inside).chain(right) {
            let (u, v) = ((x + half) / width, y / height);
            let quiet = mix3(QUIET.at(u, v), [1.0; 3], white);
            let color = mix3(quiet, selected.at(u, v), clamp01(tube.chosen));
            mesh.corner(
                tube.left + half + x,
                tube.top + y,
                bytes(plus([0.0; 3], color, body), body),
            );
        }
    }
    cells(mesh, first, CORNERS);
}
