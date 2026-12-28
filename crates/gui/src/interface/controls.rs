//! The controls of the interface: one look, one keyboard mark and one name each.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Id, Key, Popup, Pos2, Rect,
    Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType,
};

use super::grid::Unit;
use super::icons::{self, Icon};
use crate::{motion, theme};

/// Blue with the opacity of a border (`0x66` of 255), over glass.
const BORDER: Color32 = Color32::from_rgba_premultiplied(0, 28, 75, 102);
/// Light blue wash of a hovered quiet element (`0x14` of 255).
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(0, 6, 15, 20);
/// Border of rows drawn together (`0x40` of 255).
pub const EDGE: Color32 = Color32::from_rgba_premultiplied(0, 18, 47, 64);
/// Pale ground of rows drawn together (`0x8C` of 255).
pub const TRAY: Color32 = Color32::from_rgba_premultiplied(130, 132, 140, 140);
/// Pale fill of a button at rest, over glass (`0xCC` of 255).
const FILL: Color32 = Color32::from_rgba_premultiplied(190, 193, 204, 204);

// ---------------------------------------------------------------------------------------------
// Keyboard mark
// ---------------------------------------------------------------------------------------------

fn keyboard_id() -> Id {
    Id::new("soos_keyboard_in_use")
}

/// Notes once per frame whether the person uses the keyboard: the focus mark shows only then, as
/// on the web (`:focus-visible`).
pub fn note_input(ctx: &egui::Context) {
    let used = ctx.input(|i| {
        if i.pointer.any_pressed() {
            return Some(false);
        }
        let moved = [
            Key::Tab,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
        ];
        moved.iter().any(|key| i.key_pressed(*key)).then_some(true)
    });
    if let Some(used) = used {
        ctx.data_mut(|d| d.insert_temp(keyboard_id(), used));
    }
}

/// Paints the keyboard mark round `rect` when `response` holds the focus: a white line and a line
/// of `color`, so that it shows on glass and on blue alike.
pub fn focus_mark(
    ui: &Ui,
    unit: Unit,
    response: &Response,
    rect: Rect,
    corner: f32,
    color: Color32,
) {
    let keyboard = ui
        .data(|d| d.get_temp::<bool>(keyboard_id()))
        .unwrap_or(false);
    if !(response.has_focus() && keyboard) {
        return;
    }
    let painter = ui.painter();
    for (gap, width, line) in [(0.0, 3.0, theme::WHITE), (3.0, 4.0, color)] {
        painter.rect_stroke(
            rect.expand(unit.px(gap)),
            unit.corner(corner + gap),
            Stroke::new(unit.px(width).max(1.0), line),
            StrokeKind::Outside,
        );
    }
}

/// Finishes a control: name for assistive tools, pointer, faded when it cannot be used.
pub fn finish(response: Response, enabled: bool, info: impl Fn() -> WidgetInfo) -> Response {
    response.widget_info(info);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

fn sense(enabled: bool) -> Sense {
    if enabled {
        Sense::click()
    } else {
        Sense::hover()
    }
}

/// Runs `paint` with the opacity of a control that cannot be used, when `enabled` is false.
fn faded(ui: &mut Ui, enabled: bool, paint: impl FnOnce(&mut Ui)) {
    let before = motion::push_opacity(ui, if enabled { 1.0 } else { 0.45 });
    paint(ui);
    ui.set_opacity(before);
}

// ---------------------------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------------------------

/// Width of one line of text, in points.
pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, theme::INK)
        .size()
        .x
}

/// Paints `text` in `width` points, on as many lines as it needs; returns the height it takes.
pub fn paragraph(ui: &Ui, at: Pos2, width: f32, text: &str, font: FontId, color: Color32) -> f32 {
    let galley = ui
        .painter()
        .layout(text.to_owned(), font, color, width.max(1.0));
    let height = galley.size().y;
    ui.painter().galley(at, galley, color);
    height
}

