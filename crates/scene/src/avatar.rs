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
/// A head being built: height of the level at the start and at the end; half height of the lines over it.
const LEVEL: Vec2 = [-1.12, 1.22];
const LINE: f32 = 0.085 / 18.0;
/// Colour of the light of the level, and how far under the level it still shows.
const GLOW: Rgb = [0.95, 0.75, 1.0];
const REACH: f32 = 0.24;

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

/// Strength of the light of the level at a height `far` from it.
fn glow(far: f32) -> f32 {
    (-22.0 * far).exp()
}

/// The share of the turn that a height takes.
fn held(height: f32) -> f32 {
    sm(HELD[0], HELD[1], height)
}

/// Turns by yaw, then pitch, then roll.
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

/// A material: its lightest colour, strength and sharpness of the shine, light carried through it.
type Stuff = (Rgb, Vec2, f32);

const HAIR: Rgb = [0.16, 0.44, 0.93];
const HAIR_LOW: Rgb = [0.02, 0.24, 0.72];
const CHEEK: Rgb = [0.97, 0.60, 0.80];
/// Skin, hair and brows, eyes, mouth, glasses, as the asset numbers them.
const STUFF: [Stuff; 5] = [
    ([0.985, 0.875, 0.945], [0.10, 22.0], 1.0),
    (HAIR, [0.20, 16.0], 0.0),
    ([0.02, 0.09, 0.30], [0.90, 90.0], 0.0),
    ([0.80, 0.27, 0.56], [0.10, 22.0], 0.0),
    ([0.03, 0.13, 0.44], [0.55, 60.0], 0.0),
];
const SKIN: u8 = 0;
const EYES: u8 = 2;
/// Least slope towards the viewer: at the outline a pixel shows an average, not the last ray of light.
const EDGE: f32 = 0.15;

/// Light on one normal, for each colour channel: `base * (l[0] + open * l[1]) + l[2] + open * l[3]`, where
/// `open` is how much of the sky the place sees.
type Light = [[f32; 4]; 3];

