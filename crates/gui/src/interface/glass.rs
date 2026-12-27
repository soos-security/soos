//! One tile of glass: a soft shadow, the blurred cascade, a white rim lit from the top left.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use std::f32::consts::FRAC_PI_2;
use std::hash::{Hash, Hasher};

use eframe::egui::cache::{ComputerMut, FrameCache};
use eframe::egui::epaint::{RectShape, Vertex, WHITE_UV};
use eframe::egui::{self, pos2, vec2, Color32, Context, Mesh, Pos2, Rect, Shape, TextureId, Vec2};
use soos_scene::{Arrival, FRAME};

use super::grid::Unit;

/// Corner of a tile, in design pixels.
pub const RADIUS: f32 = 12.5;
/// Steps of a rounded corner.
const CORNER_STEPS: u8 = 6;
/// Distance from the edge (design pixels, outside) of each row of the shadow.
const SHADOW: [f32; 7] = [0.0, 8.0, 16.0, 26.0, 38.0, 52.0, 72.0];
/// Distance from the edge (negative: inside) and strength of each row of the rim.
const RIM: [(f32, f32); 3] = [(0.0, 1.0), (-0.9, 1.0), (-3.2, 0.0)];
/// Distance from the edge (design pixels, inside) of each row of the light of the opening.
const LIT: [f32; 7] = [0.0, 1.0, 3.0, 5.0, 7.0, 23.0, 46.0];
/// A tile at its place.
const THERE: Arrival = Arrival {
    glass: 1.0,
    text: 1.0,
    rise: 0.0,
    scale: 1.0,
};

/// The blurred cascade, ready to fill tiles.
#[derive(Clone, Copy)]
pub struct Glass {
    /// The small blurred picture of the cascade.
    pub texture: TextureId,
    /// Place of the top left corner of the window in that picture.
    pub origin: Pos2,
    /// Size of one point of the window in that picture.
    pub scale: Vec2,
}

impl Glass {
    fn uv(&self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.scale
    }

    /// The tile `rect`: shadow, fill, rim.
    pub fn tile(&self, rect: Rect, unit: Unit) -> Shape {
        self.layers(rect, unit, THERE, 0.0, 1.0, Color32::TRANSPARENT)
    }

    /// [`Self::tile`], kept as long as a frame asks for the same one.
    pub fn kept(&self, ctx: &Context, rect: Rect, unit: Unit) -> Shape {
        ctx.memory_mut(|memory| {
            let kept = memory.caches.cache::<FrameCache<Shape, Tiles>>();
            kept.get(Tile(*self, rect, unit)).clone()
        })
    }

