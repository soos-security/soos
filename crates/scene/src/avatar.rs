//! The head: it replays the pose of the person in front of the camera, inside an instrument that shows the
//! three angles.
//!
//! The mesh is `assets/head.bin`, made by `tools/head.mjs`. A frame turns it, drops the faces that look away
//! and paints the others from the farthest to the nearest. The light depends on the material and on the
//! turned normal only, so it is a small table of lit discs; the colour of a corner multiplies the table and
//! holds what its place on the head changes: occlusion, cheeks, shade of the hair.

use crate::paint::{clamp01, finite, mix, mix3, rgba, seg, sm, smooth, Mesh, Rgb, Vertex, BLUE};
use std::f32::consts::PI;

static ASSET: &[u8] = include_bytes!("../assets/head.bin");

type Vec3 = [f32; 3];
type Vec2 = [f32; 2];

/// Degrees, as the analysis gives them: yaw to the right of the picture, pitch downwards, roll clockwise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
}

/// Where the head is drawn, in points: its middle, one unit of the model (the head is about two high), one
/// physical pixel. `built` is the part already built, `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub pixel: f32,
    pub built: f32,
}

/// Furthest turn the mesh is made for, in degrees.
const LIMIT: Pose = Pose {
    yaw: 60.0,
    pitch: 45.0,
    roll: 45.0,
};
/// How fast the head follows a person, and how fast it turns back to the front without one, per second.
const FOLLOW: f32 = 16.0;
const RETURN: f32 = 5.0;
/// The head turns round this point. Its lowest part turns less, as if a neck held it: not at all at the
/// first height, fully from the second one up.
const PIVOT: Vec3 = [0.0, -0.62, -0.22];
const HELD: Vec2 = [-1.3, -0.5];
/// Height of the eyes; the lids close onto it.
const EYE_LINE: f32 = 0.03;
/// Light perspective: a point at depth `z` looks `1 / (1 - DEEP z)` times larger.
const DEEP: f32 = 0.09;
/// The two rhythms of the blink (period and start, seconds), when both start again together, how long a
/// blink lasts.
const BLINKS: [Vec2; 2] = [[4.7, 0.3], [7.9, 3.1]];
const BLINK_CYCLE_S: f32 = 371.3;
const BLINK_S: f32 = 0.19;
/// Instrument: half length in radians, steps and radius of the ring round the neck (yaw), of the arc on the
/// right (pitch) and of the arc above (roll); half width of the bands; how much the ring leans.
const ARCS: [(f32, u8, f32); 3] = [(PI, 72, 1.12), (0.75, 24, 1.30), (0.62, 20, 1.22)];
const BAND: f32 = 0.021;
const RING_LEAN: f32 = 0.30;
/// A head being built: height of the level at the start and at the end, how far its light reaches, half
/// thickness of the lines over it.
const LEVEL: Vec2 = [-1.12, 1.22];
const REACH: f32 = 0.4;
const LINE: f32 = 0.085 / 18.0;

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where a point of the turned head is on the screen.
fn project(view: &View, [x, y, z]: Vec3) -> Vec2 {
    let k = view.scale / (1.0 - DEEP * z);
    [view.x + x * k, view.y - y * k]
}

/// How open the eyes are.
fn lids(clock: f32) -> f32 {
    BLINKS.iter().fold(1.0, |open: f32, [period, start]| {
        let shut = ((clock + start) % period) / BLINK_S;
        if shut < 1.0 {
            open.min(1.0 - (PI * shut).sin())
        } else {
            open
        }
    })
}

/// The light of the level on a height `far` from it.
fn glow(far: f32) -> f32 {
    (-22.0 * far.abs()).exp()
}
const GLOW: Rgb = [0.95, 0.75, 1.0];
/// From here on the light of the level is about one step of colour.
const DIM: f32 = 0.24;

/// Turns by yaw, then pitch, then roll. `held` is the share of the turn that a height takes.
struct Turn([Vec3; 3]);

impl Turn {
    fn new(pose: Pose) -> Self {
        let (sa, ca) = pose.yaw.to_radians().sin_cos();
        let (sb, cb) = pose.pitch.to_radians().sin_cos();
        let (sc, cc) = pose.roll.to_radians().sin_cos();
        let (x, y) = ([ca, 0.0, sa], [sb * sa, cb, -sb * ca]);
        let row = |p: f32, q: f32| {
            [
                p * x[0] + q * y[0],
                p * x[1] + q * y[1],
                p * x[2] + q * y[2],
            ]
        };
        Self([row(cc, sc), row(-sc, cc), [-cb * sa, sb, cb * ca]])
    }

    fn normal(&self, n: Vec3, held: f32) -> Vec3 {
        let [x, y, z] = self.0;
        mix3(n, [dot(x, n), dot(y, n), dot(z, n)], held)
    }

    fn point(&self, p: Vec3, held: f32) -> Vec3 {
        let [x, y, z] = self.normal([p[0] - PIVOT[0], p[1] - PIVOT[1], p[2] - PIVOT[2]], 1.0);
        mix3(p, [x + PIVOT[0], y + PIVOT[1], z + PIVOT[2]], held)
    }
}

/* ---------- light ---------- */

/// What a part is made of.
struct Stuff {
    /// Its disc in the light table.
    disc: usize,
    /// Its lightest colour.
    base: Rgb,
    /// Strength and sharpness of the shine.
    shine: Vec2,
    /// Least slope towards the viewer: at the outline a pixel shows an average, not the last ray of light,
    /// and a thin part averages more.
    edge: f32,
    /// Sorted as if it were this much nearer, because it lies on larger faces of the skin.
    lift: f32,
}

