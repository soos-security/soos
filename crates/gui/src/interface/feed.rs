//! The picture tile, which Live and Enrollment share: the picture of the camera, whole, or why
//! there is none and what to do.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use eframe::egui::epaint::RectShape;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Context, Id, Pos2, Rect, Sense, TextureId, Ui, Vec2,
    WidgetInfo, WidgetType,
};

use super::camera::Card;
use super::controls::{self, Kind};
use super::grid::Unit;
use super::shell::Page;
use super::{icons, Ask};
use crate::state::LatestFrameData;
use crate::{motion, theme};

/// The whole of a texture.
pub const WHOLE: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));

/// What the camera gives now.
#[derive(Clone, Copy)]
pub struct Feed<'a> {
    /// The frame just analysed and its texture.
    pub picture: Option<(&'a LatestFrameData, TextureId)>,
    /// What is said when there is no picture.
    pub card: &'a Card,
    /// The cause of the camera problem is open.
    pub details: bool,
    /// The service is known to be stopped.
    pub paused: bool,
    /// An administrator prompt is open.
    pub busy: bool,
}

/// Paints the tile and the picture in it: whole, never cut, never stretched. Returns the place of
/// the picture, or what was asked on the message shown instead. Paints nothing when the other page
/// does it.
pub fn show(page: &mut Page<'_>, tile: Rect, feed: &Feed<'_>) -> Result<Rect, Option<Ask>> {
    if let Some(veil) = page.shared.picture {
        page.veiled_tile(veil, tile, |_, _| ());
    }
    let Some((frame, texture)) = feed.picture else {
        let inner = tile.shrink(page.unit.px(15.4));
        let mine = page.shared.picture.is_some();
        return Err(mine.then(|| message(page, inner, feed)).flatten());
    };
    let aspect = frame.width as f32 / frame.height.max(1) as f32;
    let place = page.grid.picture(tile, aspect);
    if let Some(veil) = page.shared.picture {
        let picture = RectShape::filled(place, page.unit.corner(13.0), Color32::WHITE)
            .with_texture(texture, WHOLE);
        page.under(veil.text, picture.into());
    }
    Ok(place)
}

/// Said of a picture with no light in it, in place of any word about a face.
pub const BLACK: &str = "Black picture. Check the cover and the light of the camera.";

/// A sentence at the bottom of the picture, `up` design pixels above its edge.
pub fn caption(ui: &Ui, unit: Unit, place: Rect, text: &str, up: f32) {
    let width = place.width() - unit.px(120.0);
    let galley = ui
        .painter()
        .layout(text.to_owned(), unit.medium(31.0), theme::WHITE, width);
    let size = galley.size() + vec2(unit.px(60.0), unit.px(32.0));
    let rect = Rect::from_center_size(
        pos2(place.center().x, place.max.y - unit.px(up) - size.y / 2.0),
        size,
    );
    ui.painter()
        .rect_filled(rect, unit.radius(), theme::DARK.gamma_multiply(0.93));
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, theme::WHITE);
}

/// Seconds after which a frame says nothing of the present any more.
const FRESH_S: f64 = 1.0;

/// Seconds without a lit picture after which the camera is said to give a black one: an infrared
/// light may light every other picture only.
const DARK_S: f64 = 0.3;

/// The frame on screen, and when it came.
#[derive(Default)]
pub struct Fresh {
    at: Option<(u64, f64)>,
    /// Since when no picture had light or a face in it.
    dark: Option<f64>,
}

impl Fresh {
    /// `frame`, unless nothing new came for a second: what it says is not a reading any more.
    pub fn frame<'f>(
        &mut self,
        ctx: &Context,
        frame: Option<&'f LatestFrameData>,
    ) -> Option<&'f LatestFrameData> {
        let now = ctx.input(|i| i.time);
        let Some(shown) = frame else {
            *self = Self::default();
            return None;
        };
        let since = match self.at {
            Some((sequence, since)) if sequence == shown.sequence => since,
            last => {
                // What was seen before a pause says nothing of now.
                let before = self
                    .dark
                    .filter(|_| last.is_some_and(|(_, at)| now - at < FRESH_S));
                let dark = shown.detections.is_empty() && shown.is_black();
                self.dark = dark.then(|| before.unwrap_or(now));
                now
            }
        };
        self.at = Some((shown.sequence, since));
        let left = since + FRESH_S - now;
        if left <= 0.0 {
            return None;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        frame
    }

    /// Whether the camera gives a black picture, and not one dark picture between two lit ones.
    pub fn black(&self, ctx: &Context) -> bool {
        let now = ctx.input(|i| i.time);
        self.dark.is_some_and(|since| now - since >= DARK_S)
    }
}

/// The service does not run: said on the picture, with the way out, at full strength.
pub fn paused(page: &mut Page<'_>, place: Rect, feed: &Feed<'_>) -> Option<Ask> {
    if !feed.paused {
        return None;
    }
    page.warning(|ui, unit| paused_words(ui, unit, place, feed.busy))
}

