//! The relief of the match score: the last twelve seconds in three layers, and the figure on screen.

use crate::paint::{clamp01, finite, mix, mix3, seg, Mesh, Rgb, Spring, Vertex, BLUE, PINK};
use crate::pipes::{bytes, cells, plus};

/// The tile in the design frame, in frame pixels.
const WIDE: f32 = 692.0;
const HIGH: f32 = 189.0;
/// Where the relief starts to come out of the tile, where it bends, and where it is whole.
const FADE: [f32; 3] = [150.0, 220.0, 430.0];

/// Time between two points of the relief, and how many are kept.
const POINT_S: f32 = 0.22;
const POINTS: usize = 64;
/// Frame pixels that the relief slides in one second: the tile holds twelve seconds.
const SLIDE: f32 = WIDE / 12.0;
/// Longest step of time that the relief plays: a longer stall is a pause.
const LONGEST_S: f32 = 0.1;
/// Shortest time between two figures.
const FIGURE_S: f32 = 0.33;

/// Most columns between two points.
const CUTS: u8 = 10;
/// 45 curves on screen, and two crossings for each of the three pairs of layers in each of them.
const MOST_COLUMNS: usize = 45 * (CUTS as usize + 12) + 1;
/// Corners of a column: two for each layer, and its foot.
const ROWS: usize = 7;
/// Dots of the threshold that the fade does not hide, one every 10 frame pixels.
const DOTS: std::ops::Range<u8> = 15..70;
/// Six corners across the white line, and sixteen for a dot.
const MOST_CORNERS: usize = MOST_COLUMNS * (ROWS + 6) + 55 * 16;

/// One reading of the analysis, in shares of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub score: f32,
    pub threshold: f32,
    /// The verdict of the analysis. The relief never works it out from the two numbers.
    pub accepted: bool,
}

/// The relief of the score. It is empty as long as there is nothing to compare.
#[derive(Debug)]
pub struct Horizon {
    relief: Option<Relief>,
    columns: Vec<Column>,
    mesh: Mesh,
}

impl Default for Horizon {
    fn default() -> Self {
        Self::new()
    }
}

impl Horizon {
    pub fn new() -> Self {
        Self {
            relief: None,
            columns: Vec::with_capacity(MOST_COLUMNS),
            mesh: Mesh {
                vertices: Vec::with_capacity(MOST_CORNERS),
                indices: Vec::with_capacity(MOST_CORNERS * 6),
            },
        }
    }

    /// One reading of the analysis. `None`: there is nothing to compare, and nothing is left on screen.
    pub fn read(&mut self, reading: Option<Reading>) {
        let reading = reading
            .filter(|reading| reading.score.is_finite())
            .map(|reading| Reading {
                score: clamp01(reading.score),
                threshold: clamp01(reading.threshold),
                ..reading
            });
        match (&mut self.relief, reading) {
            (Some(relief), Some(reading)) => relief.last = reading,
            (relief, reading) => *relief = reading.map(Relief::new),
        }
    }

    /// Lets `dt` seconds pass. `still`: the relief moves one point at a time, without sliding or fading.
    /// False: the picture waits for the next reading.
    pub fn step(&mut self, dt: f32, still: bool) -> bool {
        let Some(relief) = &mut self.relief else {
            return false;
        };
        relief.step(finite(dt).max(0.0), still);
        !still
    }

    /// The figure on screen, in percent: always a real reading, never a mean nor a step between two.
    pub fn figure(&self) -> Option<u8> {
        self.relief.as_ref().map(|relief| relief.figure)
    }

    /// The drawing of a tile of `width` x `height` points, 0,0 at its top left. It never leaves the tile
    /// and comes out of it on the left, under the figure. The caller rounds the corners on the right: a
    /// radius of 12.5 frame pixels only cuts the end of the relief. `pixel` is the size of a physical
    /// pixel in points.
    pub fn draw(&mut self, width: f32, height: f32, pixel: f32) -> &Mesh {
        self.mesh.clear();
        self.columns.clear();
        let sizes = [width, height, pixel];
        if let Some(relief) = &self.relief {
            if sizes.iter().all(|x| x.is_finite() && *x > 0.0) {
                relief.trace(&mut self.columns);
                let tile = Tile {
                    unit: [width / WIDE, height / HIGH],
                    soft: pixel / height * HIGH,
                    layers: layers(relief.tint),
                    start: relief.left(relief.count.saturating_sub(1)),
                };
                tile.relief(&mut self.mesh, &self.columns);
                tile.line(&mut self.mesh, &self.columns);
                tile.threshold(&mut self.mesh, &self.columns, relief.last.threshold);
            }
        }
        &self.mesh
    }
}

