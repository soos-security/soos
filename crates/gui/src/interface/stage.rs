//! The stage behind the tiles: the cascade, its slow light, and the blurred copy that fills the
//! glass (`Docs/UI_DESIGN.md`). The drawings come from `soos-scene`; this file only decides when the
//! light moves and hands the triangles to egui.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "GUI coordinate calculations on bounded f32 values, and some thousands of corners"
)]

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, layers::ShapeIdx, pos2, vec2, Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect,
    Shape, TextureHandle, TextureId, TextureOptions, Ui, Vec2,
};
use soos_scene::{Bands, Fit, Opening, GLASS_SIZE, OPENING_START_S};

use super::glass::Glass;
use crate::motion;

/// Time between two steps of the light: too small to be seen, slow enough to cost little.
pub const TICK: Duration = Duration::from_millis(50);
/// Moment of the light that is shown first, and the only one under reduced motion.
const STILL_S: f64 = 12.0;

/// Triangles of `soos-scene` as egui paints them; the memory is kept from one frame to the next.
#[derive(Default)]
pub struct Triangles(Arc<Mesh>);

impl Triangles {
    /// Copies `from`, whose place (0, 0) is `origin` in the window.
    pub fn set(&mut self, from: &soos_scene::Mesh, origin: Pos2, texture: TextureId) {
        let to = Arc::make_mut(&mut self.0);
        to.clear();
        to.texture_id = texture;
        to.indices.extend_from_slice(&from.indices);
        to.vertices
            .extend(from.vertices.iter().map(|v| corner(v, origin)));
    }

    /// Paints them.
    pub fn paint(&self, painter: &Painter) -> ShapeIdx {
        painter.add(Shape::Mesh(Arc::clone(&self.0)))
    }
}

fn corner(from: &soos_scene::Vertex, origin: Pos2) -> egui::epaint::Vertex {
    let [r, g, b, a] = from.color;
    egui::epaint::Vertex {
        pos: origin + vec2(from.x, from.y),
        uv: pos2(from.u, from.v),
        color: Color32::from_rgba_premultiplied(r, g, b, a),
    }
}

/// The part of the cascade at rest that is seen: what lies under opaque tiles is not painted.
#[derive(Default)]
struct Seen {
    drawn: Triangles,
    /// Number, in the cascade, of each corner of `drawn`.
    corners: Vec<u32>,
    /// The tiles that `drawn` was cut for.
    under: Vec<Rect>,
}

impl Seen {
    /// Cuts `from` for a `window` where `under` hides all that lies in it. The triangles that stay are
    /// the same, in the same order.
    fn cut(&mut self, from: &soos_scene::Mesh, window: Rect, under: &[Rect]) {
        self.under.clear();
        self.under.extend_from_slice(under);
        self.corners.clear();
        let to = Arc::make_mut(&mut self.drawn.0);
        to.clear();
        let mut numbers = vec![None; from.vertices.len()];
        for triangle in from.indices.as_chunks::<3>().0 {
            let places = triangle.map(|i| {
                let v = from.vertices.get(i as usize).copied().unwrap_or_default();
                window.min + vec2(v.x, v.y)
            });
            let place = Rect::from_points(&places);
            if !place.intersects(window) || under.iter().any(|tile| tile.contains_rect(place)) {
                continue;
            }
            for i in triangle {
                let (Some(v), Some(number)) =
                    (from.vertices.get(*i as usize), numbers.get_mut(*i as usize))
                else {
                    continue;
                };
                let number = *number.get_or_insert_with(|| {
                    to.vertices.push(corner(v, window.min));
                    self.corners.push(*i);
                    self.corners.len() as u32 - 1
                });
                to.indices.push(number);
            }
        }
    }

    /// Gives what was cut the colours that `from` holds now.
    fn color(&mut self, from: &soos_scene::Mesh) {
        let to = Arc::make_mut(&mut self.drawn.0);
        for (to, i) in to.vertices.iter_mut().zip(&self.corners) {
            if let Some(v) = from.vertices.get(*i as usize) {
                to.color = corner(v, Pos2::ZERO).color;
            }
        }
    }
}

/// The cascade while the start-up plays: made when it starts to show, dropped when it is over.
struct Orgue {
    opening: Opening,
    blur: soos_scene::Glass,
    placed: Option<(Vec2, f32)>,
}

/// The cascade of the window.
pub struct Stage {
    bands: Bands,
    blur: soos_scene::Glass,
    orgue: Option<Box<Orgue>>,
    drawn: Triangles,
    seen: Seen,
    /// Where the cascade at rest is in the paint list of this frame.
    layer: Option<ShapeIdx>,
    /// The opaque tiles of the last frame.
    tiles: Vec<Rect>,
    texture: Option<TextureHandle>,
    fit: Fit,
    /// Size of the window and of one physical pixel, in points, that the places were computed for.
    placed: Option<(Vec2, f32)>,
    /// Moment of the light, in seconds.
    moment: f64,
    /// Time of the window at the last step of the light; `None` while it stands still.
    stepped: Option<f64>,
    /// The last step of the light left the glass as it was.
    odd: bool,
}

impl Default for Stage {
    fn default() -> Self {
        let bands = Bands::new();
        Self {
            blur: soos_scene::Glass::new(&bands),
            orgue: None,
            bands,
            drawn: Triangles::default(),
            seen: Seen::default(),
            layer: None,
            tiles: Vec::new(),
            texture: None,
            fit: Fit::cover(1.0, 1.0),
            placed: None,
            moment: STILL_S,
            stepped: None,
            odd: false,
        }
    }
}

