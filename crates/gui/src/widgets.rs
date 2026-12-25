//! Reusable brand widgets: cards, inner tables, stat and star tiles, banners, pill buttons and
//! the toggle switch. Pure presentation: no widget here blocks, spawns or touches the store.

#![forbid(unsafe_code)]
#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "GUI coordinate calculations on bounded f32 values; radii are clamped before casts"
)]

use eframe::egui::{
    self, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Margin, Pos2, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, TextStyle, TextWrapMode, Ui, Vec2, Widget,
    WidgetInfo, WidgetText, WidgetType,
};

use crate::motion;
use crate::theme::{self, paint_faux_bold};

// ---------------------------------------------------------------------------------------------
// Cards and tables
// ---------------------------------------------------------------------------------------------

/// Paints a centered card title (faux bold) and reserves its height plus a gap below it.
///
/// A title too long for one line is word-wrapped and every line keeps the faux-bold weight,
/// so card titles look the same on every page.
pub fn card_title(ui: &mut Ui, text: &str) {
    card_title_colored(ui, text, theme::INK);
}

/// [`card_title`] in an explicit `color` (status cards tint their title by severity).
pub fn card_title_colored(ui: &mut Ui, text: &str, color: Color32) {
    let font = FontId::proportional(theme::F_CARD_TITLE);
    let width = ui.available_width();
    let lines = theme::wrap_words(ui.painter(), text, &font, (width - 2.0).max(1.0));
    let row_h = ui.fonts_mut(|f| f.row_height(&font));
    let rows = lines.len().max(1) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(width, row_h * rows), Sense::hover());
    let painter = ui
        .painter()
        .with_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
    for (index, line) in lines.iter().enumerate() {
        let y = rect.min.y + row_h * (index as f32 + 0.5);
        paint_faux_bold(
            &painter,
            Pos2::new(rect.center().x, y),
            Align2::CENTER_CENTER,
            line,
            font.clone(),
            color,
            2,
            0.6,
        );
    }
    ui.add_space(14.0);
}

// ---------------------------------------------------------------------------------------------
// Tiles
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Banners
// ---------------------------------------------------------------------------------------------

/// Semantic kind of a [`banner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    /// Neutral information.
    Info,
    /// Success confirmation.
    Success,
    /// Caution (developer store, re-enrollment required, ...).
    Warning,
    /// Failure.
    Error,
}

impl BannerKind {
    /// `(background, border, accent, text)` colors of the kind.
    pub fn colors(self) -> (Color32, Color32, Color32, Color32) {
        match self {
            Self::Info => (theme::PALE_2, theme::LINE, theme::BLUE, theme::INK),
            Self::Success => (
                theme::SUCCESS_BG,
                theme::SUCCESS,
                theme::SUCCESS,
                theme::SUCCESS_TEXT,
            ),
            Self::Warning => (
                theme::WARN_BG,
                theme::WARN_BORDER,
                theme::WARN,
                theme::WARN_TEXT,
            ),
            Self::Error => (
                theme::DANGER_BG,
                theme::DANGER,
                theme::DANGER,
                theme::DANGER_TEXT,
            ),
        }
    }

    /// Paints the kind's vector icon (default fonts lack most symbol glyphs) in `rect`.
    pub fn paint_icon(self, painter: &egui::Painter, rect: Rect, color: Color32) {
        let c = rect.center();
        let r = rect.width().min(rect.height()) / 2.0;
        let stroke = Stroke::new(1.8, color);
        match self {
            Self::Warning => {
                let top = Pos2::new(c.x, c.y - r);
                let left = Pos2::new(c.x - r, c.y + r * 0.85);
                let right = Pos2::new(c.x + r, c.y + r * 0.85);
                painter.add(egui::Shape::closed_line(vec![top, right, left], stroke));
                painter.line_segment(
                    [
                        Pos2::new(c.x, c.y - r * 0.3),
                        Pos2::new(c.x, c.y + r * 0.25),
                    ],
                    stroke,
                );
                painter.circle_filled(Pos2::new(c.x, c.y + r * 0.55), 1.1, color);
            }
            Self::Error => {
                painter.circle_stroke(c, r, stroke);
                let d = r * 0.42;
                painter.line_segment([c + vec2(-d, -d), c + vec2(d, d)], stroke);
                painter.line_segment([c + vec2(d, -d), c + vec2(-d, d)], stroke);
            }
            Self::Success => {
                painter.circle_stroke(c, r, stroke);
                painter.add(egui::Shape::line(
                    vec![
                        c + vec2(-r * 0.45, 0.0),
                        c + vec2(-r * 0.1, r * 0.35),
                        c + vec2(r * 0.5, -r * 0.35),
                    ],
                    stroke,
                ));
            }
            Self::Info => {
                painter.circle_stroke(c, r, stroke);
                painter.circle_filled(Pos2::new(c.x, c.y - r * 0.45), 1.1, color);
                painter.line_segment(
                    [Pos2::new(c.x, c.y - r * 0.1), Pos2::new(c.x, c.y + r * 0.5)],
                    stroke,
                );
            }
        }
    }
}

