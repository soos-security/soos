//! The drawn phone at the bottom right corner of the window (GitHub #920): it shows its edge, rises
//! under the pointer or after a click, and holds the code that links a phone, or what the linked
//! phone may do. It says only what was read, and asks for changes the way the settings do.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use std::time::Duration;

use eframe::egui::epaint::tessellator::path::rounded_rectangle;
use eframe::egui::epaint::{CornerRadiusF32, PathShape, PathStroke};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, Context, Id, Key, Mesh, Order, Painter, Pos2, Rect, Sense,
    Shape, Stroke, Ui, WidgetInfo, WidgetType,
};
use soos_settings::{entry, Value};

use super::controls::{self, Kind};
use super::dialogs;
use super::grid::Unit;
use super::Ask;
use crate::local_time::Zone;
use crate::phone_link::{Picture, Step};
use crate::phones::Phone;
use crate::settings_state::{Acts, Reading, Says, AS_ROOT};
use crate::{motion, theme};

/// Size of the phone, in design pixels.
const SIZE: [f32; 2] = [375.0, 786.0];
/// How much of it is in the window at rest, and how far its top is from the bottom once raised.
const REST: f32 = 78.0;
const RAISED: f32 = 806.0;
/// How long it moves, in seconds, and its curve.
const MOVES_S: f32 = 0.7;
const CURVE: [f32; 4] = [0.22, 1.0, 0.36, 1.0];
/// The pointer that only crosses the phone, or slips off for a moment, moves nothing.
const ENTERS_S: f64 = 0.07;
const LEAVES_S: f64 = 0.28;
/// Pixels of the screen for a module of the code: under this the code goes in a dialog, larger.
const LEAST_MODULE: f32 = 4.0;
/// Left and width of what is on its screen.
const LEFT: f32 = 36.0;
const WIDE: f32 = 303.0;

/// The colours of the screen, from its top to its bottom.
const SKY: [(f32, Color32); 4] = [
    (0.0, theme::BLUE),
    (0.28, Color32::from_rgb(0x4B, 0x5C, 0xC4)),
    (0.68, theme::PINK),
    (0.96, theme::PALE),
];
/// The colours of the metal, from one corner to the other.
const METAL: [(f32, Color32); 5] = [
    (0.0, Color32::from_rgb(0xDF, 0xE2, 0xE8)),
    (0.22, Color32::from_rgb(0x8C, 0x90, 0x99)),
    (0.45, Color32::from_rgb(0xC9, 0xCC, 0xD3)),
    (0.78, Color32::from_rgb(0x7C, 0x80, 0x89)),
    (1.0, Color32::from_rgb(0xB9, 0xBC, 0xC4)),
];
/// The buttons on its sides: left, top, height.
const SIDES: [[f32; 3]; 4] = [
    [-4.0, 196.0, 36.0],
    [-4.0, 258.0, 59.0],
    [-4.0, 331.0, 59.0],
    [373.0, 244.0, 93.0],
];
const CARD: Color32 = Color32::from_rgba_premultiplied(202, 205, 217, 217);
const LINKED: Color32 = Color32::from_rgb(0x3D, 0xDC, 0x84);

/// What a linked phone may do: the row of the settings and its short name.
const MAY: [(&str, &str); 4] = [
    ("remote.allow_unlock", "Unlock"),
    ("remote.push_notifications", "Alerts"),
    ("remote.camera_view", "Live camera"),
    ("remote.allow_funnel", "From anywhere"),
];

/// Everything the phone shows.
pub struct View<'a> {
    /// What was read; `None` before the first reading.
    pub reading: Option<&'a Reading>,
    /// The time zone of this PC.
    pub zone: &'a Zone,
    /// The code that was asked from here, and how long it can still be used.
    pub code: Option<(&'a Step, Duration)>,
    /// A change is running: no other one can start.
    pub busy: bool,
    /// Nothing is over the window: no dialog and no start-up.
    pub free: bool,
    /// The right edge of the tiles, at the bottom of the window.
    pub corner: Pos2,
}