const HAIR: Rgb = [0.16, 0.44, 0.93];
const HAIR_LOW: Rgb = [0.02, 0.24, 0.72];
const CHEEK: Rgb = [0.97, 0.60, 0.80];
const SKIN: u8 = 0;
const EYE: u8 = 3;
/// Skin, hair, brows, eyes, mouth, glasses, as the asset numbers them.
const STUFF: [Stuff; 6] = [
    stuff(0, [0.985, 0.875, 0.945], [0.10, 22.0], 0.15, 0.0),
    stuff(1, HAIR, [0.20, 16.0], 0.15, 0.0),
    stuff(1, HAIR, [0.20, 16.0], 0.3, 0.1),
    stuff(2, [0.02, 0.09, 0.30], [0.90, 90.0], 0.3, 0.1),
    stuff(3, [0.80, 0.27, 0.56], [0.10, 22.0], 0.3, 0.1),
    stuff(4, [0.03, 0.13, 0.44], [0.55, 60.0], 0.3, 0.14),
];
const DISCS: usize = 5;
/// The same as `lift` for the strips where skin and hair meet.
const SEAM: f32 = 0.05;

const fn stuff(disc: usize, base: Rgb, shine: Vec2, edge: f32, lift: f32) -> Stuff {
    Stuff {
        disc,
        base,
        shine,
        edge,
        lift,
    }
}

/// Light on one normal, for each colour channel: `base * (l[0] + open * l[1]) + l[2] + open * l[3]`, where
/// `open` is how much of the sky the place sees.
type Light = [[f32; 4]; 3];

fn light(n: Vec3, stuff: &Stuff) -> Light {
    // Unit vectors: towards the lamp, half way between the lamp and the viewer, the two lights from behind.
    const LAMP: Vec3 = [-0.42025, 0.60036, 0.68041];
    const HALF: Vec3 = [-0.22924, 0.32748, 0.91663];
    const PINK_SIDE: Vec3 = [0.96663, 0.13181, -0.21969];
    const BLUE_SIDE: Vec3 = [-0.94737, 0.05263, -0.31579];
    let wrap = sm(-0.55, 0.95, dot(n, LAMP));
    let up = n[1] * 0.5 + 0.5;
    let shine = dot(n, HALF).max(0.0).powf(stuff.shine[1]) * stuff.shine[0];
    let edge = (1.0 - clamp01(n[2])).powf(2.4);
    let pink = dot(n, PINK_SIDE).max(0.0) * 0.75 * edge;
    let blue = dot(n, BLUE_SIDE).max(0.0) * 0.55 * edge;
    // Light carried through the skin.
    let (deep, blush) = if stuff.disc == 0 {
        (
            1.0 - wrap,
            sm(0.0, 0.4, wrap) * smooth(seg(wrap, 0.85, 0.3)),
        )
    } else {
        (0.0, 0.0)
    };
    [
        // Sky from below and from above, lamp, through the skin (2), lights from behind (2).
        [0.60, 1.0, 1.0, 0.17, 0.22, 0.98, 0.40],
        [0.62, 0.97, 0.985, 0.07, 0.05, 0.60, 0.62],
        [0.86, 1.0, 0.97, 0.12, 0.10, 0.86, 1.0],
    ]
    .map(|[low, high, lamp, dark, red, right, left]| {
        let (sky, lamp) = (mix(low, high, up), lamp * wrap * 0.52);
        let rim = right * pink + left * blue;
        [
            sky * 0.34 + lamp * 0.45 + dark * deep + red * blush,
            sky * 0.24 + lamp * 0.55,
            shine + rim * 0.4,
            rim * 0.6,
        ]
    })
}

fn tone(light: &Light, base: Rgb, open: f32) -> Rgb {
    let mut tone = base;
    for (c, l) in tone.iter_mut().zip(light) {
        *c = clamp01(*c * (l[0] + open * l[1]) + l[2] + open * l[3]);
    }
    tone
}

/// `n`, turned back towards the viewer until its slope is `least`.
fn seen(n: Vec3, least: f32) -> Vec3 {
    if n[2] >= least {
        return n;
    }
    let k = ((1.0 - least * least) / (n[0] * n[0] + n[1] * n[1]).max(1e-9)).sqrt();
    [n[0] * k, n[1] * k, least]
}

/// The half ball of the normals that look at the viewer, laid flat in a disc of radius 1. Equal areas stay
/// equal: the light changes fast near the outline and needs the room there.
fn flat(n: Vec3) -> Vec2 {
    let k = 1.0 / (1.0 + n[2]).sqrt();
    [n[0] * k, n[1] * k]
}

/// The normal laid at one place of the disc; around it, the one of its edge.
fn round(x: f32, y: f32) -> Vec3 {
    let r = x * x + y * y;
    let k = if r > 1.0 {
        1.0 / r.sqrt()
    } else {
        (2.0 - r).sqrt()
    };
    [x * k, y * k, (1.0 - r).max(0.0)]
}

/// The table of lights: one disc for each material, side by side, then a ramp: the light of the level.
pub const LIGHT_SIZE: [usize; 2] = [512, 102];
/// Pixels from one disc to the next, and radius of a disc. The colour of its edge goes on around it, so
/// filtering never mixes two discs.
const CELL: f32 = 102.0;
const RADIUS: f32 = 48.0;

/// Where a place of a disc is in the table, `0.0..=1.0`.
fn place(disc: usize, [x, y]: Vec2) -> Vec2 {
    [
        ((disc as f32 + 0.5) * CELL + x * RADIUS) / LIGHT_SIZE[0] as f32,
        (0.5 * CELL - y * RADIUS) / LIGHT_SIZE[1] as f32,
    ]
}