/// `(background, border, accent, text)` colours of a banner.
type BannerColors = (Color32, Color32, Color32, Color32);

fn mix_banner_colors(from: BannerColors, to: BannerColors, t: f32) -> BannerColors {
    (
        motion::mix_color(from.0, to.0, t),
        motion::mix_color(from.1, to.1, t),
        motion::mix_color(from.2, to.2, t),
        motion::mix_color(from.3, to.3, t),
    )
}

/// Paints one banner (the drawing of [`banner`] at rest).
fn paint_banner(ui: &mut Ui, kind: BannerKind, colors: BannerColors, text: &str) -> Response {
    let (bg, border, accent, fg) = colors;
    let inner = Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin {
            left: 18,
            right: 14,
            top: 9,
            bottom: 9,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (icon, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                kind.paint_icon(ui.painter(), icon.shrink(1.0), accent);
                ui.add(egui::Label::new(RichText::new(text).size(theme::F_BODY).color(fg)).wrap());
            });
        });
    let rect = inner.response.rect;
    // The accent bar follows the rounded left edge: paint the rounded frame clipped to 4 points.
    let bar = Rect::from_min_max(rect.min, Pos2::new(rect.min.x + 4.0, rect.max.y));
    ui.painter()
        .with_clip_rect(bar.intersect(ui.clip_rect()))
        .rect_filled(rect, CornerRadius::same(12), accent);
    inner.response
}

/// Paints a banner moved `offset_y` points and faded to `opacity`; at rest (opacity 1, offset
/// 0) exactly [`paint_banner`].
fn paint_banner_moved(
    ui: &mut Ui,
    kind: BannerKind,
    colors: BannerColors,
    text: &str,
    opacity: f32,
    offset_y: f32,
) -> Response {
    if opacity >= 1.0 && offset_y == 0.0 {
        return paint_banner(ui, kind, colors, text);
    }
    ui.with_visual_transform(
        egui::emath::TSTransform::from_translation(vec2(0.0, offset_y)),
        |ui| motion::with_opacity(ui, opacity, |ui| paint_banner(ui, kind, colors, text)),
    )
    .inner
}

/// Hashed slots of the banner motion state (bounded memory whatever the banner texts).
const BANNER_SLOTS: u64 = 1024;

/// Motion state of one banner: entry and kind cross-fade.
#[derive(Debug, Clone, Copy)]
struct BannerMotion {
    key: u64,
    kind: BannerKind,
    from: BannerKind,
    color_elapsed: f32,
    enter_elapsed: f32,
    pass: u64,
}

/// Full-width banner with a colored accent bar, a glyph and wrapped text.
///
/// A banner that was not drawn in the previous pass enters (fade and `SLIDE_PX` from above,
/// `T_SHORT`, `EASE_ENTER`); a kind change under the same text cross-fades the colours
/// (`T_SHORT`, `EASE_STANDARD`). Nothing auto-dismisses; reduced motion draws it at rest.
pub fn banner(ui: &mut Ui, kind: BannerKind, text: &str) -> Response {
    let ctx = ui.ctx().clone();
    let reduced = motion::prefs(&ctx).reduced;
    let pass = ctx.cumulative_pass_nr();
    let dt = motion::clamp_dt(ctx.input(|i| i.stable_dt));
    let key = egui::Id::new(("soos_banner_text", text)).value();
    let slot = egui::Id::new(("soos_banner", key % BANNER_SLOTS));
    let fresh = BannerMotion {
        key,
        kind,
        from: kind,
        color_elapsed: theme::T_SHORT,
        enter_elapsed: 0.0,
        pass,
    };
    let state = ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_insert_with(slot, || fresh);
        if s.key != key {
            if s.pass == pass {
                // Another banner of this pass owns the slot: draw this one at rest.
                return None;
            }
            *s = fresh;
        } else if s.pass.saturating_add(1) < pass {
            *s = fresh;
        } else if s.kind != kind {
            s.from = s.kind;
            s.kind = kind;
            s.color_elapsed = 0.0;
        } else if s.pass != pass {
            s.color_elapsed = (s.color_elapsed + dt).min(theme::T_SHORT);
            s.enter_elapsed = (s.enter_elapsed + dt).min(theme::T_SHORT);
        }
        if reduced {
            s.color_elapsed = theme::T_SHORT;
            s.enter_elapsed = theme::T_SHORT;
        }
        s.pass = pass;
        Some(*s)
    });
    let Some(state) = state else {
        return paint_banner(ui, kind, kind.colors(), text);
    };
    let enter = motion::cubic_bezier(theme::EASE_ENTER, state.enter_elapsed / theme::T_SHORT);
    let mix = motion::cubic_bezier(theme::EASE_STANDARD, state.color_elapsed / theme::T_SHORT);
    if enter < 1.0 || mix < 1.0 {
        ctx.request_repaint();
    }
    let colors = mix_banner_colors(state.from.colors(), kind.colors(), mix);
    paint_banner_moved(
        ui,
        kind,
        colors,
        text,
        enter,
        -theme::SLIDE_PX * (1.0 - enter),
    )
}