/// Whether the phone is raised, kept from one frame to the next.
#[derive(Debug, Default)]
pub struct State {
    /// By a click or by the keyboard: it stays.
    up: bool,
    /// By the pointer: it leaves with it.
    over: bool,
    inside: bool,
    /// When the pointer came or left, until that counts.
    since: Option<f64>,
}

impl State {
    /// Puts the phone back at the edge of the window.
    pub fn put_away(&mut self) {
        *self = Self {
            inside: self.inside,
            ..Self::default()
        };
    }

    /// Whether the phone is raised, or about to be.
    pub fn raised(&self) -> bool {
        self.up || self.over
    }

    fn follow(&mut self, ctx: &Context, inside: bool) {
        let now = ctx.input(|i| i.time);
        if inside != self.inside {
            self.inside = inside;
            self.since = Some(now);
        }
        let Some(since) = self.since else {
            return;
        };
        let wait = if inside { ENTERS_S } else { LEAVES_S };
        if now - since >= wait {
            self.over = inside;
            self.since = None;
        } else {
            ctx.request_repaint_after(Duration::from_secs_f64((since + wait - now).max(0.001)));
        }
    }
}

/// What there is to say.
enum Screen<'a> {
    /// No phone can be shown, and why.
    Not(String),
    /// No phone is linked.
    Free,
    /// These phones are linked.
    Linked(&'a [Phone]),
}

fn screen(reading: &Reading) -> Screen<'_> {
    if reading.features.running_as_root {
        return Screen::Not(AS_ROOT.to_owned());
    }
    if reading.known.on("unit.soos-remote") == Some(false) {
        return Screen::Not("The phone companion is off".to_owned());
    }
    let says = entry("phones.linked").map(|entry| reading.row(entry).says);
    match (says, &reading.phones) {
        (Some(Says::Nothing), Some(phones)) if phones.is_empty() => Screen::Free,
        (Some(Says::Nothing), Some(phones)) => Screen::Linked(phones),
        (Some(Says::Note(why)), _) if why != "Unknown" => Screen::Not(why),
        _ => Screen::Not("The linked phones are not known".to_owned()),
    }
}

/// Whether `picture` is large enough on the phone for a real one to read it.
pub fn fits(ctx: &Context, unit: Unit, picture: &Picture) -> bool {
    let side = own(unit).px(WIDE - 16.0) * ctx.pixels_per_point();
    side / picture.side() as f32 >= LEAST_MODULE
}

/// The phone keeps its shape: it grows with the letters, which have a least size.
fn own(unit: Unit) -> Unit {
    Unit {
        u: unit.text,
        text: unit.text,
    }
}

/// Draws the phone and returns what the person asked for.
pub fn show(ctx: &Context, unit: Unit, view: &View<'_>, state: &mut State) -> Option<Ask> {
    let unit = own(unit);
    let there = view.reading.is_some();
    let id = Id::new("soos_phone");
    let place = |height: f32| {
        let left_top = view.corner - vec2(unit.px(SIZE[0]), unit.px(height));
        Rect::from_min_size(left_top, vec2(unit.px(SIZE[0]), unit.px(SIZE[1])))
    };
    let target = match (there, state.raised()) {
        (false, _) => 0.0,
        (true, false) => REST,
        (true, true) => RAISED,
    };
    let height = motion::tween_value(ctx, id.with("height"), target, MOVES_S, CURVE);

    // The place that raises it does not move with it.
    let zone = place(target).expand(unit.px(14.0));
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let calm = view.free && there && !egui::Popup::is_any_open(ctx);
    let pressed = ctx.input(|i| i.pointer.any_down());
    let inside = calm && pointer.is_some_and(|at| zone.contains(at)) && (state.over || !pressed);
    state.follow(ctx, inside);
    if calm && state.raised() {
        let outside = ctx.input(|i| {
            let press = i.pointer.press_origin().filter(|_| i.pointer.any_pressed());
            press.is_some_and(|at| !zone.contains(at))
        });
        if outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
            state.put_away();
        }
    }
    let reading = view.reading?;
    if height <= 0.0 {
        return None;
    }

    let screen = screen(reading);
    let body = place(height);
    let mut ask = None;
    egui::Area::new(id)
        .order(Order::Middle)
        .fixed_pos(body.min)
        .constrain(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.style_mut().visuals.disabled_alpha = 1.0;
            ui.allocate_rect(body, Sense::hover());
            if !view.free {
                ui.disable();
            }
            let phone = Drawn { unit, at: body.min };
            let raised = ((height - REST) / (RAISED - REST)).clamp(0.0, 1.0);
            phone.case(ui);
            phone.island(ui, &screen, raised);
            // At rest nothing on it can be reached, by the keyboard either.
            if height > REST {
                ui.scope(|ui| {
                    if !state.raised() {
                        ui.disable();
                    }
                    ask = phone.content(ui, view, reading, &screen);
                });
            }
            if phone.edge(ui, &screen, state) {
                if state.up {
                    state.put_away();
                } else {
                    state.up = true;
                }
            }
        });
    match &ask {
        // The code stays on screen until it is put away, wherever the pointer goes.
        Some(Ask::LinkOnPhone) => state.up = true,
        Some(Ask::PhoneSettings) => state.put_away(),
        _ => {}
    }
    ask
}