/// Where the light of the level is in the table, for a height `far` under it.
fn ramp(far: f32) -> Vec2 {
    let long = LIGHT_SIZE[1] as f32 - 1.0;
    let row = (far / REACH).min(1.0) * long + 0.5;
    [1.0 - 1.0 / LIGHT_SIZE[0] as f32, row / LIGHT_SIZE[1] as f32]
}

/// The table, opaque, row by row from the top. Its first pixel is white: a corner without a texture keeps
/// its own colour.
pub fn light_table() -> Vec<[u8; 4]> {
    let [width, height] = LIGHT_SIZE;
    let mut table = Vec::with_capacity(width.saturating_mul(height));
    for y in 0..height {
        for x in 0..width {
            let disc = STUFF.iter().find(|s| s.disc == x / (CELL as usize));
            let color = match disc {
                _ if x == 0 && y == 0 => [1.0; 3],
                Some(s) => {
                    let left = x as f32 + 0.5 - (s.disc as f32 + 0.5) * CELL;
                    let n = round(left / RADIUS, (0.5 * CELL - y as f32 - 0.5) / RADIUS);
                    tone(&light(n, s), s.base, 1.0)
                }
                None => [glow(REACH * y as f32 / (height as f32 - 1.0)); 3],
            };
            table.push(rgba(color, 1.0));
        }
    }
    table
}

/// Steps of [`Shares`] along one side of a disc.
const GRID: usize = 32;

/// [`Light`] divided by the colour of the table, for a grid of normals on each disc. With it, `tone` gives
/// what the colour of a corner has to be, without lighting the corner again at each frame.
struct Shares(Vec<Light>);

impl Shares {
    fn new() -> Self {
        let side = |k: usize| 2.0 * k as f32 / (GRID as f32 - 1.0) - 1.0;
        let mut all = Vec::with_capacity(DISCS * GRID * GRID);
        for disc in 0..DISCS {
            for (y, x) in (0..GRID).flat_map(|y| (0..GRID).map(move |x| (side(y), side(x)))) {
                let Some(stuff) = STUFF.iter().find(|s| s.disc == disc) else {
                    continue;
                };
                let mut light = light(round(x, y), stuff);
                let full = tone(&light, stuff.base, 1.0);
                for (channel, full) in light.iter_mut().zip(full) {
                    *channel = channel.map(|l| l / full.max(1e-3));
                }
                all.push(light);
            }
        }
        Self(all)
    }

    fn at(&self, disc: usize, [x, y]: Vec2) -> Light {
        let cell = |k: f32| {
            let k = (clamp01(k * 0.5 + 0.5) * (GRID as f32 - 1.0)).min(GRID as f32 - 1.001);
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "limited to the grid on the line above"
            )]
            let whole = k as usize;
            (whole, k - whole as f32)
        };
        let ((x, dx), (y, dy)) = (cell(x), cell(y));
        let row = |y: usize| {
            let first = disc
                .saturating_mul(GRID)
                .saturating_add(y)
                .saturating_mul(GRID)
                .saturating_add(x);
            match self.0.get(first..).and_then(|rest| rest.first_chunk()) {
                Some([a, b]) => blend(a, b, dx),
                None => Light::default(),
            }
        };
        blend(&row(y), &row(y.saturating_add(1)), dy)
    }
}

fn blend(a: &Light, b: &Light, k: f32) -> Light {
    let mut out = *a;
    for (a, b) in out.as_flattened_mut().iter_mut().zip(b.as_flattened()) {
        *a = mix(*a, *b, k);
    }
    out
}

/* ---------- the mesh ---------- */

struct Point {
    at: Vec3,
    held: f32,
    eye: bool,
}

/// A point seen from one material. Where skin and hair meet, a point has two corners.
struct Corner {
    point: u16,
    kind: u8,
    normal: Vec3,
    held: f32,
    base: Rgb,
    open: f32,
}

struct Face {
    corners: [u16; 3],
    points: [u16; 3],
    kind: u8,
}

/// An edge, its two points and its two faces. The points follow each other counter-clockwise on the first
/// face, clockwise on the second.
struct Edge {
    points: [u16; 2],
    faces: [u16; 2],
    corners: [[u16; 2]; 2],
}

/// A place of a horizontal line round the head; `joined` when the line comes from the mark before.
struct Mark {
    at: Vec3,
    normal: Vec3,
    held: f32,
    joined: bool,
}

#[derive(Default)]
struct Head {
    points: Vec<Point>,
    corners: Vec<Corner>,
    faces: Vec<Face>,
    edges: Vec<Edge>,
    marks: Vec<Mark>,
}

/// Takes `count` records of `N` bytes from the front.
fn take<'a, const N: usize>(bytes: &mut &'a [u8], count: [u8; 2]) -> Option<&'a [[u8; N]]> {
    let size = usize::from(u16::from_le_bytes(count)).checked_mul(N)?;
    let (mine, rest) = bytes.split_at_checked(size)?;
    *bytes = rest;
    Some(mine.as_chunks().0)
}

fn units([a, b, c, d, e, f]: [u8; 6]) -> Vec3 {
    [[a, b], [c, d], [e, f]].map(|n| f32::from(i16::from_le_bytes(n)) / 16384.0)
}

fn direction(n: [u8; 3]) -> Vec3 {
    n.map(|n| f32::from(n.cast_signed()) / 127.0)
}

fn held(height: f32) -> f32 {
    sm(HELD[0], HELD[1], height)
}