    /// The glass of `rect`, part of a tile, from clear at its top to whole at its bottom with the
    /// strength `most`: what lies under it fades out.
    pub fn fade(&self, rect: Rect, most: f32) -> Shape {
        let mut mesh = Mesh::with_texture(self.texture);
        let whole = Color32::WHITE.gamma_multiply(most.clamp(0.0, 1.0));
        for (p, color) in [
            (rect.left_top(), Color32::TRANSPARENT),
            (rect.right_top(), Color32::TRANSPARENT),
            (rect.left_bottom(), whole),
            (rect.right_bottom(), whole),
        ] {
            let uv = self.uv(p);
            mesh.vertices.push(Vertex { pos: p, uv, color });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        Shape::mesh(mesh)
    }

    /// The same tile while it arrives: the glass is clear before it carries anything, and the opening
    /// lights it from below with the strength `light` (`soos_scene::tile_light`).
    pub fn arriving(&self, rect: Rect, unit: Unit, arrival: Arrival, light: f32) -> Shape {
        let (picture, [r, g, b, a]) = arrival.layers();
        let over = Color32::from_rgba_premultiplied(r, g, b, a);
        self.layers(rect, unit, arrival, light, picture, over)
    }

    /// `picture`: opacity of the blurred cascade; `over`: colour laid on it.
    fn layers(
        &self,
        rect: Rect,
        unit: Unit,
        arrival: Arrival,
        light: f32,
        picture: f32,
        over: Color32,
    ) -> Shape {
        if !rect.is_positive() {
            return Shape::Noop;
        }
        let fill =
            |color| RectShape::filled(rect, unit.radius(), color).with_round_to_pixels(false);
        let glass = fill(Color32::WHITE.gamma_multiply(picture)).with_texture(
            self.texture,
            Rect::from_min_max(self.uv(rect.min), self.uv(rect.max)),
        );
        let over = if over == Color32::TRANSPARENT {
            Shape::Noop
        } else {
            fill(over).into()
        };
        // The light stands in the middle of the lower border of the frame.
        let to_light = (pos2(0.5, 1.0) - self.uv(rect.center())) * vec2(FRAME[0], FRAME[1]);
        Shape::Vec(vec![
            Shape::mesh(shadow(rect, unit, arrival, light, to_light)),
            glass.into(),
            over,
            Shape::mesh(rim(rect, unit, arrival.glass)),
            Shape::mesh(self.lit(rect, unit, arrival, light)),
        ])
    }

    /// The light of the opening along the three edges that can face it.
    fn lit(&self, rect: Rect, unit: Unit, arrival: Arrival, light: f32) -> Mesh {
        let mut mesh = Mesh::default();
        if light <= 0.0 {
            return mesh;
        }
        // Where it looks, where it starts, where it goes, how long it is.
        for (out, from, along, length) in [
            (Vec2::DOWN, rect.left_bottom(), Vec2::RIGHT, rect.width()),
            (Vec2::LEFT, rect.left_bottom(), Vec2::UP, rect.height()),
            (Vec2::RIGHT, rect.right_bottom(), Vec2::UP, rect.height()),
        ] {
            let columns = (length / unit.px(32.0)).ceil().clamp(2.0, 200.0) as u32;
            for (row, deep) in LIT.into_iter().enumerate() {
                // Two edges meet on the diagonal, inside the round corner.
                let round = (RADIUS * RADIUS - (RADIUS - deep).powi(2)).max(0.0).sqrt();
                let start = unit.px(deep.max(RADIUS - round)).min(length / 2.0);
                let base = mesh.vertices.len() as u32;
                for column in 0..=columns {
                    let share = column as f32 / columns as f32;
                    let p = from + along * egui::lerp(start..=length - start, share)
                        - out * unit.px(deep).min(rect.size().min_elem());
                    let place = self.uv(p).to_vec2() * vec2(FRAME[0], FRAME[1]);
                    let [r, g, b, a] = arrival.edge_light(light, place.into(), out.into(), deep);
                    mesh.colored_vertex(p, Color32::from_rgba_premultiplied(r, g, b, a));
                    if row > 0 && column > 0 {
                        let (here, before) = (base + column, base + column - columns - 1);
                        mesh.add_triangle(before - 1, before, here);
                        mesh.add_triangle(before - 1, here, here - 1);
                    }
                }
            }
        }
        mesh
    }
}

/// A tile that stands still.
#[derive(Clone, Copy)]
struct Tile(Glass, Rect, Unit);

impl Hash for Tile {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let Self(glass, rect, unit) = self;
        glass.texture.hash(state);
        let ends = [glass.origin, glass.scale.to_pos2(), rect.min, rect.max];
        for number in ends.iter().flat_map(|p| [p.x, p.y]) {
            number.to_bits().hash(state);
        }
        [unit.u, unit.text].map(f32::to_bits).hash(state);
    }
}

#[derive(Default)]
struct Tiles;

impl ComputerMut<Tile, Shape> for Tiles {
    fn compute(&mut self, Tile(glass, rect, unit): Tile) -> Shape {
        glass.tile(rect, unit)
    }
}

/// Radius of the corners of `rect`: a small tile cannot be rounder than itself.
fn corner(rect: Rect, unit: Unit) -> f32 {
    unit.px(RADIUS)
        .min(rect.width() / 2.0)
        .min(rect.height() / 2.0)
}

/// Points round `rect` at `offset` design pixels from its edge, clockwise from the top left.
fn outline(rect: Rect, unit: Unit, offset: f32) -> impl Iterator<Item = Pos2> {
    let radius = corner(rect, unit);
    let reach = (radius + unit.px(offset)).max(0.0);
    let inner = rect.shrink(radius);
    [
        (inner.left_top(), 2.0),
        (inner.right_top(), 3.0),
        (inner.right_bottom(), 0.0),
        (inner.left_bottom(), 1.0),
    ]
    .into_iter()
    .flat_map(move |(center, quarter)| {
        (0..=CORNER_STEPS).map(move |step| {
            let angle = (quarter + f32::from(step) / f32::from(CORNER_STEPS)) * FRAC_PI_2;
            center + vec2(angle.cos(), angle.sin()) * reach
        })
    })
}