/// The colour of `stops` at `at`, from 0 to 1.
fn gradient(stops: &[(f32, Color32)], at: f32) -> Color32 {
    let next = stops.iter().position(|(stop, _)| *stop >= at);
    let next = next.unwrap_or(stops.len().saturating_sub(1));
    let (Some(from), Some(to)) = (stops.get(next.saturating_sub(1)), stops.get(next)) else {
        return Color32::TRANSPARENT;
    };
    let way = (at - from.0) / (to.0 - from.0).max(f32::EPSILON);
    motion::mix_color(from.1, to.1, way.clamp(0.0, 1.0))
}

fn outline(rect: Rect, radius: f32) -> Vec<Pos2> {
    let mut points = Vec::new();
    rounded_rectangle(&mut points, rect, CornerRadiusF32::same(radius));
    points
}

/// Paints `rect` with round corners, `colors` from its top to its bottom.
fn sky(painter: &Painter, rect: Rect, radius: f32, colors: &[(f32, Color32)]) {
    let mut levels: Vec<f32> = (0..=12_u8)
        .map(|step| radius * (1.0 - (f32::from(step) * std::f32::consts::PI / 24.0).cos()))
        .collect();
    levels.extend(colors.iter().map(|(stop, _)| stop * rect.height()));
    let foot: Vec<f32> = levels.iter().map(|y| rect.height() - y).collect();
    levels.extend(foot.into_iter().filter(|y| *y >= rect.height() - radius));
    levels.sort_by(f32::total_cmp);
    let mut mesh = Mesh::default();
    for (row, y) in (0_u32..).zip(levels) {
        let deep = (radius - y).max(y - (rect.height() - radius)).max(0.0);
        let cut = radius - (radius * radius - deep * deep).max(0.0).sqrt();
        let color = gradient(colors, y / rect.height());
        let y = rect.min.y + y;
        mesh.colored_vertex(pos2(rect.min.x + cut, y), color);
        mesh.colored_vertex(pos2(rect.max.x - cut, y), color);
        if let Some(above) = row.checked_sub(1).map(|row| row.saturating_mul(2)) {
            mesh.add_triangle(above, above.saturating_add(1), above.saturating_add(2));
            let last = above.saturating_add(3);
            mesh.add_triangle(above.saturating_add(1), above.saturating_add(2), last);
        }
    }
    painter.add(mesh);
}

/// The phone at its place of this frame.
struct Drawn {
    unit: Unit,
    at: Pos2,
}

impl Drawn {
    /// A place on the phone, in design pixels.
    fn rect(&self, [left, top, width, height]: [f32; 4]) -> Rect {
        let px = |v| self.unit.px(v);
        Rect::from_min_size(
            self.at + vec2(px(left), px(top)),
            vec2(px(width), px(height)),
        )
    }