fn paused_words(ui: &mut Ui, unit: Unit, place: Rect, busy: bool) -> Option<Ask> {
    const TEXT: &str = "Service paused. This PC unlocks with a password only.";
    let font = unit.medium(25.0);
    let words = controls::text_width(ui, TEXT, font.clone());
    let button = controls::button_width(ui, unit, "Resume");
    let rect = Rect::from_min_size(
        place.min + Vec2::splat(unit.px(20.0)),
        vec2(
            words + button + unit.px(22.0 + 28.0 + 14.0 + 8.0),
            unit.px(58.0),
        ),
    );
    ui.painter().rect_filled(rect, unit.radius(), theme::DARK);
    ui.painter().circle_filled(
        pos2(rect.min.x + unit.px(29.0), rect.center().y),
        unit.line(7.0),
        theme::DOT_WATCH,
    );
    ui.painter().text(
        pos2(rect.min.x + unit.px(50.0), rect.center().y),
        Align2::LEFT_CENTER,
        TEXT,
        font,
        theme::WHITE,
    );
    let place = Rect::from_center_size(
        pos2(rect.max.x - unit.px(8.0) - button / 2.0, rect.center().y),
        vec2(button, unit.px(42.0)),
    );
    controls::button(ui, unit, place, Kind::OnDark, "Resume", !busy, "picture")
        .clicked()
        .then_some(Ask::Resume)
}

/// The camera gives no picture: why, and what to do.
fn message(page: &mut Page<'_>, inner: Rect, feed: &Feed<'_>) -> Option<Ask> {
    let card = feed.card;
    let paint = |ui: &mut Ui, unit: Unit| {
        ui.painter().rect_filled(
            inner,
            unit.corner(13.0),
            Color32::from_rgba_premultiplied(212, 217, 239, 242),
        );
        message_words(ui, unit, inner, feed)
    };
    let id = Id::new("soos_camera_card");
    let title = id.with(card.title.as_ref()).value();
    let fade = motion::fade_in_on_change(page.ui.ctx(), id, title, theme::T_SHORT);
    // A problem is at full strength on its first frame, and so is a card with a way out. Only a
    // camera on its way fades in.
    let fade = if card.settings { 1.0 } else { fade };
    if card.calm {
        page.over(|ui, unit| motion::with_opacity(ui, fade, |ui| paint(ui, unit)))
    } else {
        page.warning(paint)
    }
}

fn message_words(ui: &mut Ui, unit: Unit, inner: Rect, feed: &Feed<'_>) -> Option<Ask> {
    let card = feed.card;
    let width = (inner.width() - unit.px(480.0)).clamp(unit.px(500.0), unit.px(1200.0));
    let layout = |text: &str, font, color| {
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width);
        job.halign = Align::Center;
        ui.painter().layout_job(job)
    };
    let title = layout(&card.title, unit.medium(42.0), theme::BLUE);
    let text = layout(&card.text, unit.font(27.0), theme::INK_SECOND);
    let details = card
        .details
        .as_deref()
        .filter(|_| feed.details)
        .map(|text| layout(text, unit.font(24.0), theme::INK_QUIET));
    let mut buttons: Vec<(Kind, &str, Ask)> = Vec::new();
    if card.retry {
        buttons.push((Kind::Primary, "Try again", Ask::TryCamera));
    }
    if let Some(command) = card.command {
        let copy = Ask::Copy(command.to_owned());
        buttons.push((Kind::Primary, "Copy command", copy));
    }
    if card.settings {
        buttons.push((Kind::Plain, "Camera settings", Ask::CameraSettings));
    }
    if card.details.is_some() {
        let name = if feed.details {
            "Hide details"
        } else {
            "Details"
        };
        buttons.push((Kind::Quiet, name, Ask::CameraDetails));
    }

    let (icon, gap) = (unit.line(76.0), unit.px(18.0));
    let command = card.command.map_or(0.0, |_| unit.px(66.0) + gap);
    let row = if buttons.is_empty() {
        0.0
    } else {
        unit.px(58.0) + gap * 1.8
    };
    let long = details.as_ref().map_or(0.0, |d| d.size().y + gap);
    let all = icon + gap + title.size().y + gap + text.size().y + command + row + long;
    let mut y = inner.center().y - all / 2.0;
    let x = inner.center().x;
    let square = Rect::from_center_size(pos2(x, y + icon / 2.0), Vec2::splat(icon));
    icons::paint(
        ui.painter(),
        square,
        &icons::CAMERA,
        unit.line(4.6),
        theme::BLUE,
    );
    y += icon + gap;
    for galley in [title, text] {
        let height = galley.size().y;
        ui.painter().galley(pos2(x, y), galley, theme::INK);
        y += height + gap;
    }
    if let Some(command) = card.command {
        let font = egui::FontId::monospace(unit.line(25.0));
        let wide = controls::text_width(ui, command, font.clone()) + unit.px(52.0);
        let rect = Rect::from_center_size(pos2(x, y + unit.px(33.0)), vec2(wide, unit.px(66.0)));
        ui.painter().rect_filled(rect, unit.radius(), theme::INK);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            command,
            font,
            theme::PALE,
        );
        y += unit.px(66.0) + gap;
    }
    let widths: Vec<f32> = buttons
        .iter()
        .map(|(_, name, _)| controls::button_width(ui, unit, name))
        .collect();
    let wide: f32 = widths.iter().map(|w| w + unit.px(16.0)).sum::<f32>() - unit.px(16.0);
    let mut left = x - wide / 2.0;
    let mut ask = None;
    for ((kind, name, wanted), width) in buttons.into_iter().zip(widths) {
        let rect = Rect::from_min_size(
            pos2(left, y + gap * 0.8),
            vec2(width, unit.px(controls::BUTTON_H)),
        );
        left += width + unit.px(16.0);
        if controls::button(ui, unit, rect, kind, name, true, "camera").clicked() {
            ask = Some(wanted);
        }
    }
    if let Some(details) = details {
        ui.painter()
            .galley(pos2(x, y + row), details, theme::INK_QUIET);
    }
    let said = format!("{}. {}", card.title, card.text);
    ui.interact(inner, ui.id().with("camera_message"), Sense::hover())
        .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &said));
    ask
}