/// A closed strip round `rect`: one row of points per offset, joined by triangles.
fn ring(
    rect: Rect,
    unit: Unit,
    offsets: impl Iterator<Item = f32>,
    color: impl Fn(usize, Pos2) -> Color32,
) -> Mesh {
    let count = 4 * (u32::from(CORNER_STEPS) + 1);
    let mut mesh = Mesh::default();
    for (row, offset) in offsets.enumerate() {
        let base = mesh.vertices.len() as u32;
        for p in outline(rect, unit, offset) {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: p,
                uv: WHITE_UV,
                color: color(row, p),
            });
        }
        if base > 0 {
            for i in 0..count {
                let j = (i + 1) % count;
                let (a, b) = (base - count + i, base - count + j);
                mesh.indices.extend([a, b, base + i, b, base + j, base + i]);
            }
        }
    }
    mesh
}

/// The soft shadow of a tile: `0.19 exp(-0.9 e^2 - 0.55 e)` with `e` the distance over 26 design pixels.
/// While the opening lights the tile, it is a little darker and falls away from the light.
fn shadow(rect: Rect, unit: Unit, arrival: Arrival, light: f32, to_light: Vec2) -> Mesh {
    let last = SHADOW.len() - 1;
    let carried = (arrival.text / arrival.glass.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
    let strength = arrival.glass * (0.19 + 0.10 * light) * (0.45 + 0.55 * carried);
    let center = rect.center() - to_light.normalized() * unit.px(12.0 * light);
    let radius = corner(rect, unit);
    let straight = rect.size() / 2.0 - Vec2::splat(radius);
    ring(rect, unit, SHADOW.into_iter(), |row, p| {
        if row == last {
            return Color32::TRANSPARENT;
        }
        let away = ((p - center).abs() - straight).max(Vec2::ZERO).length() - radius;
        let e = away.max(0.0) / unit.px(26.0 + 4.0 * light);
        Color32::from_black_alpha((strength * (-0.9 * e * e - 0.55 * e).exp() * 255.0).round() as u8)
    })
}

fn rim(rect: Rect, unit: Unit, edge: f32) -> Mesh {
    let (center, half) = (rect.center(), rect.size() / 2.0);
    ring(
        rect,
        unit,
        RIM.into_iter().map(|(offset, _)| offset),
        |row, p| {
            let strength = edge * RIM.get(row).map_or(0.0, |(_, s)| *s);
            let to = vec2((p.x - center.x) / half.x, (p.y - center.y) / half.y).normalized();
            // Light from the top left, and a weaker one coming back from the bottom right.
            let lit = -(to.x + to.y) * std::f32::consts::FRAC_1_SQRT_2;
            let white = 0.22 + 0.55 * lit.max(0.0) + 0.25 * (-lit).max(0.0);
            Color32::from_white_alpha((white * strength * 255.0).round() as u8)
        },
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "test code")]
mod tests {
    use super::*;

    /// DUI33: the shadow fades out, the rim stays inside, and every number is finite.
    #[test]
    fn test_dui33_shadow_and_rim_stay_on_their_side_of_the_edge() {
        let unit = Unit::new(vec2(1280.0, 725.0));
        for rect in [
            Rect::from_min_size(pos2(40.0, 60.0), vec2(300.0, 200.0)),
            Rect::from_min_size(pos2(0.0, 0.0), vec2(2.0, 1.0)),
        ] {
            let shadow = shadow(rect, unit, THERE, 0.0, vec2(0.0, 1.0));
            let per_row = shadow.vertices.len() / SHADOW.len();
            assert!(shadow.vertices[..per_row].iter().all(|v| v.color.a() == 48));
            assert!(shadow.vertices[per_row * (SHADOW.len() - 1)..]
                .iter()
                .all(|v| v.color == Color32::TRANSPARENT));
            let rim = rim(rect, unit, 1.0);
            assert!(rim.vertices.iter().all(|v| v.pos.is_finite()));
            assert!(rim
                .vertices
                .iter()
                .all(|v| rect.expand(0.01).contains(v.pos)));
            for mesh in [&shadow, &rim] {
                assert!(mesh.is_valid());
                assert_eq!(mesh.indices.len() % 3, 0);
            }
        }
        // The rim is brighter where the light comes from.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 300.0));
        let rim = rim(rect, unit, 1.0);
        let at = |corner: Pos2| {
            rim.vertices
                .iter()
                .min_by(|a, b| a.pos.distance(corner).total_cmp(&b.pos.distance(corner)))
                .unwrap()
                .color
                .a()
        };
        assert!(at(rect.left_top()) > at(rect.right_bottom()));
        assert!(at(rect.right_bottom()) > at(rect.right_top()));
    }
}