    /// The metal, the black around the screen, the screen.
    fn case(&self, ui: &Ui) {
        let (unit, painter) = (self.unit, ui.painter());
        let body = self.rect([0.0, 0.0, SIZE[0], SIZE[1]]);
        painter.add(self.shadow(body, 64.0, [0.0, 30.0], 70.0, 0x70));
        for [left, top, height] in SIDES {
            let side = self.rect([left, top, 6.0, height]);
            painter.rect_filled(side, unit.corner(3.0), gradient(&METAL, 0.45));
        }
        let ring = unit.px(5.0);
        painter.add(Shape::Path(PathShape {
            points: outline(body.shrink(ring / 2.0), unit.px(61.5)),
            closed: true,
            fill: Color32::BLACK,
            stroke: PathStroke::new_uv(ring, |rect, at| {
                let way = (at - rect.min) / rect.size();
                gradient(&METAL, ((way.x + way.y) / 2.0).clamp(0.0, 1.0))
            }),
        }));
        let glass = body.shrink(unit.px(11.0));
        sky(painter, glass, unit.px(53.0), &SKY);
        // The black covers the steps of the round corners.
        painter.add(PathShape::closed_line(
            outline(glass, unit.px(53.0)),
            Stroke::new(unit.px(4.0), Color32::BLACK),
        ));
    }