/// Gives `text`, which is painted in `rect`, to assistive tools.
pub fn told(ui: &Ui, rect: Rect, text: &str) -> Response {
    let response = ui.interact(rect, ui.id().with(("words", text)), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    response
}

/// A small mark after a title, whose left centre is at `at`.
pub fn badge(ui: &Ui, unit: Unit, at: Pos2, text: &str) {
    let font = unit.medium(21.0);
    let size = vec2(
        text_width(ui, text, font.clone()) + unit.px(20.0),
        unit.line(30.0),
    );
    let rect = Rect::from_min_size(at - vec2(0.0, size.y / 2.0), size);
    ui.painter().rect(
        rect,
        unit.corner(15.0),
        HOVER,
        Stroke::new(unit.px(1.5).max(0.75), EDGE),
        StrokeKind::Inside,
    );
    line(ui, rect, Align::Center, text, font, theme::BLUE);
}

/// Paints one line that never leaves `rect`: it ends with an ellipsis when it is too long.
pub fn line(ui: &Ui, rect: Rect, align: Align, text: &str, font: FontId, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    // A room measured for these very words may come back smaller by a rounding error.
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width().max(1.0) + 0.1);
    let galley = ui.painter().layout_job(job);
    let x = match align {
        Align::Min => rect.min.x,
        Align::Center => rect.center().x - galley.size().x / 2.0,
        Align::Max => rect.max.x - galley.size().x,
    };
    ui.painter().galley(
        pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

/// Paints one line whose letters stand on `at` (left end of the baseline); returns its place.
pub fn on_baseline(ui: &Ui, at: Pos2, text: &str, font: FontId, color: Color32) -> Rect {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let base = galley.rows.first().map_or(0.0, |row| {
        row.pos.y + row.glyphs.first().map_or(0.0, |glyph| glyph.pos.y)
    });
    let place = Rect::from_min_size(at - vec2(0.0, base), galley.size());
    ui.painter().galley(place.min, galley, color);
    place
}

/// A state in words with its mark, right-aligned or left-aligned at `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Works.
    Good,
    /// Works, or not, with something to know.
    Watch,
    /// Refused or failed.
    Bad,
    /// Off or not known: an empty ring, never a full dot.
    Quiet,
}

impl Tone {
    /// Colour of the words and of the mark, readable on glass.
    pub fn color(self) -> Color32 {
        match self {
            Self::Good => theme::GOOD,
            Self::Watch => theme::WATCH,
            Self::Bad => theme::WINE,
            Self::Quiet => theme::INK_QUIET,
        }
    }

    /// Whether it says that something is wrong or needs attention: its tile never fades in.
    pub fn warns(self) -> bool {
        matches!(self, Self::Watch | Self::Bad)
    }
}

/// Width of [`tag`], in points.
pub fn tag_width(ui: &Ui, unit: Unit, text: &str) -> f32 {
    unit.line(24.0) + text_width(ui, text, unit.medium(24.0))
}

/// Paints a dot and a short text, starting at the left centre of `at`.
pub fn tag(ui: &Ui, unit: Unit, at: Pos2, tone: Tone, text: &str) {
    let radius = unit.line(7.0);
    let center = pos2(at.x + radius, at.y);
    let color = tone.color();
    if tone == Tone::Quiet {
        ui.painter()
            .circle_stroke(center, radius * 0.85, Stroke::new(unit.line(2.5), color));
    } else {
        ui.painter().circle_filled(center, radius, color);
    }
    ui.painter().text(
        pos2(at.x + unit.line(24.0), at.y),
        Align2::LEFT_CENTER,
        text,
        unit.medium(24.0),
        color,
    );
}

// ---------------------------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------------------------

/// Look of a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The usual one: pale, blue letters.
    Plain,
    /// The action the page is about: blue.
    Primary,
    /// Erases or cuts something, not yet decided.
    Danger,
    /// Erases or cuts something, in the dialog that decides.
    DangerPrimary,
    /// No border, for a way out.
    Quiet,
    /// The action of a dark strip: pale on dark.
    OnDark,
    /// A way out on a dark strip.
    QuietOnDark,
}

impl Kind {
    /// Fill at rest, fill under the pointer, border, letters.
    fn colors(self) -> (Color32, Color32, Color32, Color32) {
        const CLEAR: Color32 = Color32::TRANSPARENT;
        match self {
            Self::Plain => (FILL, theme::WHITE, BORDER, theme::BLUE),
            Self::Primary => (theme::BLUE, theme::BLUE_HOVER, theme::BLUE, theme::WHITE),
            Self::Danger => (
                FILL,
                theme::WHITE,
                theme::WINE.gamma_multiply(0.4),
                theme::WINE,
            ),
            Self::DangerPrimary => (theme::WINE, theme::WINE_HOVER, theme::WINE, theme::WHITE),
            Self::Quiet => (CLEAR, HOVER, CLEAR, theme::BLUE),
            Self::OnDark => (theme::PALE, theme::WHITE, CLEAR, theme::BLUE),
            Self::QuietOnDark => (CLEAR, Color32::from_white_alpha(36), CLEAR, theme::WHITE),
        }
    }
}