/// All that is known of the person in front of the camera. It leaves with them.
#[derive(Clone, Debug)]
struct Relief {
    last: Reading,
    /// One real reading every [`POINT_S`], the newest first.
    points: [f32; POINTS],
    count: usize,
    /// Time since the newest point, and the part of it that the relief has slid.
    age: f32,
    slid: f32,
    /// Height of the right end of the relief.
    head: Spring,
    /// 1 in the colours of a match, 0 in grey.
    tint: f32,
    figure: u8,
    figure_age: f32,
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast from f32 to u8 stops at 0 and 255"
)]
fn percent(score: f32) -> u8 {
    (score * 100.0).round() as u8
}

impl Relief {
    fn new(reading: Reading) -> Self {
        let mut points = [0.0; POINTS];
        points[0] = reading.score;
        Self {
            last: reading,
            points,
            count: 1,
            age: 0.0,
            slid: 0.0,
            head: Spring::at(reading.score),
            tint: f32::from(reading.accepted),
            figure: percent(reading.score),
            figure_age: 0.0,
        }
    }

    fn step(&mut self, dt: f32, still: bool) {
        let score = self.last.score;
        self.figure_age += dt;
        if self.figure_age >= FIGURE_S {
            self.figure_age = 0.0;
            // A smaller move holds the figure, which would flicker between two values.
            if (score * 100.0 - f32::from(self.figure)).abs() >= 0.8 {
                self.figure = percent(score);
            }
        }

        let dt = dt.min(LONGEST_S);
        self.age += dt;
        if self.age >= POINT_S {
            self.age -= POINT_S;
            self.points.rotate_right(1);
            self.points[0] = score;
            self.count = self.count.saturating_add(1).min(POINTS);
        }
        let tint = f32::from(self.last.accepted);
        if still {
            self.slid = 0.0;
            self.head = Spring::at(score);
            self.tint = tint;
        } else {
            self.slid = self.age;
            self.head.step(score, 70.0, 15.0, dt);
            self.tint = tint + (self.tint - tint) * (-dt * 6.0).exp();
        }
    }

    /// Point `i`, counted from the newest. Behind the reading itself stand its mean over two seconds
    /// and its mean over five.
    fn point(&self, i: usize) -> Place {
        let [far, middle, near] = [24, 10, 1].map(|n| {
            let part = self.points.iter().take(self.count).skip(i).take(n);
            let (sum, n) = part.fold((0.0, 0.0), |(sum, n), score| (sum + score, n + 1.0));
            sum / f32::max(n, 1.0)
        });
        place(self.left(i), far, middle, near)
    }

    /// Distance of point `i` from the left.
    fn left(&self, i: usize) -> f32 {
        WIDE - (self.slid + i as f32 * POINT_S) * SLIDE
    }

    /// Follows the three layers from left to right.
    fn trace(&self, columns: &mut Vec<Column>) {
        let score = clamp01(self.head.value);
        let end = place(WIDE, score, score, score);
        let [_, far, middle, _] = between(self.point(0), end, 0.3);
        let head = [WIDE, far, middle, end[3]];

        let mut points = (0..self.count).rev().map(|i| self.point(i)).chain([head]);
        let (Some(mut from), Some(mut bend)) = (points.next(), points.next()) else {
            return;
        };
        for next in points {
            let to = between(bend, next, 0.5);
            if to[0] > FADE[0] {
                curve(columns, from, bend, to);
            }
            (from, bend) = (to, next);
        }
        let middle = between(from, bend, 0.5);
        curve(columns, from, middle, bend);
        add(columns, at(from, middle, bend, 1.0));
    }
}

/// Distance from the left, then heights, downwards, of the far, middle and near layers.
type Place = [f32; 4];

/// The layers lie 9 frame pixels apart.
fn place(x: f32, far: f32, middle: f32, near: f32) -> Place {
    [x, height(far) - 18.0, height(middle) - 9.0, height(near)]
}

/// Height in the tile, downwards, of a share of one.
fn height(share: f32) -> f32 {
    190.0 - share * 146.0
}

fn between<const N: usize>(mut a: [f32; N], b: [f32; N], k: f32) -> [f32; N] {
    for (a, b) in a.iter_mut().zip(b) {
        *a = mix(*a, b, k);
    }
    a
}

/// The relief at one place.
#[derive(Clone, Copy, Debug)]
struct Column {
    place: Place,
    /// How steep the far, middle and near layers are.
    slope: [f32; 3],
}

/// Place `t` of the curve from `from` to `to` that `bend` pulls.
fn at(from: Place, bend: Place, to: Place, t: f32) -> Column {
    /// The steepest fall between two points. Only the very end of the relief could pass it.
    const STEEPEST: f32 = 12.0;
    let (a, b) = (between(from, bend, t), between(bend, to, t));
    let run = (b[0] - a[0]).max(1e-3);
    let slope = |rise: f32| (rise / run).clamp(-STEEPEST, STEEPEST);
    Column {
        place: between(a, b, t),
        slope: [slope(b[1] - a[1]), slope(b[2] - a[2]), slope(b[3] - a[3])],
    }
}