impl Stage {
    /// Paints the cascade over the whole window and returns the glass of the tiles. `opening` is the
    /// clock of the start-up while it plays.
    pub fn paint(&mut self, ui: &Ui, opening: Option<f32>) -> Glass {
        let ctx = ui.ctx();
        let window = ctx.content_rect();
        let place = Some((window.size(), 1.0 / ctx.pixels_per_point().max(0.1)));
        self.layer = None;
        let tiles = std::mem::take(&mut self.tiles);
        if let Some(at) = opening {
            return self.open(ui, at, window, place);
        }
        let opened = self.orgue.take().is_some();
        let moved = self.advance(ctx) || opened || self.texture.is_none();
        let resized = self.placed != place;
        if let (true, Some((size, pixel))) = (resized, place) {
            self.fit = Fit::cover(size.x, size.y);
            self.bands.place(self.fit, pixel);
            self.placed = place;
        }
        if moved {
            self.bands.rest(self.moment);
            // Three quarters of the glass are pale: its light moves four times less than that of the
            // cascade, so every second step is enough.
            self.odd = !self.odd && !opened && self.texture.is_some();
            if !self.odd {
                self.blur.update(&self.bands);
                show_glass(&mut self.texture, ctx, &self.blur);
            }
        }
        if resized || opened || self.seen.under != tiles {
            self.seen.cut(self.bands.mesh(), window, &tiles);
        } else if moved {
            self.seen.color(self.bands.mesh());
        }
        self.layer = Some(self.seen.drawn.paint(ui.painter()));
        self.glass(window.min)
    }

    /// Tells which opaque `tiles` this frame has painted over the cascade: what they hide is left out.
    /// To call in every frame, after [`Self::paint`], which starts from the tiles of the last one.
    pub fn hide_under(&mut self, ui: &Ui, tiles: Vec<Rect>) {
        let Some(layer) = self.layer else {
            return;
        };
        if self.seen.under != tiles {
            self.seen
                .cut(self.bands.mesh(), ui.ctx().content_rect(), &tiles);
            ui.painter()
                .set(layer, Shape::Mesh(Arc::clone(&self.seen.drawn.0)));
        }
        self.tiles = tiles;
    }

    /// The same `at` seconds after the start. The logo covers the window at first: nothing is drawn.
    fn open(&mut self, ui: &Ui, at: f32, window: egui::Rect, place: Option<(Vec2, f32)>) -> Glass {
        if let (true, Some((size, pixel))) = (at >= OPENING_START_S, place) {
            let orgue = self.orgue.get_or_insert_with(|| {
                let opening = Opening::new();
                Box::new(Orgue {
                    blur: soos_scene::Glass::of_opening(&opening),
                    opening,
                    placed: None,
                })
            });
            if orgue.placed != place {
                self.fit = Fit::cover(size.x, size.y);
                orgue.opening.place(self.fit, pixel);
                orgue.placed = place;
                self.placed = None;
            }
            self.moment += f64::from(ui.input(|i| i.stable_dt).clamp(0.0, 0.05));
            orgue.opening.light(at, self.moment);
            orgue.blur.follow(&orgue.opening);
            show_glass(&mut self.texture, ui.ctx(), &orgue.blur);
            self.drawn
                .set(orgue.opening.mesh(), window.min, TextureId::default());
            self.drawn.paint(ui.painter());
        }
        self.glass(window.min)
    }

    /// Moves the light when its time has come. It stands still under reduced motion, and while the
    /// window is not in front: Wayland tells an app neither that it is minimised nor covered.
    fn advance(&mut self, ctx: &Context) -> bool {
        let (now, front, frame) = ctx.input(|i| (i.time, i.focused, f64::from(i.predicted_dt)));
        if motion::prefs(ctx).reduced || !front {
            self.stepped = None;
            return false;
        }
        let past = now - *self.stepped.get_or_insert(now);
        let tick = TICK.as_secs_f64();
        let due = past >= tick * 0.9;
        // egui takes the time of one frame off every wait: without it, a third more pictures.
        let left = if due { tick } else { tick - past } + frame;
        ctx.request_repaint_after(Duration::from_secs_f64(left.clamp(0.0, 1.0)));
        if !due {
            return false;
        }
        self.stepped = Some(now);
        // After a long wait the light goes on from where it was: no jump.
        self.moment += past.min(0.25);
        true
    }

    fn glass(&self, window: Pos2) -> Glass {
        // The place in the picture is a straight line of the place in the window.
        let at = |p: f32| {
            let [x, y] = self.fit.to_frame([p, p]);
            vec2(x / soos_scene::FRAME[0], y / soos_scene::FRAME[1])
        };
        let origin = at(0.0);
        let scale = (at(1000.0) - origin) / 1000.0;
        Glass {
            texture: self
                .texture
                .as_ref()
                .map(TextureHandle::id)
                .unwrap_or_default(),
            origin: (origin - window.to_vec2() * scale).to_pos2(),
            scale,
        }
    }
}

/// Puts the blurred picture in `texture`.
fn show_glass(texture: &mut Option<TextureHandle>, ctx: &Context, blur: &soos_scene::Glass) {
    let pixels = blur.pixels().iter();
    let image = ColorImage::new(
        GLASS_SIZE,
        pixels
            .map(|&[r, g, b, _]| Color32::from_rgb(r, g, b))
            .collect(),
    );
    match texture {
        Some(texture) => texture.set(image, TextureOptions::LINEAR),
        None => *texture = Some(ctx.load_texture("soos_glass", image, TextureOptions::LINEAR)),
    }
}
