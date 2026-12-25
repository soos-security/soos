//! The relief of the match score: the last twelve seconds in three layers, and the figure on screen.

use crate::paint::{clamp01, finite, mix, mix3, seg, Mesh, Rgb, Spring, Vertex, BLUE, PINK};
use crate::pipes::{bytes, cells, notch, plus, TURNS};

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
/// After this long without a reading, or without a painted frame, what is on screen is no longer true.
const BREAK_S: f32 = 1.0;
/// Shortest time between two figures.
const FIGURE_S: f32 = 0.33;

/// Most columns between two points.
const CUTS: u8 = 10;
/// 45 curves on screen, two crossings for each of the three pairs of layers in each of them, and the
/// round corner.
const MOST_COLUMNS: usize = 45 * (CUTS as usize + 12) + 1 + TURNS.len();
/// Corners of a column: two for each layer, and two for its foot.
const ROWS: usize = 8;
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
    /// Radius of the bottom right corner, in points.
    radius: f32,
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
            radius: 0.0,
            columns: Vec::with_capacity(MOST_COLUMNS),
            mesh: Mesh {
                vertices: Vec::with_capacity(MOST_CORNERS),
                indices: Vec::with_capacity(MOST_CORNERS * 6),
            },
        }
    }

    /// Gives the bottom right corner the radius of the tile, in points. It is square until then.
    pub fn round(&mut self, radius: f32) {
        self.radius = finite(radius).max(0.0);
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
            (Some(relief), Some(reading)) => {
                relief.last = reading;
                relief.silent = None;
            }
            (relief, reading) => *relief = reading.map(Relief::new),
        }
    }

    /// Lets the `dt` seconds since the last call pass. `still`: the relief moves one point at a time,
    /// without sliding or fading. False: the picture waits for the next reading. When none comes for a
    /// second everything goes, so the caller keeps calling while the analysis is silent.
    pub fn step(&mut self, dt: f32, still: bool) -> bool {
        let Some(relief) = &mut self.relief else {
            return false;
        };
        let dt = finite(dt).max(0.0);
        if dt >= BREAK_S {
            // What was on screen before the gap is not the last twelve seconds any more.
            *relief = Relief::new(relief.last);
            return !still;
        }
        // A reading that came since the last call is new, however long ago that call was.
        let silent = relief.silent.map_or(0.0, |silent| silent + dt);
        relief.silent = Some(silent);
        relief.step(dt, still);
        if silent >= BREAK_S {
            self.relief = None;
        }
        self.relief.is_some() && !still
    }

    /// The figure on screen, in percent: always a real reading, never a mean nor a step between two.
    pub fn figure(&self) -> Option<u8> {
        self.relief.as_ref().map(|relief| relief.figure)
    }

    /// The drawing of a tile of `width` x `height` points, 0,0 at its top left. It never leaves the tile
    /// and comes out of it on the left, under a figure that is drawn `height / 189` points to a frame
    /// pixel, `width / 346` at most. `pixel` is the size of a physical pixel in points.
    pub fn draw(&mut self, width: f32, height: f32, pixel: f32) -> &Mesh {
        self.mesh.clear();
        self.columns.clear();
        let sizes = [width, height, pixel];
        if let Some(relief) = &self.relief {
            if sizes.iter().all(|x| x.is_finite() && *x > 0.0) {
                let (across, down) = (width / WIDE, height / HIGH);
                // In a tall tile the figure is wider: the relief comes out further to the right.
                let figure = down.clamp(across, 2.0 * across);
                let [from, bend, whole] = FADE.map(|x| x * figure);
                let tile = Tile {
                    width,
                    height,
                    pixel,
                    unit: [across, down],
                    fade: [from, bend, whole.min(610.0 * across)],
                    radius: self.radius.min(width / 2.0).min(height / 2.0),
                    sheets: sheets(relief.tint),
                    start: relief.left(relief.count.saturating_sub(1)) * across,
                };
                relief.trace(&mut self.columns, tile.unit, from);
                tile.turn(&mut self.columns);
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
    /// Time from it to the last step. `None`: it came after that step.
    silent: Option<f32>,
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
            silent: None,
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

        self.age += dt;
        while self.age >= POINT_S {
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
    fn point(&self, i: usize, unit: [f32; 2]) -> Place {
        let [far, middle, near] = [24, 10, 1].map(|n| {
            let part = self.points.iter().take(self.count).skip(i).take(n);
            let (sum, n) = part.fold((0.0, 0.0), |(sum, n), score| (sum + score, n + 1.0));
            sum / f32::max(n, 1.0)
        });
        place(unit, self.left(i), far, middle, near)
    }

    /// Distance of point `i` from the left, in frame pixels.
    fn left(&self, i: usize) -> f32 {
        WIDE - (self.slid + i as f32 * POINT_S) * SLIDE
    }

    /// Follows the three layers from `begin` to the right end, in points.
    fn trace(&self, columns: &mut Vec<Column>, unit: [f32; 2], begin: f32) {
        let score = clamp01(self.head.value);
        let end = place(unit, WIDE, score, score, score);
        let [_, far, middle, _] = between(self.point(0, unit), end, 0.3);
        let head = [end[0], far, middle, end[3]];

        let points = (0..self.count).rev().map(|i| self.point(i, unit));
        let mut points = points.chain([head]);
        let (Some(mut from), Some(mut bend)) = (points.next(), points.next()) else {
            return;
        };
        for next in points {
            let to = between(bend, next, 0.5);
            if to[0] > begin {
                curve(columns, from, bend, to);
            }
            (from, bend) = (to, next);
        }
        let middle = between(from, bend, 0.5);
        curve(columns, from, middle, bend);
        add(columns, at(from, middle, bend, 1.0));
    }
}

/// Distance from the left, then heights, downwards, of the far, middle and near layers, in points.
type Place = [f32; 4];

/// The layers lie 9 frame pixels apart.
fn place([across, down]: [f32; 2], x: f32, far: f32, middle: f32, near: f32) -> Place {
    [
        x * across,
        (height(far) - 18.0) * down,
        (height(middle) - 9.0) * down,
        height(near) * down,
    ]
}

/// Height in the tile, downwards, of a share of one, in frame pixels.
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

impl Column {
    /// The column at the share `way` between this one and `to`.
    fn towards(self, to: Self, way: f32) -> Self {
        Self {
            place: between(self.place, to.place, way),
            slope: between(self.slope, to.slope, way),
        }
    }
}

/// Place `t` of the curve from `from` to `to` that `bend` pulls.
fn at(from: Place, bend: Place, to: Place, t: f32) -> Column {
    /// Steeper than any fall between two points. Only the very end of the relief could pass it.
    const STEEPEST: f32 = 30.0;
    let (a, b) = (between(from, bend, t), between(bend, to, t));
    let run = (b[0] - a[0]).max(1e-3);
    let slope = |rise: f32| (rise / run).clamp(-STEEPEST, STEEPEST);
    Column {
        place: between(a, b, t),
        slope: [slope(b[1] - a[1]), slope(b[2] - a[2]), slope(b[3] - a[3])],
    }
}

/// Adds that curve without its end, with more columns where it turns more: the straight pieces stay
/// within an eighth of a point of it.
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
        columns.extend([way - 0.01, way + 0.01].map(|way| from.towards(to, clamp01(way))));
    }
    columns.push(to);
}

/// Some of the layers, one over the other, as one sheet: its colours high in the tile and at its foot,
/// premultiplied by its alpha.
type Sheet = (Rgb, Rgb, f32);

/// Marks of the far, middle and near layers. Their sum names a set of layers.
const LAYERS: [usize; 3] = [1, 2, 4];

/// The sheet of every set of layers. The fade on the left applies to a sheet: layers faded one by one
/// would hide more of the tile.
fn sheets(tint: f32) -> [Sheet; 8] {
    let color = |c: [u8; 3]| c.map(|part| f32::from(part) / 255.0);
    let [pale, soft, deep] = [[186, 190, 210], [142, 152, 182], [96, 112, 150]].map(color);
    let lit = |grey: Rgb, light: Rgb| mix3(grey, light, tint);
    let looks = [
        (lit(pale, color([244, 190, 232])), lit(pale, PINK), 0.55),
        (
            lit(pale, color([196, 140, 222])),
            lit(soft, color([118, 116, 214])),
            0.70,
        ),
        (lit(soft, color([120, 104, 214])), lit(deep, BLUE), 0.92),
    ];
    let mut sheets = [Sheet::default(); 8];
    for (set, sheet) in sheets.iter_mut().enumerate() {
        for ((high, low, cover), layer) in looks.into_iter().zip(LAYERS) {
            if set & layer != 0 {
                let (top, foot, alpha) = *sheet;
                *sheet = (
                    mix3(top, high, cover),
                    mix3(foot, low, cover),
                    mix(alpha, 1.0, cover),
                );
            }
        }
    }
    sheets
}

/// The tile of one frame, in points, downwards from its top.
struct Tile {
    width: f32,
    height: f32,
    pixel: f32,
    /// Points in a frame pixel, across and down.
    unit: [f32; 2],
    /// [`FADE`] in this tile.
    fade: [f32; 3],
    /// Radius of the bottom right corner.
    radius: f32,
    sheets: [Sheet; 8],
    /// Left end of the relief.
    start: f32,
}

impl Tile {
    /// Points in a frame pixel for the lines, which stay as thick on every side of a stretched tile.
    fn fine(&self) -> f32 {
        self.unit[0].min(self.unit[1])
    }

    /// Foot of the tile at `x`, `beyond` pixels outside its round corner.
    fn foot(&self, x: f32, beyond: f32) -> f32 {
        self.height - notch(self.width - x, self.radius, beyond * self.pixel)
    }

    fn corner(&self, x: f32, y: f32, color: [u8; 4]) -> Vertex {
        let x = x.min(self.width);
        Vertex {
            x: finite(x),
            y: finite(y.max(0.0).min(self.height)),
            color,
            ..Vertex::default()
        }
    }

    /// Adds columns where the round corner turns.
    fn turn(&self, columns: &mut Vec<Column>) {
        for share in TURNS {
            let x = self.width - self.radius * share;
            let to = columns.partition_point(|column| column.place[0] < x);
            let from = to.saturating_sub(1);
            if let Some(&[a, b]) = columns.get(from..=to) {
                columns.insert(to, a.towards(b, seg(x, a.place[0], b.place[0])));
            }
        }
    }

    /// How far the relief has come out of the tile. The left end of one that does not fill it yet is soft.
    fn out(&self, x: f32) -> f32 {
        self.fade(x) * self.young(x)
    }

    fn fade(&self, x: f32) -> f32 {
        let [from, bend, whole] = self.fade;
        0.05 * seg(x, from, bend) + 0.95 * seg(x, bend, whole)
    }

    fn young(&self, x: f32) -> f32 {
        seg(x, self.start, self.start + 38.0 * self.unit[0])
    }

    /// Colour and alpha of a set of layers at the height `y`.
    fn sheet(&self, y: f32, set: usize) -> (Rgb, f32) {
        let (top, foot, alpha) = self.sheets.get(set).copied().unwrap_or_default();
        let down = seg(y, 20.0 * self.unit[1], self.height);
        (mix3(top, foot, down), alpha)
    }

    fn relief(&self, mesh: &mut Mesh, columns: &[Column]) {
        let [far_layer, middle_layer, near_layer] = LAYERS;
        let first = mesh.vertices.len();
        for column in columns {
            let [x, far, middle, near] = column.place;
            let [far_slope, middle_slope, _] = column.slope;
            let (out, foot) = (self.out(x), self.foot(x, -0.5));
            // An edge fades over one physical pixel, measured across it. The white line hides the edge
            // of the near layer.
            let soft = |slope: f32| self.pixel / 2.0 * (1.0 + slope * slope).sqrt();
            let mut edges = [
                (far, soft(far_slope), far_layer),
                (middle, soft(middle_slope), middle_layer),
                (near, 0.0, near_layer),
            ];
            edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));

            let (mut set, mut last) = (0, 0.0_f32);
            let mut corner = |y: f32, set: usize| {
                last = last.max(y).min(foot);
                let (color, alpha) = self.sheet(last, set);
                let color = bytes(plus([0.0; 3], color, out), alpha * out);
                mesh.vertices.push(self.corner(x, last, color));
            };
            for (y, soft, layer) in edges {
                corner(y - soft, set);
                set |= layer;
                corner(y + soft, set);
            }
            corner(self.height, set);
            // The round corner fades over a pixel as well. Elsewhere this row lies on the one before.
            let edge = self.corner(x, self.foot(x, 0.5), [0; 4]);
            mesh.vertices.push(edge);
        }
        cells(mesh, first, ROWS);
    }

    /// The white line along the near layer.
    fn line(&self, mesh: &mut Mesh, columns: &[Column]) {
        let fine = self.fine();
        let (full, whole, pale) = stroke(3.0 * fine, self.pixel);
        let first = mesh.vertices.len();
        for column in columns {
            let ([x, .., near], [.., slope]) = (column.place, column.slope);
            let (long, out) = ((1.0 + slope * slope).sqrt(), self.out(x));
            // The near layer starts in the middle of the line.
            let [above, below] = [near - fine / long, near + fine / long]
                .map(|y| self.white(y, 0.90 * pale, Some(column), out, 1.0));
            for (away, color) in [
                (-whole, [0; 4]),
                (-full, above),
                (0.0, above),
                (0.0, below),
                (full, below),
                (whole, [0; 4]),
            ] {
                let (x, y) = (x - away * slope / long, near + away / long);
                let y = y.min(self.foot(x, -0.5));
                mesh.vertices.push(self.corner(x, y, color));
            }
        }
        cells(mesh, first, 6);
    }

    /// The dotted line at the height of the threshold.
    fn threshold(&self, mesh: &mut Mesh, columns: &[Column], threshold: f32) {
        let ([across, down], fine) = (self.unit, self.fine());
        // A dot is 2 frame pixels long with round ends, 1.5 high; this rectangle has the same surface.
        let (long, all_long, _) = stroke(3.18 * fine, self.pixel);
        let (high, all_high, pale) = stroke(1.5 * fine, self.pixel);
        let y = height(threshold) * down;
        let first = mesh.vertices.len();
        for k in DOTS {
            let x = (f32::from(k) * 10.0 + 1.0) * across;
            let after = columns.partition_point(|column| column.place[0] < x);
            let column = columns.get(after).filter(|_| after > 0);
            let dot = self.white(y, 0.75 * pale, column, self.fade(x), self.young(x));
            for dx in [-all_long, -long, long, all_long] {
                for dy in [-all_high, -high, high, all_high] {
                    let inside = dx.abs() == long && dy.abs() == high;
                    let color = if inside { dot } else { [0; 4] };
                    let (x, y) = (x + dx, y + dy);
                    let y = y.min(self.foot(x, -0.5));
                    mesh.vertices.push(self.corner(x, y, color));
                }
            }
        }
        cells(mesh, first, 4);
    }

    /// White over the layers of `column` at the height `y`, as a part of the sheet that comes out of the
    /// tile: `out` fades them both, `own` the layers alone.
    fn white(&self, y: f32, cover: f32, column: Option<&Column>, out: f32, own: f32) -> [u8; 4] {
        let mut set = 0;
        if let Some(column) = column {
            let [_, heights @ ..] = column.place;
            for (height, layer) in heights.into_iter().zip(LAYERS) {
                if y > height {
                    set |= layer;
                }
            }
        }
        let (color, alpha) = self.sheet(y, set);
        let (color, alpha) = (plus([0.0; 3], color, own), alpha * own);
        // The layers are on the tile already: this turns them into the same sheet with the white on it.
        let hidden = out * cover * (1.0 - alpha) / (1.0 - out * alpha).max(1e-6);
        let white = plus([out * cover; 3], color, out * (hidden - cover));
        bytes(white, hidden)
    }
}

/// Half of the full part and half of the whole of a line `size` thick with soft edges, and how pale it
/// is when it is thinner than a pixel.
fn stroke(size: f32, soft: f32) -> (f32, f32, f32) {
    let pale = (2.0 * size / (size + soft)).min(1.0);
    (((size - soft) / 2.0).max(0.0), (size + soft) / 2.0, pale)
}
