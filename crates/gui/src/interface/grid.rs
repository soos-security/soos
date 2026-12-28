//! The grid of the window: the design frame (2559 x 1449) laid on a window of any size. Pure.
//!
//! One design pixel is [`Unit::u`] points. Tabs, tiles and margins come from the same numbers, so
//! their edges always meet. In a low window the decoration gives its place first, then leaves.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use eframe::egui::{self, pos2, vec2, FontFamily, FontId, Pos2, Rect};

/// Width of the design frame.
const FRAME: f32 = 2559.0;
/// Margin left and right of the tiles, in design pixels.
const MARGIN: f32 = 71.4;
/// Width of the right column, of the list of the settings and of a pair of tabs.
const COLUMN: f32 = 715.0;
/// Gap between two tiles.
pub const GUTTER: f32 = 23.1;
/// Top of the tiles.
const TOP: f32 = 122.0;
/// Free space under the tiles.
const BOTTOM: f32 = 53.0;
/// Height of the bar.
pub const BAR: f32 = 72.8;
/// Half the width of the notch at the top edge, and its height.
pub const NOTCH: [f32; 2] = [375.7, 93.1];
/// Height of the tiles in the design frame.
const BODY: f32 = 1274.0;
/// Under this height a decoration is no longer readable: it leaves.
const DECORATION_MIN: f32 = 250.0;

/// Sizes of this window: points per design pixel, for places and for letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    /// Points per design pixel.
    pub u: f32,
    /// The same for letters, which never shrink under a readable size.
    pub text: f32,
}

impl Unit {
    /// The unit of a window of `size` points.
    pub fn new(size: egui::Vec2) -> Self {
        let fit = (size.x / FRAME).min(size.y / 1240.0);
        let u = if fit.is_finite() {
            fit.clamp(0.40, 1.0)
        } else {
            0.5
        };
        Self {
            u,
            text: u.max(0.46),
        }
    }

    /// `v` design pixels in points.
    pub fn px(self, v: f32) -> f32 {
        v * self.u
    }

    /// A size in design pixels, in points, that follows the letters.
    pub fn line(self, v: f32) -> f32 {
        v * self.text
    }

    /// Letters of `size` design pixels, weight 400.
    pub fn font(self, size: f32) -> FontId {
        FontId::new(size * self.text, FontFamily::Proportional)
    }

    /// Letters of `size` design pixels, weight 500.
    pub fn medium(self, size: f32) -> FontId {
        FontId::new(size * self.text, FontFamily::Name(MEDIUM.into()))
    }

    /// Corner of a tile, a field and a button. egui stores whole points.
    pub fn radius(self) -> egui::CornerRadius {
        self.corner(12.5)
    }

    /// Any other corner, in design pixels.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the value is clamped to 0..=255 just before the cast"
    )]
    pub fn corner(self, v: f32) -> egui::CornerRadius {
        egui::CornerRadius::same((v * self.u).round().clamp(0.0, 255.0) as u8)
    }
}

/// Name of the font family of the titles, labels and buttons.
pub const MEDIUM: &str = "soos-medium";

/// The tiles of a page: the last one is the decoration, absent when there is no room for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiles {
    /// The tiles, in reading order.
    pub all: [Option<Rect>; 4],
}

impl Tiles {
    fn new(tiles: &[Option<Rect>]) -> Self {
        let mut all = [None; 4];
        for (slot, tile) in all.iter_mut().zip(tiles) {
            *slot = *tile;
        }
        Self { all }
    }

    /// Tile `index`, or an empty rectangle.
    pub fn get(&self, index: usize) -> Rect {
        self.all
            .get(index)
            .copied()
            .flatten()
            .unwrap_or(Rect::NOTHING)
    }

    /// The tiles that are drawn.
    pub fn iter(&self) -> impl Iterator<Item = Rect> + '_ {
        self.all.iter().filter_map(|tile| *tile)
    }
}

/// The grid of one window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// Sizes of this window.
    pub unit: Unit,
    /// The whole window.
    pub window: Rect,
    /// Where the tiles go.
    pub body: Rect,
}

impl Grid {
    /// The grid of `window`; `notices` is the height, in points, kept above the tiles.
    pub fn new(window: Rect, notices: f32) -> Self {
        let unit = Unit::new(window.size());
        let top = window.min.y + unit.px(TOP) + notices.max(0.0);
        let body = Rect::from_min_max(
            pos2(window.min.x + unit.px(MARGIN), top),
            pos2(
                window.max.x - unit.px(MARGIN),
                (window.max.y - unit.px(BOTTOM)).max(top),
            ),
        );
        Self { unit, window, body }
    }

    /// The strip of the notices, `height` points high, above the tiles.
    pub fn notices(&self, height: f32) -> Rect {
        let top = self.window.min.y + self.unit.px(TOP);
        Rect::from_min_max(
            pos2(self.body.min.x, top),
            pos2(self.body.max.x, top + height.max(0.0)),
        )
    }

    /// The bar at the top.
    pub fn bar(&self) -> Rect {
        Rect::from_min_size(
            self.window.min,
            vec2(self.window.width(), self.unit.px(BAR)),
        )
    }