impl Head {
    /// Reads the asset; `None` when a number in it points outside.
    fn read(bytes: &[u8]) -> Option<Self> {
        let (&[p0, p1, c0, c1, f0, f1, m0, m1], mut rest) = bytes.split_first_chunk()?;
        let mut head = Self::default();
        for &place in take::<6>(&mut rest, [p0, p1])? {
            let at = units(place);
            head.points.push(Point {
                at,
                held: held(at[1]),
                eye: false,
            });
        }
        for &[p0, p1, x, y, z, open, kind, _] in take::<8>(&mut rest, [c0, c1])? {
            let point = u16::from_le_bytes([p0, p1]);
            let place = head.points.get_mut(usize::from(point))?;
            place.eye |= kind == EYE;
            head.corners.push(Corner {
                point,
                kind,
                normal: direction([x, y, z]),
                held: place.held,
                base: base(kind, STUFF.get(usize::from(kind))?.base, place.at),
                open: f32::from(open) / 255.0,
            });
        }
        for &[a, b, c, d, e, f] in take::<6>(&mut rest, [f0, f1])? {
            let corners = [[a, b], [c, d], [e, f]].map(u16::from_le_bytes);
            let [Some(p), Some(q), Some(r)] = corners.map(|c| head.corners.get(usize::from(c)))
            else {
                return None;
            };
            head.faces.push(Face {
                corners,
                points: [p.point, q.point, r.point],
                kind: p.kind,
            });
        }
        for &[a, b, c, d, e, f, x, y, z, joined] in take::<10>(&mut rest, [m0, m1])? {
            let at = units([a, b, c, d, e, f]);
            head.marks.push(Mark {
                at,
                normal: direction([x, y, z]),
                held: held(at[1]),
                joined: joined == 1,
            });
        }
        head.edges = edges(&head.faces);
        Some(head)
    }
}

/// The colour a material has at one place of the head.
fn base(kind: u8, base: Rgb, [x, y, z]: Vec3) -> Rgb {
    if kind == SKIN && z >= 0.2 {
        let (dx, dy) = ((x.abs() - 0.36) / 0.15, (y + 0.215) / 0.105);
        mix3(base, CHEEK, 0.55 * (-dx * dx - dy * dy).exp())
    } else if base == HAIR {
        mix3(HAIR_LOW, HAIR, sm(0.1, 1.05, y))
    } else {
        base
    }
}

fn edges(faces: &[Face]) -> Vec<Edge> {
    let mut halves = Vec::with_capacity(faces.len().saturating_mul(3));
    for (n, f) in (0_u16..).zip(faces) {
        let ([a, b, c], [p, q, r]) = (f.corners, f.points);
        for (from, to, p, q) in [(a, b, p, q), (b, c, q, r), (c, a, r, p)] {
            halves.push(([p.min(q), p.max(q)], p > q, n, [from, to]));
        }
    }
    halves.sort_unstable();
    halves
        .chunk_by(|a, b| a.0 == b.0)
        .filter_map(|pair| match *pair {
            [(points, false, f, first), (_, true, g, [to, from])] => Some(Edge {
                points,
                faces: [f, g],
                corners: [first, [from, to]],
            }),
            _ => None,
        })
        .collect()
}

/* ---------- one frame ---------- */

/// A point on the screen.
#[derive(Clone, Copy, Default)]
struct Spot {
    x: f32,
    y: f32,
    /// Depth, growing towards the viewer.
    z: f32,
    /// Height on the head itself, before it turns.
    height: f32,
    /// Way out of the outline, one pixel long, and how many edges of the outline meet here.
    out: Vec2,
    edges: f32,
}

/// A strip that fades out along an edge.
struct Fringe {
    depth: f32,
    corners: [u16; 2],
    /// Way out of the edge; `None` on the outline, where each point has its own.
    out: Option<Vec2>,
}

/// A triangle and its step of depth.
struct Piece {
    level: u16,
    corners: [u32; 3],
}

/// Two sides of a band and the light between them.
struct Rib {
    sides: [Vec2; 2],
    depth: f32,
    color: Rgb,
    alpha: f32,
}

/// How a face looks in this frame.
#[derive(Clone, Copy, Default)]
struct Look {
    front: bool,
    depth: f32,
}

/// Steps of depth, and how many there are in one unit of the model.
const LEVELS: usize = 4096;
const FINE: f32 = 1024.0;
/// No corner in the mesh yet.
const NONE: u32 = u32::MAX;

/// Buffers of one frame, kept for the next one.
struct Sheet {
    spots: Vec<Spot>,
    looks: Vec<Look>,
    /// Number of each corner in the mesh.
    shown: Vec<u32>,
    lit: Vec<u32>,
    fringes: Vec<Fringe>,
    pieces: Vec<Piece>,
    tally: Vec<u32>,
    mesh: Mesh,
}

fn between(a: Vertex, b: Vertex, k: f32) -> Vertex {
    let mut color = a.color;
    for (a, b) in color.iter_mut().zip(b.color) {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between two bytes"
        )]
        let mixed = mix(f32::from(*a), f32::from(b), clamp01(k)) as u8;
        *a = mixed;
    }
    Vertex {
        x: mix(a.x, b.x, k),
        y: mix(a.y, b.y, k),
        u: mix(a.u, b.u, k),
        v: mix(a.v, b.v, k),
        color,
    }
}

impl Sheet {
    fn new(head: &Head) -> Self {
        Self {
            spots: vec![Spot::default(); head.points.len()],
            looks: vec![Look::default(); head.faces.len()],
            shown: vec![NONE; head.corners.len()],
            lit: vec![NONE; head.corners.len()],
            fringes: Vec::with_capacity(head.edges.len()),
            pieces: Vec::with_capacity(40_000),
            tally: vec![0; LEVELS],
            mesh: Mesh {
                vertices: Vec::with_capacity(40_000),
                indices: Vec::with_capacity(120_000),
            },
        }
    }

    fn spot(&self, point: u16) -> Spot {
        self.spots
            .get(usize::from(point))
            .copied()
            .unwrap_or_default()
    }