// ---------------------------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------------------------

/// Visual role of a [`BrandButton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Blue pill, pale text (main action).
    Primary,
    /// Blue outline pill, blue text.
    Secondary,
    /// Red pill, white text (destructive confirmation).
    Danger,
    /// Small red outline pill (table-row destructive action).
    DangerOutline,
}

/// Pill-shaped brand button with hover, pressed and disabled states.
///
/// Use with `ui.add(...)` or `ui.add_enabled(enabled, ...)`; it reports clicks like
/// [`egui::Button`].
#[derive(Debug, Clone)]
pub struct BrandButton {
    text: String,
    kind: ButtonKind,
    full_width: bool,
}

impl BrandButton {
    /// Creates a button of `kind` labeled `text`.
    pub fn new(kind: ButtonKind, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind,
            full_width: false,
        }
    }

    /// Primary (blue) button.
    pub fn primary(text: impl Into<String>) -> Self {
        Self::new(ButtonKind::Primary, text)
    }

    /// Secondary (outline) button.
    pub fn secondary(text: impl Into<String>) -> Self {
        Self::new(ButtonKind::Secondary, text)
    }

    /// Danger (red) button.
    pub fn danger(text: impl Into<String>) -> Self {
        Self::new(ButtonKind::Danger, text)
    }

    /// Small danger outline button.
    pub fn danger_outline(text: impl Into<String>) -> Self {
        Self::new(ButtonKind::DangerOutline, text)
    }

    /// Stretches the button over the available width.
    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }
}

impl Widget for BrandButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let small = self.kind == ButtonKind::DangerOutline;
        let (font_size, height, radius, pad_x) = if small {
            (13.0, 28.0, 14_u8, 12.0)
        } else {
            (14.0, 36.0, theme::R_BUTTON, 18.0)
        };
        let galley = WidgetText::from(RichText::new(self.text.as_str()).size(font_size))
            .into_galley(
                ui,
                Some(TextWrapMode::Truncate),
                (ui.available_width() - 2.0 * pad_x).max(24.0),
                TextStyle::Button,
            );
        let mut width = galley.size().x + 2.0 * pad_x;
        if self.full_width {
            width = width.max(ui.available_width());
        }
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let enabled = ui.is_enabled();
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, &self.text));
        if ui.is_rect_visible(rect) {
            let hovered = enabled && response.hovered();
            let pressed = enabled && response.is_pointer_button_down_on();
            let none = Color32::TRANSPARENT;
            let (fill, stroke, text) = match (self.kind, enabled) {
                (_, false) if !small => (theme::LINE, Stroke::NONE, theme::INK_WEAK),
                (_, false) => (none, Stroke::new(1.5, theme::LINE), theme::INK_WEAK),
                (ButtonKind::Primary, true) => (
                    if pressed {
                        theme::BLUE_PRESSED
                    } else if hovered {
                        theme::BLUE_HOVER
                    } else {
                        theme::BLUE
                    },
                    Stroke::NONE,
                    theme::PALE,
                ),
                (ButtonKind::Secondary, true) => (
                    if pressed {
                        theme::PALE_4
                    } else if hovered {
                        theme::PALE_3
                    } else {
                        none
                    },
                    Stroke::new(2.0, theme::BLUE),
                    theme::BLUE,
                ),
                (ButtonKind::Danger, true) => (
                    if hovered || pressed {
                        theme::DANGER_HOVER
                    } else {
                        theme::DANGER
                    },
                    Stroke::NONE,
                    theme::WHITE,
                ),
                (ButtonKind::DangerOutline, true) => (
                    if hovered || pressed {
                        theme::DANGER_BG
                    } else {
                        none
                    },
                    Stroke::new(1.5, theme::DANGER),
                    theme::DANGER,
                ),
            };
            let painter = ui.painter();
            painter.rect(
                rect,
                CornerRadius::same(radius),
                fill,
                stroke,
                StrokeKind::Inside,
            );
            painter.galley(rect.center() - galley.size() / 2.0, galley, text);
        }
        if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Toggle switch