    /// The box of the notch that carries the logo.
    pub fn notch(&self) -> Rect {
        let center = self.window.center().x;
        let half = self.unit.px(NOTCH[0]);
        Rect::from_min_max(
            pos2(center - half, self.window.min.y),
            pos2(center + half, self.window.min.y + self.unit.px(NOTCH[1])),
        )
    }

    /// The pill of tab `index` (0 to 3): two on the left, two on the right of the notch. A pair is as
    /// wide as the column under it, or as the notch lets it be.
    pub fn tab(&self, index: usize) -> Rect {
        let px = |v: f32| self.unit.px(v);
        let free = self.notch().min.x - self.body.min.x - 2.0 * px(GUTTER);
        let width = ((self.column() - px(GUTTER)).min(free) / 2.0).max(0.0);
        let left = match index {
            0 => self.body.min.x,
            1 => self.body.min.x + width + px(GUTTER),
            2 => self.body.max.x - 2.0 * width - px(GUTTER),
            _ => self.body.max.x - width,
        };
        let top = self.window.min.y + px((BAR - 39.0) / 2.0);
        Rect::from_min_size(pos2(left, top), vec2(width, px(39.0)))
    }

    /// Width of the right column and of the list of the settings: their share of the design frame, in
    /// a window that is wider than it too.
    fn column(&self) -> f32 {
        let share = COLUMN / (FRAME - 2.0 * MARGIN);
        self.unit.px(COLUMN).max(self.body.width() * share)
    }

    /// The large tile on the left of the right column.
    fn main(&self) -> Rect {
        let right = self.body.max.x - self.column() - self.unit.px(GUTTER);
        Rect::from_min_max(self.body.min, pos2(right, self.body.max.y))
    }

    /// Stacks the right column. A tile is (design height, least height in points): heights follow
    /// the window but never go under that least one. The last tile is the decoration: it takes what
    /// is left, or leaves when that is too little.
    fn stack<const N: usize>(&self, tiles: [(f32, f32); N]) -> [Option<Rect>; N] {
        let gap = self.unit.px(GUTTER);
        let scale = self.body.height() / BODY;
        let heights = tiles.map(|(height, least)| (height * scale).max(least));
        let used: f32 = heights.iter().rev().skip(1).map(|h| h + gap).sum();
        let decorated = self.body.height() - used >= self.unit.px(DECORATION_MIN);
        let shown = if decorated { N } else { N.saturating_sub(1) };
        let mut top = self.body.min.y;
        let mut placed = [None; N];
        for (index, (slot, height)) in placed.iter_mut().zip(heights).take(shown).enumerate() {
            let bottom = if index + 1 == shown {
                self.body.max.y
            } else {
                (top + height).min(self.body.max.y)
            };
            *slot = Some(Rect::from_min_max(
                pos2(self.body.max.x - self.column(), top),
                pos2(self.body.max.x, bottom),
            ));
            top = (bottom + gap).min(self.body.max.y);
        }
        placed
    }

    /// Live: picture, analysis (which needs `rows` lines), score, avatar.
    pub fn live(&self, rows: usize) -> Tiles {
        #[allow(clippy::cast_precision_loss, reason = "at most a dozen lines")]
        let need = self.unit.px(68.0 + 58.0) + self.unit.line(44.0) * rows as f32;
        let score = self.unit.px(24.0) + self.unit.line(150.0);
        let [analysis, score, avatar] = self.stack([(504.2, need), (211.7, score), (511.9, 0.0)]);
        Tiles::new(&[Some(self.main()), analysis, score, avatar])
    }

    /// Enrollment: picture, form, avatar. The form takes the place of the analysis (of `rows`
    /// lines) and of the score, so that the avatar stays where it is when the page changes.
    pub fn enroll(&self, rows: usize) -> Tiles {
        let need = self.unit.px(150.0) + self.unit.line(500.0);
        let [_, analysis, score, avatar] = self.live(rows).all;
        let form = analysis.zip(score).map(|(a, s)| a.union(s));
        if form.is_some_and(|form| form.height() >= need) {
            return Tiles::new(&[Some(self.main()), form, avatar]);
        }
        let [form, avatar] = self.stack([(739.0, need), (511.9, 0.0)]);
        Tiles::new(&[Some(self.main()), form, avatar])
    }

    /// Profiles: list, details, faces on this PC.
    pub fn profiles(&self) -> Tiles {
        let need = self.unit.px(150.0) + self.unit.line(500.0);
        let [details, faces] = self.stack([(739.0, need), (511.9, 0.0)]);
        Tiles::new(&[Some(self.main()), details, faces])
    }

    /// Settings: list of the sections, page.
    pub fn settings(&self) -> Tiles {
        let right = self.body.min.x + self.column();
        let list = Rect::from_min_max(self.body.min, pos2(right, self.body.max.y));
        let page = Rect::from_min_max(
            pos2(right + self.unit.px(GUTTER), self.body.min.y),
            self.body.max,
        );
        Tiles::new(&[Some(list), Some(page)])
    }

    /// The picture inside its tile: whole, never cropped, never distorted, centred.
    pub fn picture(&self, tile: Rect, aspect: f32) -> Rect {
        let inner = tile.shrink(self.unit.px(15.4));
        let fitted = crate::theme::fit_video(inner, aspect);
        let center = Pos2::new(fitted.center().x, inner.center().y);
        Rect::from_center_size(center, fitted.size())
    }
}