    fn shadow(&self, rect: Rect, corner: f32, [x, y]: [f32; 2], blur: f32, strength: u8) -> Shape {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "at most 70 design pixels, of at most a point each"
        )]
        let shadow = egui::Shadow {
            offset: [self.unit.px(x) as i8, self.unit.px(y) as i8],
            blur: self.unit.px(blur) as u8,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(0x0A, 0x1C, 0x55, strength),
        };
        shadow.as_shape(rect, self.unit.corner(corner)).into()
    }

    /// What the edge of the phone says at rest.
    fn island(&self, ui: &Ui, screen: &Screen<'_>, raised: f32) {
        let unit = self.unit;
        let mix = |rest: f32, up: f32| rest + (up - rest) * raised;
        let (width, height) = (mix(264.0, 108.0), mix(44.0, 32.0));
        let island = self.rect([(SIZE[0] - width) / 2.0, 22.0, width, height]);
        let corner = unit.corner(height / 2.0);
        ui.painter().rect_filled(island, corner, Color32::BLACK);
        let strength = 1.0 - raised * 3.0;
        if strength <= 0.0 {
            return;
        }
        let painter = ui
            .painter()
            .with_clip_rect(island.intersect(ui.clip_rect()));
        let white = theme::WHITE.gamma_multiply(strength);
        let (words, linked) = match screen {
            Screen::Linked([_]) => ("Phone linked", true),
            Screen::Linked(_) => ("Phones linked", true),
            Screen::Free => ("Link a phone", false),
            Screen::Not(_) => ("Your phone", false),
        };
        let text = painter.layout_no_wrap(words.to_owned(), unit.medium(24.0), white);
        let dot = if linked { unit.px(24.0) } else { 0.0 };
        let start = island.center() - vec2((text.size().x + dot) / 2.0, text.size().y / 2.0);
        if linked {
            let at = pos2(start.x + unit.px(6.0), island.center().y);
            painter.circle_filled(at, unit.px(6.0), LINKED.gamma_multiply(strength));
        }
        painter.galley(start + vec2(dot, 0.0), text, white);
    }

    /// The part that raises the phone, or puts it away. Returns whether it was pressed.
    fn edge(&self, ui: &mut Ui, screen: &Screen<'_>, state: &State) -> bool {
        let rect = self.rect([0.0, 0.0, SIZE[0], 74.0]);
        let response = ui.interact(rect, ui.id().with("edge"), Sense::click());
        let name = match screen {
            _ if state.up => "Put the phone away",
            Screen::Linked([_]) => "Linked phone",
            Screen::Linked(_) => "Linked phones",
            Screen::Free => "Link your phone",
            Screen::Not(_) => "Your phone",
        };
        let mark = rect.shrink(self.unit.px(8.0));
        controls::focus_mark(ui, self.unit, &response, mark, 40.0, theme::PINK);
        let response = controls::finish(response, true, || {
            WidgetInfo::selected(WidgetType::Button, true, state.raised(), name)
        });
        response.clicked()
    }

    fn card(&self, ui: &Ui, top: f32, height: f32) -> Rect {
        let rect = self.rect([LEFT, top, WIDE, height]);
        ui.painter()
            .add(self.shadow(rect, 12.5, [0.0, 10.0], 30.0, 0x33));
        ui.painter().rect_filled(rect, self.unit.radius(), CARD);
        rect
    }

    /// Words in the middle of the screen from `top` down. Returns where they end.
    fn words(&self, ui: &Ui, top: f32, text: &str, size: f32, ink: Color32) -> f32 {
        let place = self
            .rect([LEFT, top, WIDE, 0.0])
            .shrink2(vec2(self.unit.px(12.0), 0.0));
        let font = self.unit.medium(size);
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, ink, place.width());
        job.halign = Align::Center;
        let words = ui.painter().layout_job(job);
        let tall = words.size().y;
        controls::told(ui, place.with_max_y(place.min.y + tall), text);
        ui.painter().galley(place.center_top(), words, ink);
        top + tall / self.unit.u
    }

    fn button(&self, ui: &mut Ui, place: [f32; 3], kind: Kind, text: &str, open: bool) -> bool {
        let [left, top, width] = place;
        let rect = self.rect([left, top, width, controls::BUTTON_H]);
        ui.painter().rect_filled(rect, self.unit.radius(), CARD);
        controls::button(ui, self.unit, rect, kind, text, open, "phone").clicked()
    }

    fn content(
        &self,
        ui: &mut Ui,
        view: &View<'_>,
        reading: &Reading,
        screen: &Screen<'_>,
    ) -> Option<Ask> {
        match screen {
            Screen::Not(why) => {
                let end = self.titled(ui, 133.0, why, None);
                self.button(
                    ui,
                    [LEFT, end + 12.0, WIDE],
                    Kind::Primary,
                    "Settings",
                    true,
                )
                .then_some(Ask::PhoneSettings)
            }
            Screen::Free => self.code(ui, view),
            Screen::Linked(phones) => self.linked(ui, view, reading, phones),
        }
    }

    /// A card with a title and a line under it. Returns where it ends.
    fn titled(&self, ui: &Ui, top: f32, title: &str, under: Option<&str>) -> f32 {
        let size = if title.len() > 30 { 27.0 } else { 34.0 };
        let measure = |text: &str, size: f32| {
            let wide = self.unit.px(WIDE - 24.0);
            let font = self.unit.medium(size);
            let paper = ui
                .painter()
                .layout(text.to_owned(), font, theme::BLUE, wide);
            paper.size().y / self.unit.u
        };
        let tall = measure(title, size) + under.map_or(0.0, |text| 4.0 + measure(text, 24.0));
        self.card(ui, top, tall + 36.0);
        let end = self.words(ui, top + 18.0, title, size, theme::BLUE);
        if let Some(under) = under {
            self.words(ui, end + 4.0, under, 24.0, theme::INK_SECOND);
        }
        top + tall + 36.0
    }

    /// No phone is linked: the code, or the button that makes one.
    fn code(&self, ui: &mut Ui, view: &View<'_>) -> Option<Ask> {
        const TOP: f32 = 229.0;
        const UNDER: f32 = TOP + WIDE + 12.0;
        self.titled(ui, 133.0, "Link your phone", None);
        let card = self.card(ui, TOP, WIDE);
        let ink = theme::INK;
        let button = match view.code {
            Some((Step::Code(picture), left)) => {
                dialogs::symbol(ui, card.shrink(self.unit.px(8.0)), picture, LEAST_MODULE);
                let end = self.words(ui, UNDER, SCAN, 23.0, ink) + 10.0;
                let bar = self.rect([LEFT, end, WIDE, 8.0]);
                let share = (left.as_secs_f32() / 300.0).clamp(0.0, 1.0);
                let white = Color32::from_white_alpha(128);
                ui.painter().rect_filled(bar, self.unit.corner(4.0), white);
                let rest = bar.with_max_x(bar.min.x + bar.width() * share);
                ui.painter()
                    .rect_filled(rest, self.unit.corner(4.0), theme::BLUE);
                let clock = format!("Valid for {} at most", dialogs::clock(left));
                self.words(ui, end + 14.0, &clock, 23.0, ink);
                ui.ctx().request_repaint_after(Duration::from_millis(500));
                return None;
            }
            Some((Step::Preparing, _)) => {
                self.words(ui, UNDER, "Making the code...", 24.0, ink);
                return None;
            }
            Some((Step::Expired, _)) => {
                self.words(ui, UNDER, "This code has expired.", 24.0, ink);
                "New code"
            }
            _ => "Show the code",
        };
        let wide = controls::button_width(ui, self.unit, button) / self.unit.u;
        let top = TOP + (WIDE - controls::BUTTON_H) / 2.0;
        let place = [LEFT + (WIDE - wide) / 2.0, top, wide];
        self.button(ui, place, Kind::Primary, button, !view.busy)
            .then_some(Ask::LinkOnPhone)
    }

    /// What the linked phone may do.
    fn linked(
        &self,
        ui: &mut Ui,
        view: &View<'_>,
        reading: &Reading,
        phones: &[Phone],
    ) -> Option<Ask> {
        const ROW: f32 = 62.0;
        let mut ask = None;
        let end = match phones {
            [phone] => {
                let since = format!("since {}", view.zone.date(phone.since).day());
                self.titled(ui, 81.0, "Phone linked", Some(&since))
            }
            _ => self.titled(ui, 81.0, &format!("{} phones linked", phones.len()), None),
        };
        let top = end + 12.0;
        self.card(ui, top, 4.0 * ROW + 4.0);
        for (at, (name, title)) in (0_u8..).zip(MAY) {
            let Some(entry) = entry(name) else {
                continue;
            };
            let y = top + 2.0 + f32::from(at) * ROW;
            let row = self.rect([LEFT + 16.0, y, WIDE - 32.0, ROW]);
            if at > 0 {
                let line = Stroke::new(self.unit.px(1.5), theme::BLUE.gamma_multiply(0.17));
                ui.painter().hline(row.x_range(), row.min.y, line);
            }
            let font = self.unit.medium(25.0);
            let known = reading.known.value(name);
            let shown = reading.row(entry);
            // On, but something keeps it from working: Settings says what, and the pointer too.
            let works = !matches!(
                (&shown.says, shown.acts),
                (Says::Note(_), Acts::Switch { on: true, .. })
            );
            if works {
                controls::line(ui, row, Align::Min, title, font, theme::INK);
            } else {
                let (over, under) = row.split_top_bottom_at_fraction(0.55);
                controls::line(ui, over, Align::Min, title, font, theme::INK);
                let small = self.unit.medium(20.0);
                controls::line(ui, under, Align::Min, "Paused", small, theme::WATCH);
            }
            let (on, open) = match shown.acts {
                Acts::Switch { on, open } => (Some(on), open),
                _ => (known.map(|value| value == Value::Switch(true)), false),
            };
            let [width, height] = controls::SWITCH.map(|side| self.unit.px(side * 0.86));
            let middle = pos2(row.max.x - width / 2.0, row.center().y);
            let place = Rect::from_center_size(middle, vec2(width, height));
            let small = Unit {
                u: self.unit.u * 0.86,
                text: self.unit.text,
            };
            let mut switch = controls::switch(ui, small, place, on, open && !view.busy, title);
            if let Says::Note(why) = shown.says {
                switch = switch.on_hover_text(&why).on_disabled_hover_text(why);
            }
            if switch.clicked() {
                ask = on.map(|on| Ask::Turn(name, !on));
            }
        }
        let top = top + 4.0 * ROW + 16.0;
        if let [phone] = phones {
            let half = (WIDE - 12.0) / 2.0;
            if self.button(ui, [LEFT, top, half], Kind::Danger, "Unlink", !view.busy) {
                ask = Some(Ask::UnlinkQuestion(phone.print));
            }
            let place = [LEFT + half + 12.0, top, half];
            if self.button(ui, place, Kind::Plain, "Settings", true) {
                ask = Some(Ask::PhoneSettings);
            }
        } else if self.button(ui, [LEFT, top, WIDE], Kind::Plain, "Settings", true) {
            ask = Some(Ask::PhoneSettings);
        }
        ask
    }
}

const SCAN: &str = "Turn on Tailscale on your phone, scan this code, then create your passkey.";