    fn vertex(&self, number: u32) -> Vertex {
        self.mesh
            .vertices
            .get(number as usize)
            .copied()
            .unwrap_or_default()
    }

    fn add(&mut self, vertex: Vertex) -> u32 {
        let number = self.mesh.corner(vertex.x, vertex.y, vertex.color);
        if let Some(last) = self.mesh.vertices.last_mut() {
            (last.u, last.v) = (vertex.u, vertex.v);
        }
        number
    }

    fn piece(&mut self, depth: f32, corners: [u32; 3]) {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "limited to the number of levels just before the cast"
        )]
        let level = (depth * FINE + LEVELS as f32 / 2.0).clamp(0.0, LEVELS as f32 - 1.0) as u16;
        self.pieces.push(Piece { level, corners });
    }

    /// Places the points and finds the faces that look at the viewer.
    fn turn(&mut self, head: &Head, view: &View, turn: &Turn, open: f32) {
        for (spot, p) in self.spots.iter_mut().zip(&head.points) {
            let mut at = p.at;
            if p.eye {
                at[1] = EYE_LINE + (at[1] - EYE_LINE) * mix(0.12, 1.0, open);
            }
            let to = turn.point(at, p.held);
            let [x, y] = project(view, to);
            *spot = Spot {
                x,
                y,
                z: to[2],
                height: at[1],
                ..Spot::default()
            };
        }
        for (look, f) in self.looks.iter_mut().zip(&head.faces) {
            let [a, b, c] = f
                .points
                .map(|p| self.spots.get(usize::from(p)).copied().unwrap_or_default());
            let lift = STUFF.get(usize::from(f.kind)).map_or(0.0, |s| s.lift);
            *look = Look {
                front: (b.x - a.x) * (c.y - a.y) < (c.x - a.x) * (b.y - a.y),
                depth: (a.z + b.z + c.z) / 3.0 + lift,
            };
        }
    }

    /// Finds the outline, moves it half a pixel inwards and notes the strips that fade over the pixel
    /// astride it: the edge is smooth and stays where it is. The seam of skin and hair fades both ways.
    fn outline(&mut self, head: &Head, pixel: f32) {
        self.fringes.clear();
        for e in &head.edges {
            let [f, g] = e
                .faces
                .map(|f| self.looks.get(usize::from(f)).copied().unwrap_or_default());
            let [first, second] = e.corners;
            let seam = f.front && g.front && first != second;
            if f.front == g.front && !seam {
                continue;
            }
            let [a, b] = e.points.map(|p| self.spot(p));
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let long = (dx * dx + dy * dy).sqrt().max(1e-9);
            // Out of the first face, where the second one is.
            let out = [-dy / long, dx / long];
            if seam {
                for (corners, side) in [(first, pixel / 2.0), (second, -pixel / 2.0)] {
                    self.fringes.push(Fringe {
                        depth: f.depth.max(g.depth) + SEAM,
                        corners,
                        out: Some([out[0] * side, out[1] * side]),
                    });
                }
                continue;
            }
            let (corners, side) = if f.front {
                (first, 1.0)
            } else {
                (second, -1.0)
            };
            for p in e.points {
                if let Some(spot) = self.spots.get_mut(usize::from(p)) {
                    spot.out = [spot.out[0] + out[0] * side, spot.out[1] + out[1] * side];
                    spot.edges += 1.0;
                }
            }
            self.fringes.push(Fringe {
                depth: if f.front { f.depth } else { g.depth },
                corners,
                out: None,
            });
        }
        for spot in self.spots.iter_mut().filter(|s| s.edges > 0.0) {
            // The sum of the ways out of `n` edges, made long enough to clear them all by one pixel.
            let [x, y] = spot.out;
            let k = pixel * spot.edges / (x * x + y * y).max(spot.edges * spot.edges / 4.0);
            spot.out = [x * k, y * k];
            spot.x -= spot.out[0] / 2.0;
            spot.y -= spot.out[1] / 2.0;
        }
    }

    /// Puts a corner in the mesh the first time a face needs it. The inside of the head shows the same
    /// materials from behind, in the shade.
    fn corner(&mut self, scene: &Scene<'_>, number: u16, inside: bool) -> u32 {
        let number = usize::from(number);
        let Some(c) = scene.head.corners.get(number) else {
            return 0;
        };
        let Some(stuff) = STUFF.get(usize::from(c.kind)) else {
            return 0;
        };
        match self.shown.get(number) {
            Some(&shown) if shown != NONE => return shown,
            _ => {}
        }
        let n = scene.turn.normal(c.normal, c.held);
        let (side, open) = if inside { (-1.0, 0.1) } else { (1.0, c.open) };
        let k = side / dot(n, n).sqrt().max(1e-6);
        let n = flat(seen([n[0] * k, n[1] * k, n[2] * k], stuff.edge));
        let [u, v] = place(stuff.disc, n);
        let Spot { x, y, .. } = self.spot(c.point);
        let color = rgba(tone(&scene.shares.at(stuff.disc, n), c.base, open), 1.0);
        let shown = self.add(Vertex { x, y, u, v, color });
        if let Some(slot) = self.shown.get_mut(number) {
            *slot = shown;
        }
        shown
    }

    fn quad(&mut self, depth: f32, [a, b, c, d]: [u32; 4]) {
        self.piece(depth, [a, b, c]);
        self.piece(depth, [c, b, d]);
    }

    /// The faces that look at the viewer.
    fn faces(&mut self, scene: &Scene<'_>) {
        self.shown.fill(NONE);
        self.lit.fill(NONE);
        let whole = scene.level == f32::INFINITY;
        for (n, f) in scene.head.faces.iter().enumerate() {
            let look = self.looks.get(n).copied().unwrap_or_default();
            if !look.front {
                continue;
            }
            if whole {
                let corners = f.corners.map(|c| self.corner(scene, c, false));
                self.piece(look.depth, corners);
                continue;
            }
            let heights = f.points.map(|p| self.spot(p).height);
            if heights.iter().any(|&h| h < scene.level) {
                let corners = f.corners.map(|c| self.corner(scene, c, false));
                self.raise(scene, look.depth, f, corners, heights);
            }
        }
    }

    /// The inside of the far wall of a head being built, where it shows through the opening at the level.
    fn inside(&mut self, scene: &Scene<'_>) {
        // Lowest place of the opening on the screen, measured along the head: a circle wider than the head.
        let rise = |x: f32, y: f32| x * scene.up[0] + y * scene.up[1];
        let sill = (0..12_u8)
            .map(|n| {
                let (sin, cos) = (f32::from(n) * PI / 6.0).sin_cos();
                let [x, y] = project(
                    &scene.view,
                    scene.turn.point([sin, scene.level, cos], held(scene.level)),
                );
                rise(x, y)
            })
            .fold(f32::INFINITY, f32::min);
        for (n, f) in scene.head.faces.iter().enumerate() {
            let look = self.looks.get(n).copied().unwrap_or_default();
            if look.front {
                continue;
            }
            let spots = f.points.map(|p| self.spot(p));
            let shows = |s: &Spot| rise(s.x, s.y) > sill;
            if spots.iter().any(shows) && spots.iter().any(|s| s.height < scene.level) {
                let corners = f.corners.map(|c| self.corner(scene, c, true));
                self.raise(scene, look.depth, f, corners, spots.map(|s| s.height));
            }
        }
    }

    /// The light of the level on a corner under it, made once like the corner itself.
    fn lit(&mut self, number: u16, shown: u32, far: f32) -> u32 {
        let number = usize::from(number);
        match self.lit.get(number) {
            Some(&lit) if lit != NONE => return lit,
            _ => {}
        }
        let lit = self.add(shine(self.vertex(shown), far));
        if let Some(slot) = self.lit.get_mut(number) {
            *slot = lit;
        }
        lit
    }

    /// A face of a head being built: the part under the level, the light of the level on it, and the soft
    /// edge at the level.
    fn raise(
        &mut self,
        scene: &Scene<'_>,
        depth: f32,
        face: &Face,
        shown: [u32; 3],
        heights: [f32; 3],
    ) {
        let level = scene.level;
        let ([h, i, j], [a, b, c], [p, q, r]) = (heights, face.corners, shown);
        let high = h.max(i).max(j);
        if high <= level {
            self.piece(depth, shown);
            if high > level - DIM {
                let lit = [(a, p, h), (b, q, i), (c, r, j)]
                    .map(|(n, shown, h)| self.lit(n, shown, level - h));
                self.piece(depth, lit);
            }
            return;
        }
        let own = [(h, p), (i, q), (j, r)].map(|(h, v)| (h, self.vertex(v)));
        for face in [own, own.map(|(h, v)| (h, shine(v, level - h)))] {
            let [a, b, c] = face;
            let mut ring = [None; 4];
            let mut cuts = [None; 2];
            let (mut next, mut cut) = (ring.iter_mut(), cuts.iter_mut());
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if p.0 <= level {
                    if let Some(slot) = next.next() {
                        *slot = Some(self.add(p.1));
                    }
                }
                if (p.0 <= level) != (q.0 <= level) {
                    let edge = between(p.1, q.1, (level - p.0) / (q.0 - p.0));
                    if let (Some(slot), Some(cut)) = (next.next(), cut.next()) {
                        *slot = Some(self.add(edge));
                        *cut = Some(edge);
                    }
                }
            }
            if let [Some(a), Some(b), Some(c), d] = ring {
                self.piece(depth, [a, b, c]);
                if let Some(d) = d {
                    self.piece(depth, [a, c, d]);
                }
            }
            if let ([Some(a), Some(b)], true) = (cuts, own == face) {
                let [x, y] = scene.up;
                let quad = [
                    (a, [255; 4], 0.0),
                    (b, [255; 4], 0.0),
                    (a, [0; 4], 1.0),
                    (b, [0; 4], 1.0),
                ]
                .map(|(v, color, k)| self.mesh.corner(v.x + x * k, v.y + y * k, color));
                self.quad(depth, quad);
            }
        }
    }

    /// The soft edges of the outline and of the seams, as far as the head is built.
    fn strips(&mut self, scene: &Scene<'_>) {
        let level = scene.level;
        for n in 0..self.fringes.len() {
            let Some(&Fringe {
                depth,
                corners,
                out,
            }) = self.fringes.get(n)
            else {
                continue;
            };
            let spots = corners.map(|c| {
                let point = scene.head.corners.get(usize::from(c)).map(|c| c.point);
                self.spot(point.unwrap_or_default())
            });
            let [h, i] = spots.map(|s| s.height);
            if h >= level && i >= level {
                continue;
            }
            let [a, b] = corners.map(|c| {
                let shown = self.corner(scene, c, false);
                let mut near = self.vertex(shown);
                if out.is_some() {
                    near.color = near.color.map(|c| c / 2);
                }
                near
            });
            let [c, d] = [(a, spots[0]), (b, spots[1])].map(|(near, spot)| {
                let [x, y] = out.unwrap_or(spot.out);
                Vertex {
                    x: near.x + x,
                    y: near.y + y,
                    color: [0; 4],
                    ..near
                }
            });
            // An end over the level comes down to it.
            let k = seg(level, h, i);
            let quad = if h > level {
                [between(a, b, k), b, between(c, d, k), d]
            } else if i > level {
                [a, between(a, b, k), c, between(c, d, k)]
            } else {
                [a, b, c, d]
            };
            let numbers = quad.map(|v| self.add(v));
            self.quad(depth, numbers);
            let ([a, b, c, d], h, i) = (quad, level - h.min(level), level - i.min(level));
            if h.min(i) < DIM {
                let numbers =
                    [(a, h), (b, i), (c, h), (d, i)].map(|(v, far)| self.add(shine(v, far)));
                self.quad(depth, numbers);
            }
        }
    }

    /// Adds a cross-section to a band with soft edges and paints the band since the one before.
    fn rib(&mut self, last: &mut Option<([u32; 4], f32)>, pixel: f32, rib: &Rib) {
        let [a, b] = rib.sides;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let wide = (dx * dx + dy * dy).sqrt().max(1e-6);
        let color = rgba(rib.color, rib.alpha * (wide / pixel.max(1e-6)).min(1.0));
        let (out, into) = (pixel / 2.0 / wide, pixel.min(wide) / 2.0 / wide);
        let row = [
            (a, -out, [0; 4]),
            (a, into, color),
            (b, -into, color),
            (b, out, [0; 4]),
        ]
        .map(|(p, k, color)| self.mesh.corner(p[0] + dx * k, p[1] + dy * k, color));
        if let Some((before, depth)) = last.replace((row, rib.depth)) {
            let depth = (depth + rib.depth) / 2.0;
            let ([a, b, c, d], [e, f, g, h]) = (before, row);
            for quad in [[a, b, e, f], [b, c, f, g], [c, d, g, h]] {
                self.quad(depth, quad);
            }
        }
    }

    /// The part that is not built yet: horizontal lines where the head looks at the viewer.
    fn lines(&mut self, scene: &Scene<'_>) {
        let &Scene {
            view,
            ref turn,
            level,
            ..
        } = scene;
        let [x, y, z] = turn.normal([0.0, LINE, 0.0], 1.0);
        let mut last = None;
        let mut before = ([0.0; 3], 0.0);
        for m in scene.head.marks.iter().filter(|m| m.at[1] > level) {
            if !m.joined {
                last = None;
            }
            let here = (turn.point(m.at, m.held), turn.normal(m.normal, m.held)[2]);
            let color = mix3(BLUE, [0.55, 0.42, 0.85], clamp01(m.at[1] * 0.5 + 0.5));
            let light = glow(m.at[1] - level);
            let color = [
                color[0] + GLOW[0] * light,
                color[1] + GLOW[1] * light,
                color[2] + GLOW[2] * light,
            ];
            let rib = |p: Vec3| Rib {
                sides: [
                    project(&view, [p[0] - x, p[1] - y, p[2] - z]),
                    project(&view, [p[0] + x, p[1] + y, p[2] + z]),
                ],
                depth: p[2],
                color,
                alpha: 1.0,
            };
            if m.joined && (before.1 > 0.0) != (here.1 > 0.0) {
                let edge = mix3(before.0, here.0, before.1 / (before.1 - here.1));
                self.rib(&mut last, view.pixel, &rib(edge));
            }
            if here.1 > 0.0 {
                self.rib(&mut last, view.pixel, &rib(here.0));
            } else {
                last = None;
            }
            before = here;
        }
    }

    /// The ring and the two arcs: pale, blue from zero to the angle that is drawn, with a tick at the angle.
    fn instrument(&mut self, view: &View, pose: Pose) {
        let angles = [pose.yaw, pose.pitch, pose.roll].map(f32::to_radians);
        for (number, (angle, (half, steps, radius))) in angles.into_iter().zip(ARCS).enumerate() {
            let closed = number == 0;
            // One pixel along the arc.
            let thin = (view.pixel / (view.scale * radius).max(1e-6)).min(0.03);
            let place = |a: f32, side: f32| {
                let (sin, cos) = a.sin_cos();
                let (wide, high) = (radius + side * BAND, side * BAND);
                match number {
                    0 => {
                        let (lean, up) = RING_LEAN.sin_cos();
                        let z = radius * cos;
                        [
                            radius * sin,
                            high * up - z * lean - 0.80,
                            high * lean + z * up,
                        ]
                    }
                    1 => [wide * cos, -wide * sin, 0.0],
                    _ => [wide * sin, wide * cos, 0.0],
                }
            };
            // Even steps, and the places where the colour changes.
            let end = half + thin / 2.0;
            let marks = [
                -end,
                thin - end,
                end - thin,
                end,
                -thin / 2.0,
                thin / 2.0,
                angle - 0.055,
                angle - 0.035,
                angle + 0.035,
                angle + 0.055,
            ];
            let even = (0..=steps).map(|n| half * (2.0 * f32::from(n) / f32::from(steps) - 1.0));
            let most = if closed { half } else { end };
            let mut stops = [most; 90];
            for (stop, a) in stops.iter_mut().zip(even.chain(marks)) {
                *stop = a.clamp(-most, most);
            }
            stops.sort_unstable_by(f32::total_cmp);
            let mut last = None;
            for a in stops {
                let inside =
                    ((a - angle.min(0.0)) / thin + 0.5).min((angle.max(0.0) - a) / thin + 0.5);
                let tick = smooth(seg((a - angle).abs(), 0.055, 0.035));
                let blue = clamp01(inside).max(tick);
                let edge = if closed {
                    1.0
                } else {
                    clamp01((end - a.abs()) / thin)
                };
                self.rib(
                    &mut last,
                    view.pixel,
                    &Rib {
                        sides: [-1.0, 1.0].map(|side| project(view, place(a, side))),
                        depth: place(a, 0.0)[2],
                        color: mix3([0.13, 0.66, 0.80], BLUE, blue),
                        alpha: mix(0.42, 1.0, blue) * edge,
                    },
                );
            }
        }
    }

    /// Farthest first. The pieces are counted by level: no comparison, no allocation, and pieces of one
    /// level keep their order.
    fn sort(&mut self) {
        self.tally.fill(0);
        for p in &self.pieces {
            if let Some(n) = self.tally.get_mut(usize::from(p.level)) {
                *n = n.saturating_add(1);
            }
        }
        let mut before = 0_u32;
        for n in &mut self.tally {
            before = before.saturating_add(*n);
            *n = before.saturating_sub(*n);
        }
        self.mesh
            .indices
            .resize(self.pieces.len().saturating_mul(3), 0);
        let (triangles, _) = self.mesh.indices.as_chunks_mut::<3>();
        for p in &self.pieces {
            let Some(n) = self.tally.get_mut(usize::from(p.level)) else {
                continue;
            };
            if let Some(t) = triangles.get_mut(*n as usize) {
                *t = p.corners;
            }
            *n = n.saturating_add(1);
        }
    }
}