/// Adds that curve without its end, with more columns where it turns more: the straight pieces stay
/// within an eighth of a frame pixel of it.
fn curve(columns: &mut Vec<Column>, from: Place, bend: Place, to: Place) {
    let chord = between(from, to, 0.5);
    let bow = chord
        .iter()
        .zip(bend)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    let cuts = (2.0 * bow.sqrt()).ceil().clamp(3.0, f32::from(CUTS));
    let steps = (0..CUTS).map(|k| f32::from(k) / cuts);
    for t in steps.take_while(|t| *t < 0.999) {
        add(columns, at(from, bend, to, t));
    }
}

/// Adds a column, after one on each side of every place where two layers cross on the way: their colours
/// must not run into each other.
fn add(columns: &mut Vec<Column>, to: Column) {
    let from = columns.last().copied().unwrap_or(to);
    let ([_, far, middle, near], [_, to_far, to_middle, to_near]) = (from.place, to.place);
    let cross = |a: f32, b: f32| if a * b < 0.0 { a / (a - b) } else { 1.0 };
    let mut ways = [
        cross(far - middle, to_far - to_middle),
        cross(far - near, to_far - to_near),
        cross(middle - near, to_middle - to_near),
    ];
    ways.sort_unstable_by(f32::total_cmp);
    for way in ways.into_iter().filter(|way| *way < 1.0) {
        columns.extend([way - 0.01, way + 0.01].map(|way| Column {
            place: between(from.place, to.place, clamp01(way)),
            slope: between(from.slope, to.slope, clamp01(way)),
        }));
    }
    columns.push(to);
}

/// How much the far, middle and near layers cover what lies behind them.
const COVER: [f32; 3] = [0.55, 0.70, 0.92];

/// Colours of the far, middle and near layers, high in the tile and at its foot.
fn layers(tint: f32) -> [(Rgb, Rgb); 3] {
    let color = |c: [u8; 3]| c.map(|part| f32::from(part) / 255.0);
    let [pale, soft, deep] = [[186, 190, 210], [142, 152, 182], [96, 112, 150]].map(color);
    let lit = |grey: Rgb, light: Rgb| mix3(grey, light, tint);
    [
        (lit(pale, color([244, 190, 232])), lit(pale, PINK)),
        (
            lit(pale, color([196, 140, 222])),
            lit(soft, color([118, 116, 214])),
        ),
        (lit(soft, color([120, 104, 214])), lit(deep, BLUE)),
    ]
}

/// The tile of one frame, in frame pixels, downwards from its top.
struct Tile {
    /// Points in a frame pixel, across and down.
    unit: [f32; 2],
    /// A physical pixel in frame pixels.
    soft: f32,
    layers: [(Rgb, Rgb); 3],
    /// Left end of the relief.
    start: f32,
}

impl Tile {
    fn corner(&self, x: f32, y: f32, color: Rgb, alpha: f32) -> Vertex {
        Vertex {
            x: finite(x.min(WIDE) * self.unit[0]),
            y: finite(y.max(0.0).min(HIGH) * self.unit[1]),
            color: bytes(color, alpha),
            ..Vertex::default()
        }
    }

    /// The left end of a relief that does not fill the tile yet is soft.
    fn young(&self, x: f32) -> f32 {
        seg(x, self.start, self.start + 38.0)
    }

    /// The layers at the height `y`, one over the other, as one colour premultiplied by its alpha. The
    /// fade on the left applies to this sheet: layers faded one by one would hide more of the tile.
    fn sheet(&self, y: f32, covers: [f32; 3]) -> (Rgb, f32) {
        let down = seg(y, 20.0, HIGH);
        let (mut color, mut alpha) = ([0.0; 3], 0.0);
        for ((top, foot), cover) in self.layers.iter().zip(covers) {
            color = mix3(color, mix3(*top, *foot, down), cover);
            alpha = mix(alpha, 1.0, cover);
        }
        (color, alpha)
    }

    fn relief(&self, mesh: &mut Mesh, columns: &[Column]) {
        let [far_cover, middle_cover, near_cover] = COVER;
        let first = mesh.vertices.len();
        for column in columns {
            let [x, far, middle, near] = column.place;
            let [far_slope, middle_slope, near_slope] = column.slope;
            let out = fade(x) * self.young(x);
            let mut edges = [
                (far, far_slope, [far_cover, 0.0, 0.0]),
                (middle, middle_slope, [0.0, middle_cover, 0.0]),
                (near, near_slope, [0.0, 0.0, near_cover]),
            ];
            edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));

