//! The avatar tile, which Live and Enrollment share: a stylised head that takes the pose of the
//! person in front of the camera, and that pose in numbers.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use eframe::egui::{
    pos2, Align2, Color32, ColorImage, Context, Pos2, Rect, Sense, TextureHandle, TextureId,
    TextureOptions, WidgetInfo, WidgetType,
};
use soos_scene::{Avatar, Pose, View};

use super::shell::Page;
use super::stage::Triangles;
use crate::state::LatestFrameData;
use crate::{motion, theme};

/// What stands for a value that is not known.
pub const DASH: &str = "—";

/// The head, kept from one frame to the next.
pub struct Head {
    avatar: Avatar,
    drawn: Triangles,
    /// Where and how `drawn` was made: it is made again only when the head moves or this changes.
    seen: Option<(Pos2, View)>,
    light: Light,
}

/// The table of lights of the head: made with it, given to the graphics card when it is first shown.
enum Light {
    Made(ColorImage),
    Given(TextureHandle),
}

impl Default for Head {
    fn default() -> Self {
        let pixels = soos_scene::light_table()
            .into_iter()
            .map(|[r, g, b, _]| Color32::from_rgb(r, g, b))
            .collect();
        Self {
            avatar: Avatar::default(),
            drawn: Triangles::default(),
            seen: None,
            light: Light::Made(ColorImage::new(soos_scene::LIGHT_SIZE, pixels)),
        }
    }
}

impl Light {
    fn texture(&mut self, ctx: &Context) -> TextureId {
        if let Self::Made(image) = self {
            let image = std::mem::take(image);
            *self = Self::Given(ctx.load_texture("soos_light", image, TextureOptions::LINEAR));
        }
        match self {
            Self::Made(_) => TextureId::default(),
            Self::Given(texture) => texture.id(),
        }
    }
}

/// The pose of the only face of the frame.
pub fn pose(frame: Option<&LatestFrameData>) -> Option<Pose> {
    let frame = frame.filter(|f| f.detections.len() == 1)?;
    frame.pose.as_ref().map(|p| Pose {
        yaw: p.yaw,
        pitch: p.pitch,
        roll: p.roll,
    })
}

/// Paints the tile of the avatar, which Live and Enrollment share. `built` is how much of the head
/// stands, 1 for all of it.
pub fn show(
    page: &mut Page<'_>,
    tile: Rect,
    frame: Option<&LatestFrameData>,
    head: &mut Head,
    built: f32,
) {
    let read = pose(frame);
    head.avatar.aim(read);
    let Some(veil) = page.shared.head else {
        return;
    };
    page.veiled_tile(veil, tile, |ui, unit| {
        let ctx = ui.ctx().clone();
        let (dt, still) = (ctx.input(|i| i.stable_dt), motion::prefs(&ctx).reduced);
        let before = head.avatar.pose();
        if head.avatar.step(dt, still) {
            ctx.request_repaint();
        }
        // The design of this tile is 715 x 511.9.
        let k = (tile.width() / 715.0).min(tile.height() / 511.9);
        let view = View {
            x: tile.width() - (715.0 - 424.0) * k,
            y: tile.height() / 2.0 + (262.0 - 255.95) * k,
            scale: 190.0 * k,
            pixel: 1.0 / ctx.pixels_per_point(),
            built,
        };
        let light = head.light.texture(&ctx);
        if head.avatar.pose() != before || head.seen != Some((tile.min, view)) {
            head.seen = Some((tile.min, view));
            head.drawn.set(head.avatar.draw(&view), tile.min, light);
        }
        head.drawn.paint(&ui.painter_at(tile));

        let mut said = String::from("Position of the head.");
        for (index, (name, angle)) in [
            ("Roll", read.map(|p| p.roll)),
            ("Pitch", read.map(|p| p.pitch)),
            ("Yaw", read.map(|p| p.yaw)),
        ]
        .into_iter()
        .enumerate()
        {
            let value = angle.map_or(DASH.to_owned(), |a| format!("{a:.1}°"));
            let up = unit.line(36.0) * (2 - index) as f32 + unit.px(48.0);
            ui.painter().text(
                pos2(tile.min.x + unit.px(34.0), tile.max.y - up),
                Align2::LEFT_CENTER,
                format!("{name} {value}"),
                unit.medium(24.0),
                theme::BLUE,
            );
            said += &format!(" {name}: {value}.");
        }
        ui.interact(tile, ui.id().with("avatar"), Sense::hover())
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &said));
    });
}