/// What does not change during a frame.
struct Scene<'a> {
    head: &'a Head,
    shares: &'a Shares,
    view: View,
    turn: Turn,
    /// Height the head is built to; infinite when it is whole.
    level: f32,
    /// One pixel up along the head, on the screen.
    up: Vec2,
}

/// The light of the level on a corner `far` under it. It is added to what is there, so it has no alpha.
fn shine(vertex: Vertex, far: f32) -> Vertex {
    let [u, v] = ramp(far);
    let [r, g, b, _] = rgba(GLOW, f32::from(vertex.color[3]) / 255.0);
    Vertex {
        u,
        v,
        color: [r, g, b, 0],
        ..vertex
    }
}

pub struct Avatar {
    head: Head,
    shares: Shares,
    goal: Option<Pose>,
    pose: Pose,
    clock: f32,
    open: f32,
    sheet: Sheet,
}

impl Default for Avatar {
    fn default() -> Self {
        Self::new()
    }
}

impl Avatar {
    pub fn new() -> Self {
        let head = Head::read(ASSET).unwrap_or_default();
        let sheet = Sheet::new(&head);
        Self {
            head,
            shares: Shares::new(),
            goal: None,
            pose: Pose::default(),
            clock: 0.0,
            open: 1.0,
            sheet,
        }
    }