/// Height of a button, in design pixels.
pub const BUTTON_H: f32 = 58.0;

/// Width a button needs for `text`, in points.
pub fn button_width(ui: &Ui, unit: Unit, text: &str) -> f32 {
    text_width(ui, text, unit.medium(25.0)) + unit.px(52.0)
}

/// A button that fills `rect`. `salt` tells two buttons with the same words apart.
pub fn button(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    kind: Kind,
    text: &str,
    enabled: bool,
    salt: impl egui::AsIdSalt,
) -> Response {
    let id = ui.id().with(("button", text, salt));
    let response = ui.interact(rect, id, sense(enabled));
    let (rest, hover, border, letters) = kind.colors();
    let over = enabled && response.hovered();
    let t = motion::tween_value(
        ui.ctx(),
        id.with("hover"),
        if over { 1.0 } else { 0.0 },
        theme::T_FAST,
        theme::EASE_STANDARD,
    );
    faded(ui, enabled, |ui| {
        ui.painter().rect(
            rect,
            unit.radius(),
            motion::mix_color(rest, hover, t),
            Stroke::new(unit.px(1.5).max(0.75), border),
            StrokeKind::Inside,
        );
        line(
            ui,
            rect.shrink2(vec2(unit.px(12.0), 0.0)),
            Align::Center,
            text,
            unit.medium(25.0),
            letters,
        );
    });
    focus_mark(ui, unit, &response, rect, 12.5, theme::BLUE);
    finish(response, enabled, || {
        WidgetInfo::labeled(WidgetType::Button, enabled, text)
    })
}

/// A small button that stays pressed: something is shown or not.
pub fn chip(ui: &mut Ui, unit: Unit, rect: Rect, text: &str, on: bool) -> Response {
    let response = ui.interact(rect, ui.id().with(("chip", text)), Sense::click());
    if on {
        ui.painter()
            .rect_filled(rect, unit.corner(9.0), theme::BLUE);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, unit.corner(9.0), HOVER);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        unit.medium(24.0),
        if on { theme::WHITE } else { theme::INK_SECOND },
    );
    focus_mark(ui, unit, &response, rect, 9.0, theme::BLUE);
    finish(response, true, || {
        WidgetInfo::selected(WidgetType::Button, true, on, text)
    })
}

/// A square button with an icon, for a cross or a plus. `name` is what it does, in words.
pub fn icon_button(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    icon: &Icon,
    color: Color32,
    name: &str,
) -> Response {
    let response = ui.interact(rect, ui.id().with(("icon", name)), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, unit.radius(), HOVER);
    }
    icons::paint(
        ui.painter(),
        rect.shrink(rect.height() * 0.22),
        icon,
        unit.line(2.2),
        color,
    );
    focus_mark(ui, unit, &response, rect, 12.5, theme::BLUE);
    finish(response, true, || {
        WidgetInfo::labeled(WidgetType::Button, true, name)
    })
}

// ---------------------------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------------------------

/// Size of a switch, in design pixels.
pub const SWITCH: [f32; 2] = [84.0, 46.0];