// ---------------------------------------------------------------------------------------------

/// Paints a pill toggle switch in `rect` and returns its response.
///
/// `position` is `Some(on)` for a known state and `None` for an indeterminate one (no knob).
/// The switch only senses clicks when `interactive` is true. `reveal_knob` is `None` outside
/// the start-up reveal; during it (header daemon switch only, GitHub #709 N4) `Some(0.0)` draws
/// the switch undetermined (track only, no knob) and `Some(k)` eases the knob into its real
/// state, never on the side opposite to `position`; the spring keeps its real target.
pub fn toggle_switch(
    ui: &Ui,
    rect: Rect,
    id: egui::Id,
    position: Option<bool>,
    interactive: bool,
    reveal_knob: Option<f32>,
) -> Response {
    let reveal = reveal_knob.map(sanitize_reveal_knob);
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    let painter = ui.painter();
    let radius = CornerRadius::same((rect.height() / 2.0).round().clamp(0.0, 255.0) as u8);
    match position {
        None => {
            painter.rect(
                rect,
                radius,
                theme::PALE_2,
                Stroke::new(1.0, theme::LINE),
                StrokeKind::Inside,
            );
        }
        Some(on) => {
            // Thumb on the spring (retargetable), track colour cross-faded (UI_MOTION.md G2).
            let target = if on { 1.0 } else { 0.0 };
            let t = motion::spring_value(ui.ctx(), id, target);
            let track_t = motion::tween_value(
                ui.ctx(),
                id.with("soos_switch_track"),
                target,
                theme::T_SHORT,
                theme::EASE_STANDARD,
            );
            let mut track = motion::mix_color(theme::LINE, theme::SUCCESS_TOGGLE, track_t);
            if let Some(k) = reveal {
                // Start-up reveal (GitHub #709, step 13): the track eases from neutral into
                // its real colour with the knob.
                track = motion::mix_color(theme::LINE, track, k);
            }
            if interactive && response.hovered() {
                track = theme::lighten(track, 0.1);
            }
            painter.rect_filled(rect, radius, track);
            let inset = 3.0;
            let knob_w = (rect.width() * 0.43).max(rect.height());
            let knob_h = rect.height() - 2.0 * inset;
            let x_off = rect.min.x + inset;
            let x_on = rect.max.x - inset - knob_w;
            let mut knob_color = if interactive {
                theme::BLUE
            } else {
                theme::INK_WEAK
            };
            let x = match reveal {
                // No reveal: the knob rides the spring.
                None => x_off + (x_on - x_off) * t,
                // Undetermined: track only, no knob (never "off" for an active daemon).
                Some(k) if k <= 0.0 => {
                    return finish_toggle(response, interactive, position);
                }
                // The knob grows out of the middle of the track towards the real side only,
                // so it is never drawn on the side opposite to the real state; the spring
                // keeps its real target, so the hand-over at k = 1 does not jump.
                Some(k) => {
                    let x_mid = rect.center().x - knob_w / 2.0;
                    let x_real = if on { x_on } else { x_off };
                    knob_color = knob_color.gamma_multiply(k);
                    x_mid + (x_real - x_mid) * k
                }
            };
            let knob = Rect::from_min_size(Pos2::new(x, rect.min.y + inset), vec2(knob_w, knob_h));
            painter.rect_filled(
                knob,
                CornerRadius::same((knob_h / 2.0).round().clamp(0.0, 255.0) as u8),
                knob_color,
            );
        }
    }
    finish_toggle(response, interactive, position)
}

/// The start-up reveal knob of [`toggle_switch`] made safe: NaN and negative values are 0 (no
/// knob), values above 1 (and +inf) are 1 (the normal knob).
fn sanitize_reveal_knob(k: f32) -> f32 {
    if k.is_nan() {
        0.0
    } else {
        k.clamp(0.0, 1.0)
    }
}

/// Accessibility info and hover cursor of a [`toggle_switch`] response.
fn finish_toggle(response: Response, interactive: bool, position: Option<bool>) -> Response {
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::Checkbox,
            interactive,
            position.unwrap_or(false),
            "soos-daemon",
        )
    });
    if interactive {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Size of a toggle switch at the reference scale.
pub const TOGGLE_SIZE: Vec2 = Vec2::new(76.0, 27.0);

// ---------------------------------------------------------------------------------------------
// Fixed-rectangle cards, status rows and video overlay chips
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// Checklist rows
// ---------------------------------------------------------------------------------------------