    /// The pose to follow; `None` when nobody is there: the head returns gently to the front.
    pub fn aim(&mut self, pose: Option<Pose>) {
        let within = |x: f32, limit: f32| {
            if x.is_nan() {
                0.0
            } else {
                x.clamp(-limit, limit)
            }
        };
        self.goal = pose.map(|p| Pose {
            yaw: within(p.yaw, LIMIT.yaw),
            pitch: within(p.pitch, LIMIT.pitch),
            roll: within(p.roll, LIMIT.roll),
        });
    }

    /// Moves by `dt` seconds. True while the next frame will differ: the head turns or the eyes blink.
    /// `still` is reduced motion: the pose at once and the eyes open.
    pub fn step(&mut self, dt: f32, still: bool) -> bool {
        let dt = finite(dt).max(0.0);
        let to = self.goal.unwrap_or_default();
        let rate = if self.goal.is_some() { FOLLOW } else { RETURN };
        let k = if still { 1.0 } else { 1.0 - (-rate * dt).exp() };
        let from = self.pose;
        self.pose = Pose {
            yaw: mix(from.yaw, to.yaw, k),
            pitch: mix(from.pitch, to.pitch, k),
            roll: mix(from.roll, to.roll, k),
        };
        let left = [
            to.yaw - self.pose.yaw,
            to.pitch - self.pose.pitch,
            to.roll - self.pose.roll,
        ];
        let turning = left.iter().any(|d| d.abs() > 0.01);
        if !turning {
            self.pose = to;
        }
        if still {
            self.open = 1.0;
        } else {
            self.clock = (self.clock + dt) % BLINK_CYCLE_S;
            self.open = lids(self.clock);
        }
        turning || self.open < 1.0
    }