            let (mut covers, mut last) = ([0.0; 3], 0.0_f32);
            let mut corner = |y: f32, covers: [f32; 3]| {
                last = last.max(y).min(HIGH);
                let (color, alpha) = self.sheet(last, covers);
                let color = plus([0.0; 3], color, out);
                mesh.vertices.push(self.corner(x, last, color, alpha * out));
            };
            for (y, slope, cover) in edges {
                // The edge fades over one physical pixel, measured across it.
                let soft = self.soft / 2.0 * slope.hypot(1.0);
                corner(y - soft, covers);
                covers = plus(covers, cover, 1.0);
                corner(y + soft, covers);
            }
            corner(HIGH, covers);
        }
        cells(mesh, first, ROWS);
    }

    /// The white line along the near layer.
    fn line(&self, mesh: &mut Mesh, columns: &[Column]) {
        const NONE: (Rgb, f32) = ([0.0; 3], 0.0);
        let (full, whole, pale) = stroke(3.0, self.soft);
        // The near layer starts in the middle of the line, over one physical pixel.
        let middle = (self.soft / 2.0).min(full);
        let first = mesh.vertices.len();
        for column in columns {
            let ([x, .., near], [.., slope]) = (column.place, column.slope);
            let long = slope.hypot(1.0);
            let cover = 0.90 * pale * self.young(x);
            let [above, below] =
                [-1.0, 1.0].map(|side| self.white(x, near + side / long, cover, Some(column)));
            for (away, (color, alpha)) in [
                (-whole, NONE),
                (-full, above),
                (-middle, above),
                (middle, below),
                (full, below),
                (whole, NONE),
            ] {
                let (x, y) = (x - away * slope / long, near + away / long);
                mesh.vertices.push(self.corner(x, y, color, alpha));
            }
        }
        cells(mesh, first, 6);
    }

    /// The dotted line at the height of the threshold.
    fn threshold(&self, mesh: &mut Mesh, columns: &[Column], threshold: f32) {
        // A dot is 2 frame pixels long with round ends, 1.5 high; this rectangle has the same surface.
        let (long, all_long, _) = stroke(3.18, self.soft);
        let (high, all_high, pale) = stroke(1.5, self.soft);
        let y = height(threshold);
        let first = mesh.vertices.len();
        for k in DOTS {
            let x = f32::from(k) * 10.0 + 1.0;
            let after = columns.partition_point(|column| column.place[0] < x);
            let column = columns.get(after).filter(|_| after > 0);
            let (color, alpha) = self.white(x, y, 0.75 * pale, column);
            for (dx, on_x) in [(-all_long, 0.0), (-long, 1.0), (long, 1.0), (all_long, 0.0)] {
                for (dy, on_y) in [(-all_high, 0.0), (-high, 1.0), (high, 1.0), (all_high, 0.0)] {
                    let on: f32 = on_x * on_y;
                    let color = plus([0.0; 3], color, on);
                    mesh.vertices
                        .push(self.corner(x + dx, y + dy, color, alpha * on));
                }
            }
        }
        cells(mesh, first, 4);
    }

    /// White over the layers of `column` at `x`, `y`, as a part of the sheet that comes out of the tile.
    fn white(&self, x: f32, y: f32, cover: f32, column: Option<&Column>) -> (Rgb, f32) {
        let mut covers = [0.0; 3];
        if let Some(column) = column {
            let [_, heights @ ..] = column.place;
            for ((cover, full), height) in covers.iter_mut().zip(COVER).zip(heights) {
                *cover = if y > height { full } else { 0.0 };
            }
        }
        let (color, alpha) = self.sheet(y, covers);
        let (color, alpha) = (plus([0.0; 3], color, self.young(x)), alpha * self.young(x));
        // The sheet is already on the tile, faded by `out`: this is what turns it into the same sheet
        // with the white on it.
        let out = fade(x);
        let hidden = out * cover * (1.0 - alpha) / (1.0 - out * alpha).max(1e-6);
        let white = plus([out * cover; 3], color, out * (hidden - cover));
        (white, hidden)
    }
}

/// How far the relief has come out of the tile.
fn fade(x: f32) -> f32 {
    let [from, bend, whole] = FADE;
    0.05 * seg(x, from, bend) + 0.95 * seg(x, bend, whole)
}

/// Half of the full part and half of the whole of a line `size` thick with soft edges, and how pale it
/// is when it is thinner than a pixel.
fn stroke(size: f32, soft: f32) -> (f32, f32, f32) {
    let pale = (2.0 * size / (size + soft)).min(1.0);
    (((size - soft) / 2.0).max(0.0), (size + soft) / 2.0, pale)
}