/// A switch. `on` is the state that was read; `None` (not known) shows no knob on either side.
/// `name` is the title of the row it belongs to.
pub fn switch(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    on: Option<bool>,
    enabled: bool,
    name: &str,
) -> Response {
    let id = ui.id().with(("switch", name));
    let response = ui.interact(rect, id, sense(enabled));
    let target = if on == Some(true) { 1.0 } else { 0.0 };
    // The knob rides the spring, the colour of the track crosses (`Docs/UI_MOTION.md`, G2).
    let knob = motion::spring_value(ui.ctx(), id.with("knob"), target);
    let t = motion::tween_value(
        ui.ctx(),
        id.with("track"),
        target,
        theme::T_SHORT,
        theme::EASE_STANDARD,
    );
    faded(ui, enabled, |ui| {
        let track = motion::mix_color(theme::SWITCH_OFF, theme::BLUE, t);
        let border = motion::mix_color(theme::SWITCH_EDGE, theme::BLUE, t);
        ui.painter().rect(
            rect,
            unit.corner(23.0),
            track,
            Stroke::new(unit.px(1.5).max(0.75), border),
            StrokeKind::Inside,
        );
        if on.is_some() {
            let radius = unit.px(17.5);
            let left = rect.min.x + unit.px(5.5) + radius;
            let center = pos2(left + unit.px(38.0) * knob, rect.center().y);
            ui.painter()
                .circle_filled(center + vec2(0.0, unit.px(2.0)), radius, theme::SHADOW);
            ui.painter().circle_filled(center, radius, theme::WHITE);
        } else {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "?",
                unit.medium(24.0),
                theme::INK_QUIET,
            );
        }
    });
    focus_mark(ui, unit, &response, rect, 23.0, theme::BLUE);
    finish(response, enabled, || match on {
        Some(on) => WidgetInfo::selected(WidgetType::Checkbox, enabled, on, name),
        None => WidgetInfo::labeled(WidgetType::Checkbox, enabled, format!("{name}: not known")),
    })
}

/// Width of [`segments`], in points.
pub fn segments_width(ui: &Ui, unit: Unit, options: &[&str]) -> f32 {
    let words: f32 = options
        .iter()
        .map(|text| text_width(ui, text, unit.medium(24.0)) + unit.px(44.0))
        .sum();
    words + unit.px(4.0)
}

/// A short list of choices side by side. Returns the one that was just chosen.
pub fn segments(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    options: &[&str],
    chosen: Option<usize>,
    enabled: bool,
    name: &str,
) -> Option<usize> {
    let mut picked = None;
    faded(ui, enabled, |ui| {
        ui.painter().rect(
            rect,
            unit.radius(),
            FILL,
            Stroke::new(unit.px(1.5).max(0.75), BORDER),
            StrokeKind::Inside,
        );
        let mut x = rect.min.x + unit.px(4.0);
        for (index, text) in options.iter().enumerate() {
            let width = text_width(ui, text, unit.medium(24.0)) + unit.px(40.0);
            let part = Rect::from_min_max(
                pos2(x, rect.min.y + unit.px(4.0)),
                pos2(x + width, rect.max.y - unit.px(4.0)),
            );
            x += width + unit.px(4.0);
            let active = chosen == Some(index);
            let id = ui.id().with(("segment", name, index));
            let response = ui.interact(part, id, sense(enabled));
            if active {
                ui.painter()
                    .rect_filled(part, unit.corner(9.0), theme::BLUE);
            } else if enabled && response.hovered() {
                ui.painter().rect_filled(part, unit.corner(9.0), HOVER);
            }
            ui.painter().text(
                part.center(),
                Align2::CENTER_CENTER,
                *text,
                unit.medium(24.0),
                if active {
                    theme::WHITE
                } else {
                    theme::INK_SECOND
                },
            );
            focus_mark(ui, unit, &response, part, 9.0, theme::BLUE);
            let response = finish(response, enabled, || {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    enabled,
                    active,
                    format!("{name}: {text}"),
                )
            });
            if response.clicked() && !active {
                picked = Some(index);
            }
        }
    });
    picked
}

/// Width of [`stepper`], in design pixels.
pub const STEPPER_W: f32 = 240.0;

/// A value between a "less" and a "more". Returns -1 or 1 when one of them was pressed.
pub fn stepper(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    value: &str,
    [less, more]: [bool; 2],
    name: &str,
) -> Option<i8> {
    let mut step = None;
    faded(ui, less || more, |ui| {
        ui.painter().rect(
            rect,
            unit.radius(),
            FILL,
            Stroke::new(unit.px(1.5).max(0.75), BORDER),
            StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            value,
            unit.medium(25.0),
            theme::INK,
        );
        let side = rect.height();
        for (part, sign, delta, usable, what) in [
            (
                Rect::from_min_size(rect.min, vec2(side, side)),
                "−",
                -1,
                less,
                "less",
            ),
            (
                Rect::from_min_size(pos2(rect.max.x - side, rect.min.y), vec2(side, side)),
                "+",
                1,
                more,
                "more",
            ),
        ] {
            let response = ui.interact(part, ui.id().with(("step", name, delta)), sense(usable));
            if usable && response.hovered() {
                ui.painter()
                    .rect_filled(part.shrink(1.0), unit.corner(11.0), HOVER);
            }
            let color = if usable {
                theme::BLUE
            } else {
                theme::INK_QUIET
            };
            ui.painter().text(
                part.center(),
                Align2::CENTER_CENTER,
                sign,
                unit.medium(32.0),
                color,
            );
            focus_mark(ui, unit, &response, part, 11.0, theme::BLUE);
            let response = finish(response, usable, || {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    usable,
                    format!("{name}, {what}: {value}"),
                )
            });
            if response.clicked() {
                step = Some(delta);
            }
        }
    });
    step
}