    /// What is drawn.
    pub fn pose(&self) -> Pose {
        self.pose
    }

    /// The triangles of this frame, farthest first, to paint with [`light_table`] as their texture.
    pub fn draw(&mut self, view: &View) -> &Mesh {
        let within = |x: f32, least: f32, most: f32| finite(x).clamp(least, most);
        let view = View {
            x: within(view.x, -1e6, 1e6),
            y: within(view.y, -1e6, 1e6),
            scale: within(view.scale, 0.0, 1e6),
            pixel: within(view.pixel, 0.0, 1e3),
            built: clamp01(view.built),
        };
        let turn = Turn::new(self.pose);
        let [x, y, _] = turn.normal([0.0, view.pixel, 0.0], 1.0);
        let scene = Scene {
            head: &self.head,
            shares: &self.shares,
            view,
            turn,
            level: if view.built < 1.0 {
                mix(LEVEL[0], LEVEL[1], view.built)
            } else {
                f32::INFINITY
            },
            up: [x, -y],
        };
        let sheet = &mut self.sheet;
        sheet.mesh.clear();
        sheet.pieces.clear();
        sheet.turn(scene.head, &scene.view, &scene.turn, self.open);
        sheet.outline(scene.head, view.pixel);
        sheet.faces(&scene);
        if view.built < 1.0 {
            sheet.inside(&scene);
            sheet.lines(&scene);
        }
        sheet.strips(&scene);
        sheet.instrument(&view, self.pose);
        sheet.sort();
        &sheet.mesh
    }
}