fn light(n: Vec3, &(_, [strength, sharpness], through): &Stuff) -> Light {
    // Unit vectors: towards the lamp, half way between the lamp and the viewer, the two lights from behind.
    const LAMP: Vec3 = [-0.42025, 0.60036, 0.68041];
    const HALF: Vec3 = [-0.22924, 0.32748, 0.91663];
    const PINK_SIDE: Vec3 = [0.96663, 0.13181, -0.21969];
    const BLUE_SIDE: Vec3 = [-0.94737, 0.05263, -0.31579];
    let wrap = sm(-0.55, 0.95, dot(n, LAMP));
    let up = n[1] * 0.5 + 0.5;
    let shine = dot(n, HALF).max(0.0).powf(sharpness) * strength;
    let edge = (1.0 - clamp01(n[2])).powf(2.4);
    let pink = dot(n, PINK_SIDE).max(0.0) * 0.75 * edge;
    let blue = dot(n, BLUE_SIDE).max(0.0) * 0.55 * edge;
    let deep = through * (1.0 - wrap);
    let blush = through * sm(0.0, 0.4, wrap) * smooth(seg(wrap, 0.85, 0.3));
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

/// `n`, turned back towards the viewer until its slope is [`EDGE`].
fn seen(n: Vec3) -> Vec3 {
    if n[2] >= EDGE {
        return n;
    }
    let k = ((1.0 - EDGE * EDGE) / (n[0] * n[0] + n[1] * n[1]).max(1e-9)).sqrt();
    [n[0] * k, n[1] * k, EDGE]
}

/// The half ball of the normals that look at the viewer, laid flat in a disc of radius 1. Equal areas stay
/// equal: the light changes fast near the outline and needs the room there.
fn flat(n: Vec3) -> Vec2 {
    let k = 1.0 / (1.0 + n[2]).sqrt();
    [n[0] * k, n[1] * k]
}

/// The normal laid at one place of the disc; around it, the one of its edge.
fn upright(x: f32, y: f32) -> Vec3 {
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
const CELL: usize = 102;
const RADIUS: f32 = 48.0;

/// Where a place of a disc is in the table, `0.0..=1.0`.
fn place(disc: u8, [x, y]: Vec2) -> Vec2 {
    let middle = CELL as f32 / 2.0;
    [
        (f32::from(disc) * CELL as f32 + middle + x * RADIUS) / LIGHT_SIZE[0] as f32,
        (middle - y * RADIUS) / LIGHT_SIZE[1] as f32,
    ]
}

/// Where the light of the level is in the table, for a height `far` under it.
fn ramp(far: f32) -> Vec2 {
    let [width, height] = LIGHT_SIZE.map(|n| n as f32);
    [
        1.0 - 1.0 / width,
        (far / REACH * (height - 1.0) + 0.5) / height,
    ]
}

/// The table, opaque, row by row from the top. Its first pixel is white: a corner without a texture keeps
/// its own colour.
pub fn light_table() -> Vec<[u8; 4]> {
    let [width, height] = LIGHT_SIZE;
    let middle = CELL as f32 / 2.0 - 0.5;
    let mut table = Vec::with_capacity(width.saturating_mul(height));
    for y in 0..height {
        for x in 0..width {
            let color = match STUFF.get(x / CELL) {
                _ if x == 0 && y == 0 => [1.0; 3],
                Some(stuff) => {
                    let (right, down) = ((x % CELL) as f32 - middle, y as f32 - middle);
                    let n = upright(right / RADIUS, -down / RADIUS);
                    tone(&light(n, stuff), stuff.0, 1.0)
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
struct Shares(Vec<[[Light; GRID]; GRID]>);

impl Shares {
    fn new() -> Self {
        let side = |k: usize| 2.0 * k as f32 / (GRID as f32 - 1.0) - 1.0;
        let share = |stuff: &Stuff, x: usize, y: usize| {
            let mut light = light(upright(side(x), side(y)), stuff);
            let full = tone(&light, stuff.0, 1.0);
            for (channel, full) in light.iter_mut().zip(full) {
                *channel = channel.map(|l| l / full.max(1e-3));
            }
            light
        };
        let grid = |stuff| std::array::from_fn(|y| std::array::from_fn(|x| share(stuff, x, y)));
        Self(STUFF.iter().map(grid).collect())
    }

    fn at(&self, disc: u8, [x, y]: Vec2) -> Option<Light> {
        let ((x, dx), (y, dy)) = (cell(x), cell(y));
        let across = |row: &[Light; GRID]| {
            let [a, b] = row.get(x..)?.first_chunk()?;
            Some(blend(a, b, dx))
        };
        let [low, high] = self.0.get(usize::from(disc))?.get(y..)?.first_chunk()?;
        Some(blend(&across(low)?, &across(high)?, dy))
    }
}

/// The step of the grid before `k` (`-1.0..=1.0`), and how far `k` is on the way to the next one.
fn cell(k: f32) -> (usize, f32) {
    let k = clamp01(k * 0.5 + 0.5) * (GRID as f32 - 1.001);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 0 and the last step but one"
    )]
    let step = k as usize;
    (step, k - step as f32)
}

fn blend(a: &Light, b: &Light, k: f32) -> Light {
    let mut out = *a;
    for (a, b) in out.as_flattened_mut().iter_mut().zip(b.as_flattened()) {
        *a = mix(*a, *b, k);
    }
    out
}

struct Point {
    at: Vec3,
    held: f32,
    eye: bool,
}

/// A point seen from one material. Where skin and hair meet, a point has two corners.
struct Corner {
    point: u16,
    stuff: u8,
    layer: u8,
    normal: Vec3,
    height: f32,
    held: f32,
    base: Rgb,
    open: f32,
}

struct Face {
    corners: [u16; 3],
    points: [u16; 3],
    /// Its lowest and its highest corner.
    heights: Vec2,
    layer: u8,
}

/// An edge, its two points and its two faces. The points follow each other counter-clockwise on the first
/// face, clockwise on the second.
struct Edge {
    points: [u16; 2],
    faces: [u16; 2],
    corners: [[u16; 2]; 2],
    /// The two faces make a hollow, not a ridge.
    hollow: bool,
}

/// A place of a horizontal line round the head; `joined` when the line comes from the mark before.
struct Mark {
    at: Vec3,
    normal: Vec3,
    /// From the middle of the line to its upper side, along the surface: a line is wide where the head is flat.
    side: Vec3,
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

impl Head {
    /// Reads the asset; `None` when it is cut short, too long, or when a number in it points outside.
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
        for &[p0, p1, x, y, z, open, stuff, layer] in take::<8>(&mut rest, [c0, c1])? {
            let point = u16::from_le_bytes([p0, p1]);
            let place = head.points.get_mut(usize::from(point))?;
            place.eye |= stuff == EYES;
            head.corners.push(Corner {
                point,
                stuff,
                layer,
                normal: direction([x, y, z]),
                height: place.at[1],
                held: place.held,
                base: base(stuff, STUFF.get(usize::from(stuff))?.0, place.at),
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
                heights: [f32::min, f32::max].map(|f| f(f(p.height, q.height), r.height)),
                layer: p.layer,
            });
        }
        for &[a, b, c, d, e, f, x, y, z, joined] in take::<10>(&mut rest, [m0, m1])? {
            let (at, normal) = (units([a, b, c, d, e, f]), direction([x, y, z]));
            let [x, y, z] = normal;
            let k = LINE / (1.0 - y * y).max(0.08);
            head.marks.push(Mark {
                at,
                normal,
                side: [-x * y * k, (1.0 - y * y) * k, -z * y * k],
                held: held(at[1]),
                joined: joined == 1,
            });
        }
        head.edges = edges(&head.faces, &head.points);
        rest.is_empty().then_some(head)
    }
}

/// The colour a material has at one place of the head.
fn base(stuff: u8, base: Rgb, [x, y, z]: Vec3) -> Rgb {
    if stuff == SKIN && z >= 0.2 {
        let (dx, dy) = ((x.abs() - 0.36) / 0.15, (y + 0.215) / 0.105);
        mix3(base, CHEEK, 0.55 * (-dx * dx - dy * dy).exp())
    } else if base == HAIR {
        mix3(HAIR_LOW, HAIR, sm(0.1, 1.05, y))
    } else {
        base
    }
}

fn edges(faces: &[Face], points: &[Point]) -> Vec<Edge> {
    let mut halves = Vec::with_capacity(faces.len().saturating_mul(3));
    for (face, n) in faces.iter().zip(0_u16..) {
        let ([a, b, c], [p, q, r]) = (face.corners, face.points);
        for (from, to, p, q) in [(a, b, p, q), (b, c, q, r), (c, a, r, p)] {
            halves.push(([p.min(q), p.max(q)], p > q, n, [from, to]));
        }
    }
    halves.sort_unstable();
    halves
        .chunk_by(|a, b| a.0 == b.0)
        .filter_map(|pair| match *pair {
            [(ends, false, f, first), (_, true, g, [to, from])] => Some(Edge {
                points: ends,
                faces: [f, g],
                corners: [first, [from, to]],
                hollow: hollow(
                    faces.get(usize::from(f))?,
                    faces.get(usize::from(g))?,
                    points,
                )?,
            }),
            _ => None,
        })
        .collect()
}

/// Whether the second of two faces with a common edge rises over the outside of the first.
fn hollow(one: &Face, other: &Face, points: &[Point]) -> Option<bool> {
    let at = |p: u16| points.get(usize::from(p)).map(|p| p.at);
    let far = other.points.into_iter().find(|p| !one.points.contains(p))?;
    let ([a, b, c], d) = (one.points.map(at), at(far)?);
    let a = a?;
    let [u, v, w] = [b?, c?, d].map(|p| [p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
    let across = [
        v[1] * w[2] - v[2] * w[1],
        v[2] * w[0] - v[0] * w[2],
        v[0] * w[1] - v[1] * w[0],
    ];
    Some(dot(u, across) > 0.0)
}

/// A point on the screen.
#[derive(Clone, Copy, Default)]
struct Spot {
    x: f32,
    y: f32,
    /// Depth, growing towards the viewer.
    z: f32,
    /// Way out of the outline, one pixel long, and how many edges of the outline meet here.
    out: Vec2,
    edges: f32,
}

/// How a face looks in this frame.
#[derive(Clone, Copy, Default)]
struct Look {
    front: bool,
    depth: f32,
}

/// A strip that fades out along an edge.
struct Fringe {
    depth: f32,
    corners: [u16; 2],
    /// Way out of the edge; `None` on the outline, where each point has its own.
    out: Option<Vec2>,
}

/// Two sides of a band and the colour between them.
struct Rib {
    sides: [Vec2; 2],
    depth: f32,
    color: Rgb,
    alpha: f32,
}

/// A triangle and its step of depth.
struct Piece {
    level: u16,
    corners: [u32; 3],
}

/// Steps of depth, and how many there are in one unit of the model.
const LEVELS: usize = 4096;
const FINE: f32 = 1024.0;
/// The three layers of the asset, the head, what lies on it and what is inside, are sorted as if they were this
/// much nearer: their faces are too large to be sorted by depth alone where the layers touch.
const LIFT: [f32; 3] = [0.0, 0.08, -0.2];
const INSIDE: u8 = 2;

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

impl Scene<'_> {
    /// Height of a corner on the head itself, before it turns.
    fn height(&self, corner: u16) -> f32 {
        self.head
            .corners
            .get(usize::from(corner))
            .map_or(0.0, |c| c.height)
    }
}

/// Buffers of one frame, kept for the next one.
struct Sheet {
    spots: Vec<Spot>,
    looks: Vec<Look>,
    /// Number of each corner in the mesh, once a face needed it, and of the light of the level on it.
    shown: Vec<Option<u32>>,
    lit: Vec<Option<u32>>,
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

impl Sheet {
    fn new(head: &Head) -> Self {
        // More than any pose needs, so that no frame allocates.
        let room = head.faces.len().saturating_mul(2);
        Self {
            spots: vec![Spot::default(); head.points.len()],
            looks: vec![Look::default(); head.faces.len()],
            shown: vec![None; head.corners.len()],
            lit: vec![None; head.corners.len()],
            fringes: Vec::with_capacity(head.edges.len()),
            pieces: Vec::with_capacity(room),
            tally: vec![0; LEVELS],
            mesh: Mesh {
                vertices: Vec::with_capacity(room),
                indices: Vec::with_capacity(room.saturating_mul(3)),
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

    fn quad(&mut self, depth: f32, [a, b, c, d]: [u32; 4]) {
        self.piece(depth, [a, b, c]);
        self.piece(depth, [c, b, d]);
    }

    /// Places the points and finds the faces that look at the viewer.
    fn turn(&mut self, scene: &Scene<'_>, open: f32) {
        for (spot, p) in self.spots.iter_mut().zip(&scene.head.points) {
            let [x, mut y, z] = p.at;
            if p.eye {
                y = EYE_LINE + (y - EYE_LINE) * mix(0.12, 1.0, open);
            }
            let to = scene.turn.point([x, y, z], p.held);
            let [x, y] = project(&scene.view, to);
            *spot = Spot {
                x,
                y,
                z: to[2],
                ..Spot::default()
            };
        }
        let whole = scene.level == f32::INFINITY;
        for (look, f) in self.looks.iter_mut().zip(&scene.head.faces) {
            let [a, b, c] = f
                .points
                .map(|p| self.spots.get(usize::from(p)).copied().unwrap_or_default());
            let front = (b.x - a.x) * (c.y - a.y) < (c.x - a.x) * (b.y - a.y);
            let lift = LIFT.get(usize::from(f.layer)).copied().unwrap_or_default();
            *look = Look {
                front: front && !(whole && f.layer == INSIDE),
                depth: (a.z + b.z + c.z) / 3.0 + lift,
            };
        }
    }

    /// Finds the outline, moves it half a pixel inwards and notes the strips that fade over the pixel
    /// astride it: the edge is smooth and stays where it is. The seam of skin and hair fades both ways.
    /// In a hollow, the edge is under the outline of what is before it: it moves outwards to leave no gap.
    fn outline(&mut self, scene: &Scene<'_>) {
        let pixel = scene.view.pixel;
        self.fringes.clear();
        for e in &scene.head.edges {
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
                        depth: f.depth.max(g.depth) + LIFT[1],
                        corners,
                        out: Some([out[0] * side, out[1] * side]),
                    });
                }
                continue;
            }
            let (look, corners, side) = if f.front {
                (f, first, 1.0)
            } else {
                (g, second, -1.0)
            };
            let side = if e.hollow { -side } else { side };
            for p in e.points {
                if let Some(spot) = self.spots.get_mut(usize::from(p)) {
                    spot.out = [spot.out[0] + out[0] * side, spot.out[1] + out[1] * side];
                    spot.edges += 1.0;
                }
            }
            if !e.hollow {
                self.fringes.push(Fringe {
                    depth: look.depth,
                    corners,
                    out: None,
                });
            }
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

    /// Puts a corner in the mesh the first time a face needs it.
    fn corner(&mut self, scene: &Scene<'_>, number: u16) -> u32 {
        let number = usize::from(number);
        let Some(c) = scene.head.corners.get(number) else {
            return 0;
        };
        if let Some(&Some(shown)) = self.shown.get(number) {
            return shown;
        }
        let n = scene.turn.normal(c.normal, c.held);
        let k = 1.0 / dot(n, n).sqrt().max(1e-6);
        let n = flat(seen([n[0] * k, n[1] * k, n[2] * k]));
        let [u, v] = place(c.stuff, n);
        let share = scene.shares.at(c.stuff, n).unwrap_or_default();
        let Spot { x, y, .. } = self.spot(c.point);
        let color = rgba(tone(&share, c.base, c.open), 1.0);
        let shown = self.add(Vertex { x, y, u, v, color });
        if let Some(slot) = self.shown.get_mut(number) {
            *slot = Some(shown);
        }
        shown
    }

    /// The light of the level on a corner under it, made once like the corner itself.
    fn lit(&mut self, scene: &Scene<'_>, number: u16, shown: u32) -> u32 {
        if let Some(&Some(lit)) = self.lit.get(usize::from(number)) {
            return lit;
        }
        let lit = self.add(shine(
            self.vertex(shown),
            scene.level - scene.height(number),
        ));
        if let Some(slot) = self.lit.get_mut(usize::from(number)) {
            *slot = Some(lit);
        }
        lit
    }

    /// The faces that look at the viewer.
    fn faces(&mut self, scene: &Scene<'_>) {
        self.shown.fill(None);
        self.lit.fill(None);
        for (n, f) in scene.head.faces.iter().enumerate() {
            let look = self.looks.get(n).copied().unwrap_or_default();
            if look.front {
                self.face(scene, f, look.depth);
            }
        }
    }

    /// The part of a face under the level, with the light of the level on it.
    fn face(&mut self, scene: &Scene<'_>, face: &Face, depth: f32) {
        let [low, high] = face.heights;
        if low >= scene.level {
            return;
        }
        let shown = face.corners.map(|c| self.corner(scene, c));
        let ([a, b, c], [p, q, r]) = (face.corners, shown);
        let corners = [(a, p), (b, q), (c, r)];
        if high > scene.level {
            let own = corners.map(|(n, shown)| (scene.height(n), self.vertex(shown)));
            self.cut(scene, depth, own);
            return;
        }
        self.piece(depth, shown);
        if high > scene.level - REACH {
            let lit = corners.map(|(n, shown)| self.lit(scene, n, shown));
            self.piece(depth, lit);
        }
    }

    /// A triangle that the level goes through, each corner with its height: what is under the level, and a
    /// bright edge that fades over one pixel.
    fn cut(&mut self, scene: &Scene<'_>, depth: f32, [a, b, c]: [(f32, Vertex); 3]) {
        let level = scene.level;
        let under = |v: (f32, Vertex)| v.0 < level;
        // `a` is alone on its side.
        let [a, b, c] = if under(b) == under(c) {
            [a, b, c]
        } else if under(a) == under(c) {
            [b, c, a]
        } else {
            [c, a, b]
        };
        let [p, q] = [b, c].map(|b| (level, between(a.1, b.1, (level - a.0) / (b.0 - a.0))));
        let parts = if under(a) {
            [Some([a, p, q]), None]
        } else {
            [Some([p, b, c]), Some([p, c, q])]
        };
        for part in parts.into_iter().flatten() {
            let own = part.map(|(_, v)| self.add(v));
            self.piece(depth, own);
            let lit = part.map(|(h, v)| self.add(shine(v, level - h)));
            self.piece(depth, lit);
        }
        let [x, y] = scene.up;
        let edge = [(p.1, 0.0), (q.1, 0.0), (p.1, 1.0), (q.1, 1.0)].map(|(v, k)| {
            let white = if k == 0.0 { [v.color[3]; 4] } else { [0; 4] };
            self.mesh.corner(v.x + x * k, v.y + y * k, white)
        });
        self.quad(depth, edge);
    }

    /// The soft edges of the outline and of the seams, as far as the head is built.
    fn strips(&mut self, scene: &Scene<'_>) {
        let level = scene.level;
        let fringes = std::mem::take(&mut self.fringes);
        for &Fringe {
            depth,
            corners,
            out,
        } in &fringes
        {
            let [h, i] = corners.map(|c| scene.height(c));
            if h.min(i) >= level {
                continue;
            }
            let [a, b] = corners.map(|c| {
                let shown = self.corner(scene, c);
                let mut near = self.vertex(shown);
                if out.is_some() {
                    near.color = near.color.map(|c| c / 2);
                }
                near
            });
            let [e, f] = corners;
            let [c, d] = [(a, e), (b, f)].map(|(near, corner)| {
                let point = scene
                    .head
                    .corners
                    .get(usize::from(corner))
                    .map_or(0, |c| c.point);
                let [x, y] = out.unwrap_or(self.spot(point).out);
                Vertex {
                    x: near.x + x,
                    y: near.y + y,
                    color: [0; 4],
                    ..near
                }
            });
            let [a, b, c, d] = [(h, a), (i, b), (h, c), (i, d)];
            let high = h.max(i);
            if high > level {
                self.cut(scene, depth, [a, b, c]);
                self.cut(scene, depth, [c, b, d]);
                continue;
            }
            let own = [a, b, c, d].map(|(_, v)| self.add(v));
            self.quad(depth, own);
            if high > level - REACH {
                let lit = [a, b, c, d].map(|(h, v)| self.add(shine(v, level - h)));
                self.quad(depth, lit);
            }
        }
        self.fringes = fringes;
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
        let mut last = None;
        let mut before = ([0.0; 3], 0.0);
        for m in scene.head.marks.iter().filter(|m| m.at[1] > level) {
            if !m.joined {
                last = None;
            }
            let color = mix3(BLUE, [0.55, 0.42, 0.85], clamp01(m.at[1] * 0.5 + 0.5));
            let light = glow(m.at[1] - level);
            // Half of the band, across the line on the screen: its side without what runs along the line.
            let along = turn.normal([m.normal[2], 0.0, -m.normal[0]], m.held);
            let ([x, y, _], [u, v, _]) = (turn.normal(m.side, m.held), along);
            let k = (x * v - y * u).abs() / (u * u + v * v).max(1e-6);
            let (x, y) = (v * k, -u * k);
            let rib = |p: Vec3| Rib {
                sides: [
                    project(&view, [p[0] - x, p[1] - y, p[2]]),
                    project(&view, [p[0] + x, p[1] + y, p[2]]),
                ],
                depth: p[2],
                color: [
                    color[0] + GLOW[0] * light,
                    color[1] + GLOW[1] * light,
                    color[2] + GLOW[2] * light,
                ],
                alpha: 1.0,
            };
            let here = (turn.point(m.at, m.held), turn.normal(m.normal, m.held)[2]);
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
            let end = if closed { half } else { half + thin / 2.0 };
            let changes = [
                [-end, end],
                [thin - end, end - thin],
                [-thin / 2.0, thin / 2.0],
                [angle - 0.055, angle + 0.055],
                [angle - 0.035, angle + 0.035],
            ];
            let even = (0..=steps).map(|n| half * (2.0 * f32::from(n) / f32::from(steps) - 1.0));
            let mut stops = [end; 84];
            for (stop, a) in stops
                .iter_mut()
                .zip(even.chain(changes.into_iter().flatten()))
            {
                *stop = a.clamp(-end, end);
            }
            stops.sort_unstable_by(f32::total_cmp);
            let mut last = None;
            for a in stops
                .chunk_by(|a, b| a == b)
                .filter_map(|same| same.first().copied())
            {
                let inside =
                    ((a - angle.min(0.0)) / thin + 0.5).min((angle.max(0.0) - a) / thin + 0.5);
                let tick = smooth(seg((a - angle).abs(), 0.055, 0.035));
                let blue = clamp01(inside).max(tick);
                let whole = if closed {
                    1.0
                } else {
                    clamp01((end - a.abs()) / thin)
                };
                let rib = Rib {
                    sides: [-1.0, 1.0].map(|side| project(view, place(a, side))),
                    depth: place(a, 0.0)[2],
                    color: mix3([0.13, 0.66, 0.80], BLUE, blue),
                    alpha: mix(0.42, 1.0, blue) * whole,
                };
                self.rib(&mut last, view.pixel, &rib);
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

/// The head and its instrument, from the pose of a person to triangles.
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

    /// Moves by `dt` seconds. True when it is still moving after that: the head turns or the eyes blink. The
    /// next blink needs the calls to go on. `still` is reduced motion: the pose at once and the eyes open.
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
        let building = view.built < 1.0;
        let turn = Turn::new(self.pose);
        let [x, y, _] = turn.normal([0.0, view.pixel, 0.0], 1.0);
        let scene = Scene {
            head: &self.head,
            shares: &self.shares,
            view,
            turn,
            level: if building {
                mix(LEVEL[0], LEVEL[1], view.built)
            } else {
                f32::INFINITY
            },
            up: [x, -y],
        };
        let sheet = &mut self.sheet;
        sheet.mesh.clear();
        sheet.pieces.clear();
        sheet.turn(&scene, self.open);
        sheet.outline(&scene);
        sheet.faces(&scene);
        if building {
            sheet.lines(&scene);
        }
        sheet.strips(&scene);
        sheet.instrument(&view, self.pose);
        sheet.sort();
        &sheet.mesh
    }
}

#[cfg(test)]
#[allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "test code works on small, checked sizes"
)]
mod tests {
    use super::*;

    const VIEW: View = View {
        x: 424.6,
        y: 262.1,
        scale: 190.0,
        pixel: 1.0,
        built: 1.0,
    };

    #[test]
    fn test_dui16_a_damaged_asset_is_refused() {
        let head = Head::read(ASSET).unwrap_or_default();
        assert!(!head.faces.is_empty() && head.edges.len() * 2 == head.faces.len() * 3);
        for end in (0..ASSET.len()).step_by(997) {
            assert!(Head::read(&ASSET[..end]).is_none(), "cut after {end} bytes");
        }
        assert!(Head::read(&[ASSET, &[0]].concat()).is_none());
        let corners = 8 + head.points.len() * 6;
        let faces = corners + head.corners.len() * 8;
        for (what, at) in [
            ("point", corners + 1),
            ("material", corners + 6),
            ("corner", faces + 1),
        ] {
            let mut damaged = ASSET.to_vec();
            damaged[at] = 0xff;
            assert!(
                Head::read(&damaged).is_none(),
                "a {what} that does not exist"
            );
        }
    }

    /// Normals spread evenly over the part of the half ball that corners use.
    fn normals() -> impl Iterator<Item = Vec3> {
        (0..500_u16).map(|k| {
            let z = 1.0 - (1.0 - EDGE) * f32::from(k) / 499.0;
            let (sin, cos) = (f32::from(k) * 2.4).sin_cos();
            let r = (1.0 - z * z).sqrt();
            [r * cos, r * sin, z]
        })
    }

    #[test]
    fn test_dui17_filtering_never_mixes_two_materials() {
        for disc in 0..5_u8 {
            for n in normals() {
                let [u, v] = place(disc, flat(n));
                let (x, y) = (u * LIGHT_SIZE[0] as f32, v * LIGHT_SIZE[1] as f32);
                let left = f32::from(disc) * CELL as f32;
                assert!(
                    (left + 1.5..left + CELL as f32 - 1.5).contains(&x),
                    "{disc} {n:?}"
                );
                assert!((1.5..CELL as f32 - 1.5).contains(&y), "{disc} {n:?}");
            }
        }
        let first = (STUFF.len() * CELL) as f32;
        for far in [0.0, REACH] {
            let [u, v] = ramp(far);
            assert!(u * LIGHT_SIZE[0] as f32 >= first + 0.5 && (0.0..=1.0).contains(&v));
        }
    }

    #[test]
    fn test_dui17_the_shares_kept_give_the_light_computed_again() {
        let shares = Shares::new();
        for (disc, stuff) in (0_u8..).zip(&STUFF) {
            let mut sum = 0.0;
            for (k, n) in normals().enumerate() {
                let open = [0.1, 0.4, 0.7, 1.0][k % 4];
                let base = mix3(stuff.0, if disc == 0 { CHEEK } else { HAIR_LOW }, 0.3);
                let light = light(n, stuff);
                let (want, full) = (tone(&light, base, open), tone(&light, stuff.0, 1.0));
                let kept = tone(&shares.at(disc, flat(n)).unwrap_or_default(), base, open);
                for ((want, full), kept) in want.iter().zip(full).zip(kept) {
                    let far = (want.min(full) - full * kept).abs() * 255.0;
                    assert!(far < 6.0, "disc {disc}, {n:?}: {far:.1} steps of colour");
                    sum += far;
                }
            }
            assert!(
                sum / 1500.0 < 0.5,
                "disc {disc}: {sum} steps over 1500 values"
            );
        }
    }

    #[test]
    fn test_dui18_no_frame_allocates() {
        let buffers = |a: &Avatar| {
            let s = &a.sheet;
            [
                (s.spots.as_ptr().addr(), s.spots.capacity()),
                (s.looks.as_ptr().addr(), s.looks.capacity()),
                (s.shown.as_ptr().addr(), s.shown.capacity()),
                (s.lit.as_ptr().addr(), s.lit.capacity()),
                (s.fringes.as_ptr().addr(), s.fringes.capacity()),
                (s.pieces.as_ptr().addr(), s.pieces.capacity()),
                (s.tally.as_ptr().addr(), s.tally.capacity()),
                (s.mesh.vertices.as_ptr().addr(), s.mesh.vertices.capacity()),
                (s.mesh.indices.as_ptr().addr(), s.mesh.indices.capacity()),
            ]
        };
        let mut a = Avatar::new();
        let before = buffers(&a);
        for k in 0..200_u16 {
            let t = f32::from(k);
            a.aim((k % 50 != 0).then(|| Pose {
                yaw: 60.0 * (t * 0.7).sin(),
                pitch: 45.0 * (t * 1.3).sin(),
                roll: 45.0 * (t * 0.9).sin(),
            }));
            a.step(0.05, k % 3 == 0);
            a.draw(&View {
                built: f32::from(k % 21) / 20.0,
                pixel: 1.0 / (1.0 + f32::from(k % 3)),
                ..VIEW
            });
            assert_eq!(buffers(&a), before, "frame {k}");
        }
    }

    /// The painter has no depth buffer: at each place, the face it leaves on top must be the nearest.
    #[test]
    fn test_dui19_the_face_painted_last_is_the_nearest() {
        const WIDE: usize = 180;
        for (yaw, pitch, roll) in [
            (0.0, 0.0, 0.0),
            (35.0, -10.0, 8.0),
            (-60.0, 25.0, 0.0),
            (20.0, 45.0, -30.0),
        ] {
            let mut a = Avatar::new();
            a.aim(Some(Pose { yaw, pitch, roll }));
            a.step(0.0, true);
            a.draw(&VIEW);
            let Sheet {
                spots, shown, mesh, ..
            } = &a.sheet;
            let mut depth = vec![f32::NAN; mesh.vertices.len()];
            for (c, n) in a.head.corners.iter().zip(shown) {
                if let Some(n) = *n {
                    depth[n as usize] = spots[usize::from(c.point)].z;
                }
            }
            // Depth of the last face and of the nearest one, every fourth pixel.
            let mut seen = vec![(f32::NEG_INFINITY, f32::NEG_INFINITY); WIDE * WIDE];
            for t in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = t.map(|n| mesh.vertices[n as usize]);
                let [p, q, r] = t.map(|n| depth[n as usize]);
                let side = |a: Vertex, b: Vertex, x: f32, y: f32| {
                    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
                };
                let area = side(a, b, c.x, c.y);
                if area == 0.0 || (p + q + r).is_nan() {
                    continue;
                }
                let span = |a: f32, b: f32, c: f32| {
                    let (low, high) = (a.min(b).min(c) / 4.0, a.max(b).max(c) / 4.0);
                    low.ceil().max(0.0) as usize..(high.ceil().max(0.0) as usize).min(WIDE)
                };
                for y in span(a.y, b.y, c.y) {
                    for x in span(a.x, b.x, c.x) {
                        let (px, py) = (x as f32 * 4.0, y as f32 * 4.0);
                        let [i, j, k] =
                            [side(b, c, px, py), side(c, a, px, py), side(a, b, px, py)]
                                .map(|w| w / area);
                        if i >= 0.0 && j >= 0.0 && k >= 0.0 {
                            let z = p * i + q * j + r * k;
                            let place = &mut seen[y * WIDE + x];
                            *place = (z, place.1.max(z));
                        }
                    }
                }
            }
            let covered = seen.iter().filter(|s| s.1.is_finite()).count();
            let wrong = seen.iter().filter(|s| s.1 - s.0 > 0.03).count();
            assert!(
                covered > 4_000 && wrong * 100 < covered,
                "{wrong} of {covered} places"
            );
        }
    }
}