/// Width of [`slider`], in design pixels.
pub const SLIDER_W: f32 = 340.0;

/// A whole number along a line, with its words at the right. Returns the new number while it moves.
/// The arrow keys move it by one.
#[allow(
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "one control, all of them its own; its numbers are small and clamped"
)]
pub fn slider(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    words: &str,
    at: i64,
    [least, most]: [i64; 2],
    enabled: bool,
    name: &str,
) -> Option<i64> {
    let id = ui.id().with(("slider", name));
    let how = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, how);
    let radius = unit.px(17.5);
    let line_x = (rect.min.x + radius)..=(rect.max.x - unit.px(76.0) - radius);
    let ends = least as f64..=most as f64;
    let x = egui::remap_clamp(at as f64, ends.clone(), widen(&line_x)) as f32;
    faded(ui, enabled, |ui| {
        let y = rect.center().y;
        let wide = unit.px(6.0);
        let paint = ui.painter();
        paint.hline(line_x.clone(), y, Stroke::new(wide, theme::SWITCH_EDGE));
        paint.hline(*line_x.start()..=x, y, Stroke::new(wide, theme::BLUE));
        let knob = pos2(x, y);
        paint.circle_filled(knob + vec2(0.0, unit.px(2.0)), radius, theme::SHADOW);
        paint.circle(
            knob,
            radius,
            theme::WHITE,
            Stroke::new(unit.px(1.5), theme::BLUE),
        );
        line(ui, rect, Align::Max, words, unit.medium(25.0), theme::INK);
    });
    focus_mark(ui, unit, &response, rect, 12.5, theme::BLUE);
    let response = finish(response, enabled, || {
        WidgetInfo::slider(enabled, at as f64, name)
    });
    let mut to = at;
    if let Some(pointer) = response.interact_pointer_pos().filter(|_| enabled) {
        to = egui::remap_clamp(f64::from(pointer.x), widen(&line_x), ends).round() as i64;
    }
    if enabled && response.has_focus() {
        let arrows = egui::EventFilter {
            horizontal_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
        let pressed = |key| i64::from(ui.input(|i| i.key_pressed(key)));
        to += pressed(egui::Key::ArrowRight) - pressed(egui::Key::ArrowLeft);
    }
    // A number outside of the line, written by hand, stays until the person moves it.
    (to != at).then(|| to.clamp(least, most))
}

fn widen(line: &std::ops::RangeInclusive<f32>) -> std::ops::RangeInclusive<f64> {
    f64::from(*line.start())..=f64::from(*line.end())
}

/// One line of a [`menu`].
pub struct Choice<'a> {
    /// The words of the choice.
    pub text: &'a str,
    /// Whether it can be taken now.
    pub enabled: bool,
}

/// Width a [`menu`] needs for its longest choice, in points.
pub fn menu_width<'a>(ui: &Ui, unit: Unit, texts: impl Iterator<Item = &'a str>) -> f32 {
    texts
        .map(|text| text_width(ui, text, unit.medium(24.0)))
        .fold(0.0, f32::max)
        + unit.px(72.0)
}

/// A drop-down list. `note` is a sentence under the choices. Returns the choice just taken.
pub fn menu(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    shown: &str,
    choices: &[Choice<'_>],
    note: Option<&str>,
    name: &str,
) -> Option<usize> {
    let response = ui.interact(rect, ui.id().with(("menu", name)), Sense::click());
    let fill = if response.hovered() {
        theme::WHITE
    } else {
        FILL
    };
    ui.painter().rect(
        rect,
        unit.radius(),
        fill,
        Stroke::new(unit.px(1.5).max(0.75), BORDER),
        StrokeKind::Inside,
    );
    let text = Rect::from_min_max(
        pos2(rect.min.x + unit.px(18.0), rect.min.y),
        pos2(rect.max.x - unit.px(48.0), rect.max.y),
    );
    line(ui, text, Align::Min, shown, unit.medium(24.0), theme::INK);
    let arrow = Rect::from_center_size(
        pos2(rect.max.x - unit.px(28.0), rect.center().y),
        vec2(unit.line(24.0), unit.line(24.0)),
    );
    icons::paint(
        ui.painter(),
        arrow,
        &icons::CHEVRON,
        unit.line(2.6),
        theme::BLUE,
    );
    focus_mark(ui, unit, &response, rect, 12.5, theme::BLUE);
    let response = finish(response, true, || {
        WidgetInfo::labeled(WidgetType::ComboBox, true, format!("{name}: {shown}"))
    });
    let mut picked = None;
    let margin = unit.px(8.0);
    Popup::menu(&response)
        .align(egui::RectAlign::BOTTOM_END)
        .width(rect.width().max(unit.px(320.0)) - 2.0 * margin)
        .gap(unit.px(6.0))
        .frame(
            egui::Frame::popup(ui.style())
                .fill(theme::PALE)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(unit.radius())
                .inner_margin(margin),
        )
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = unit.px(4.0);
            let width = ui.available_width();
            for (index, choice) in choices.iter().enumerate() {
                let (part, _) = ui.allocate_exact_size(vec2(width, unit.px(52.0)), Sense::hover());
                let id = ui.id().with(("choice", index));
                let response = ui.interact(part, id, sense(choice.enabled));
                let active = choice.text == shown;
                if active {
                    ui.painter()
                        .rect_filled(part, unit.corner(9.0), theme::BLUE);
                } else if choice.enabled && response.hovered() {
                    ui.painter().rect_filled(part, unit.corner(9.0), HOVER);
                }
                let color = match (active, choice.enabled) {
                    (true, _) => theme::WHITE,
                    (false, true) => theme::INK,
                    (false, false) => theme::INK_QUIET,
                };
                let inner = part.shrink2(vec2(unit.px(16.0), 0.0));
                line(ui, inner, Align::Min, choice.text, unit.medium(24.0), color);
                focus_mark(ui, unit, &response, part, 9.0, theme::BLUE);
                let response = finish(response, choice.enabled, || {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        choice.enabled,
                        active,
                        choice.text,
                    )
                });
                if response.clicked() {
                    picked = Some(index);
                }
            }
            if let Some(note) = note {
                egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(note)
                            .font(unit.font(24.0))
                            .color(theme::INK_SECOND),
                    );
                });
            }
        });
    picked
}

/// A text field that fills `rect`. `name` is what it holds, for assistive tools.
pub fn field(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    text: &mut String,
    hint: &str,
    enabled: bool,
    name: &str,
) -> Response {
    let words = rect.shrink2(vec2(unit.px(18.0), 0.0));
    field_with_room(ui, unit, rect, words, text, hint, enabled, name)
}

/// The same with its words in `words`, which leaves room for an icon.
#[allow(
    clippy::too_many_arguments,
    reason = "a field: its places, its text and its names"
)]
pub fn field_with_room(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    words: Rect,
    text: &mut String,
    hint: &str,
    enabled: bool,
    name: &str,
) -> Response {
    ui.painter().rect(
        rect,
        unit.radius(),
        theme::FIELD,
        Stroke::new(unit.px(1.5).max(0.75), BORDER),
        StrokeKind::Inside,
    );
    let edit = egui::TextEdit::singleline(text)
        .id(ui.id().with(("field", name)))
        .font(unit.medium(25.0))
        .hint_text(
            egui::RichText::new(hint)
                .font(unit.medium(25.0))
                .color(theme::INK_QUIET),
        )
        .text_color(theme::INK)
        .vertical_align(Align::Center)
        .frame(egui::Frame::NONE)
        .margin(0.0)
        .interactive(enabled);
    let response = ui.put(words, edit);
    response.widget_info(|| WidgetInfo {
        label: Some(name.to_owned()),
        ..WidgetInfo::text_edit(enabled, &*text, &*text, hint)
    });
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            unit.radius(),
            Stroke::new(unit.px(4.0).max(1.5), theme::BLUE),
            StrokeKind::Outside,
        );
    }
    response
}
