//! The guided tour: four pages in a dialog, on the first start of this version and from Settings.
//! It only draws and says what the person asked for.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use eframe::egui::{pos2, vec2, Align, Context, Id, Rect, Sense, Ui, Vec2};
use soos_settings::entry;

use super::controls::{self, Kind};
use super::grid::Unit;
use super::icons::{self, Icon};
use super::{settings, shell};
use crate::onboarding::{Tour, TourPage, TOUR_PAGE_COUNT};
use crate::settings_state::{Acts, Reading, Says};
use crate::{brand, motion, theme};

/// What the person asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourEvent {
    /// Go to the next page.
    Next,
    /// Go to the page before.
    Back,
    /// Close the tour: "Skip the tour", "Finish", Escape or a click outside.
    Close,
    /// Close the tour and open Enrollment.
    Enroll,
    /// Turn the row of the settings with this name on or off.
    Turn(&'static str, bool),
}

/// What the tour shows.
#[derive(Clone, Copy)]
pub struct TourView<'a> {
    /// What was read; `None` before the first reading.
    pub reading: Option<&'a Reading>,
    /// A change is running: no other one can start, and the tour stays open.
    pub busy: bool,
    /// Why the last change did not work.
    pub failure: Option<&'a str>,
}

/// Size of the tour, in design pixels.
const SIZE: [f32; 2] = [1240.0, 900.0];
/// Space inside a dialog, in design pixels.
const PAD: f32 = 48.0;
/// The page fades in, in seconds.
const ARRIVES_S: f32 = 0.24;

/// A row of the settings, with the words that it has here.
type Offer = (&'static str, &'static str, &'static str);
/// The two columns of the second page.
const OFFERS: [[Offer; 4]; 2] = [
    [
        ("flag.disabled", "Face unlock", "On the lock screen"),
        (
            "unit.soos-remote",
            "Phone companion",
            "See the lock state, lock from afar",
        ),
        (
            "remote.push_notifications",
            "Wrong password alerts",
            "On your phone",
        ),
        (
            "rule.network-lock",
            "Protect the Wi-Fi",
            "So this PC stays reachable",
        ),
    ],
    [
        ("arrival", "Unlock when I arrive", "Without a key press"),
        (
            "remote.allow_unlock",
            "Unlock from my phone",
            "With your passkey",
        ),
        (
            "remote.camera_view",
            "Live camera view",
            "From your phone, never recorded",
        ),
        (
            "remote.offline_alerts",
            "Back online alerts",
            "After being offline",
        ),
    ],
];

/// The title and the sentences of a page.
fn words(page: TourPage) -> (&'static str, &'static str) {
    match page {
        TourPage::Welcome => (
            "Welcome to soos",
            "soos recognizes your face and unlocks this PC. Recognition runs on this PC, and your \
             password always keeps working.",
        ),
        TourPage::Switches => (
            "What is on",
            "Turn off what you do not need, now or later in Settings.",
        ),
        TourPage::Enroll => (
            "Enroll your face",
            "Four angles, about twenty seconds. soos keeps a numeric description of your face, \
             encrypted, and never a picture.",
        ),
        TourPage::Phone => (
            "Add your phone",
            "Your phone can show whether this PC is locked, lock it from afar and warn you about \
             wrong passwords. Tailscale must be installed on both. You can do this later in \
             Settings.",
        ),
    }
}

/// Shows the tour when it is open, and returns what the person asked for.
pub fn show_tour(ctx: &Context, unit: Unit, tour: &Tour, view: &TourView<'_>) -> Option<TourEvent> {
    if !tour.is_open() {
        return None;
    }
    let (asked, leave) = shell::dialog(ctx, unit, "tour", SIZE[0], |ui, opens| {
        let id = Id::new("soos_tour_page");
        let turned = ui.data_mut(|d| {
            let before = d.get_temp_mut_or_insert_with(id, || tour.generation());
            std::mem::replace(before, tour.generation()) != tour.generation()
        });
        let size = vec2(ui.available_width(), unit.px(SIZE[1] - 2.0 * PAD));
        let (whole, _) = ui.allocate_exact_size(size, Sense::hover());
        let foot = whole.with_min_y(whole.max.y - unit.px(controls::BUTTON_H));
        dots(ui, unit, whole, tour.index());
        let there =
            motion::fade_in_on_change(ui.ctx(), id.with("fade"), tour.generation(), ARRIVES_S);
        // Something that is on and does not work is said at once.
        let there = if tour.page() == TourPage::Switches && warned(view) {
            1.0
        } else {
            there
        };
        let over = motion::with_opacity(ui, there, |ui| page(ui, unit, whole, foot, tour, view));
        if let Some(cause) = view.failure {
            let line = foot.translate(vec2(0.0, -unit.px(66.0)));
            controls::line(ui, line, Align::Min, cause, unit.medium(26.0), theme::WINE);
            controls::told(ui, line, cause).on_hover_text(cause);
        }
        over.or(answers(
            ui,
            unit,
            foot,
            tour.page(),
            view.busy,
            opens || turned,
        ))
    });
    asked.or((leave && !view.busy).then_some(TourEvent::Close))
}

/// Whether a switch of the second page holds a warning.
fn warned(view: &TourView<'_>) -> bool {
    view.reading.is_some_and(|reading| {
        let mut offers = OFFERS.iter().flatten().filter_map(|(name, ..)| entry(name));
        offers.any(|entry| settings::warns(&reading.row(entry).says, &reading.known, entry))
    })
}

/// One dot for each page: the one of this page is longer.
fn dots(ui: &Ui, unit: Unit, whole: Rect, index: usize) {
    let mut x = whole.min.x;
    let mut end = x;
    for dot in 0..TOUR_PAGE_COUNT {
        let here = dot == index;
        let width = unit.px(if here { 44.0 } else { 13.0 });
        let color = if here { theme::BLUE } else { theme::PALE_4 };
        let rect = Rect::from_min_size(
            pos2(x, whole.min.y + unit.px(9.0)),
            vec2(width, unit.px(13.0)),
        );
        ui.painter().rect_filled(rect, unit.corner(6.5), color);
        end = rect.max.x;
        x = end + unit.px(13.0);
    }
    let place = Rect::from_min_max(whole.min, pos2(end, whole.min.y + unit.px(30.0)));
    let text = format!("Step {} of {TOUR_PAGE_COUNT}", index.saturating_add(1));
    controls::told(ui, place, &text);
}

fn page(
    ui: &mut Ui,
    unit: Unit,
    whole: Rect,
    foot: Rect,
    tour: &Tour,
    view: &TourView<'_>,
) -> Option<TourEvent> {
    let (title, text) = words(tour.page());
    let at = whole.min + vec2(0.0, unit.px(38.0));
    let line = Rect::from_min_size(at, vec2(whole.width(), unit.line(62.0)));
    let font = unit.medium(48.0);
    controls::line(ui, line, Align::Min, title, font, theme::BLUE);
    let below = line.left_bottom() + vec2(0.0, unit.px(16.0));
    let font = unit.font(27.0);
    let tall = controls::paragraph(ui, below, whole.width(), text, font, theme::INK_SECOND);
    let said = line.with_max_y(below.y + tall);
    controls::told(ui, said, &format!("{title}. {text}"));

    let room = Rect::from_min_max(pos2(whole.min.x, below.y + tall), foot.right_top());
    match tour.page() {
        TourPage::Welcome => {
            let size = Vec2::new(unit.px(760.0), unit.px(96.0));
            let logo = Rect::from_center_size(room.center(), size);
            brand::paint_wordmark(ui, logo, theme::BLUE);
            None
        }
        TourPage::Switches => offers(ui, unit, room, view),
        TourPage::Enroll => {
            picture(ui, unit, room, &icons::FACE);
            None
        }
        TourPage::Phone => {
            picture(ui, unit, room, &icons::PHONE);
            None
        }
    }
}

fn picture(ui: &Ui, unit: Unit, room: Rect, icon: &Icon) {
    let side = unit.px(260.0).min(room.height());
    let place = Rect::from_center_size(room.center(), Vec2::splat(side));
    icons::paint(ui.painter(), place, icon, unit.px(9.8), theme::BLUE);
}

/// The switches of the second page: the same states and the same changes as the rows of Settings.
fn offers(ui: &mut Ui, unit: Unit, room: Rect, view: &TourView<'_>) -> Option<TourEvent> {
    let mut asked = None;
    let gap = unit.px(44.0);
    let width = (room.width() - gap) / 2.0;
    let top = room.min.y + unit.px(20.0);
    let height = unit
        .px(99.0)
        .max(unit.line(66.0))
        .min((room.max.y - top - unit.px(70.0)) / 4.0);
    for (column, offers) in OFFERS.iter().enumerate() {
        let left = room.min.x + (width + gap) * column as f32;
        for (place, offer) in offers.iter().enumerate() {
            let at = pos2(left, top + height * place as f32);
            if place > 0 {
                shell::hairline(ui, unit, at, left + width);
            }
            let rect = Rect::from_min_size(at, vec2(width, height));
            asked = asked.or(offer_row(ui, unit, rect, *offer, view));
        }
    }
    asked
}

fn offer_row(
    ui: &mut Ui,
    unit: Unit,
    rect: Rect,
    (name, title, sentence): Offer,
    view: &TourView<'_>,
) -> Option<TourEvent> {
    let row = view
        .reading
        .zip(entry(name))
        .map(|(reading, entry)| reading.row(entry));
    let acts = row.as_ref().map_or(Acts::Nothing, |row| row.acts);
    let note = match row.map(|row| row.says) {
        None => Some("Checking...".to_owned()),
        Some(Says::Note(note)) => Some(note),
        Some(Says::Nothing | Says::Value(_)) => None,
    };

    let [wide, tall] = controls::SWITCH;
    let free = !view.busy;
    let (control, asked) = match acts {
        // The state is not known: what can still be done has a button.
        Acts::Buttons { off, on } if off || on => {
            let text = if off { "Turn off" } else { "Turn on" };
            let size = vec2(
                controls::button_width(ui, unit, text),
                unit.px(controls::BUTTON_H),
            );
            let place = at_the_end(rect, size);
            let pressed = controls::button(ui, unit, place, Kind::Plain, text, free, title);
            let asked = pressed.on_hover_text(title).clicked();
            (place, asked.then_some(!off))
        }
        acts => {
            let (on, open) = match acts {
                Acts::Switch { on, open } => (Some(on), open),
                Acts::Buttons { .. } | Acts::Choice { .. } | Acts::Nothing => (None, false),
            };
            let place = at_the_end(rect, vec2(unit.px(wide), unit.px(tall)));
            let asked = controls::switch(ui, unit, place, on, open && free, title).clicked();
            (place, on.filter(|_| asked).map(|on| !on))
        }
    };

    let words = rect.with_max_x(control.min.x - unit.px(16.0));
    let (first, second) = words.split_top_bottom_at_fraction(0.5);
    let near = unit.px(5.0);
    let first = first.translate(vec2(0.0, near));
    let second = second.translate(vec2(0.0, -near));
    let font = unit.medium(26.0);
    controls::line(ui, first, Align::Min, title, font, theme::INK);
    let (text, color) = match &note {
        Some(note) => (note.as_str(), settings::note_ink(note)),
        None => (sentence, theme::INK_SECOND),
    };
    // A long note is a little smaller rather than cut.
    let wide = controls::text_width(ui, text, unit.font(24.0)).max(1.0);
    let font = unit.font(24.0 * (words.width() / wide).clamp(0.86, 1.0));
    controls::line(ui, second, Align::Min, text, font, color);
    let said = controls::told(ui, words, &format!("{title}. {text}"));
    if note.is_some() {
        said.on_hover_text(text);
    }
    asked.map(|on| TourEvent::Turn(name, on))
}

fn at_the_end(rect: Rect, size: Vec2) -> Rect {
    Rect::from_min_size(
        pos2(rect.max.x - size.x, rect.center().y - size.y / 2.0),
        size,
    )
}

/// The buttons at the bottom. `first`: the page just arrived, its main button takes the keyboard.
fn answers(
    ui: &mut Ui,
    unit: Unit,
    foot: Rect,
    page: TourPage,
    busy: bool,
    first: bool,
) -> Option<TourEvent> {
    let back = (Kind::Plain, "Back", TourEvent::Back);
    let next = |text| (Kind::Primary, text, TourEvent::Next);
    let mut answers = match page {
        TourPage::Welcome => vec![next("Next")],
        TourPage::Switches => vec![back, next("Next")],
        TourPage::Enroll => vec![
            back,
            (Kind::Plain, "Later", TourEvent::Next),
            (Kind::Primary, "Enroll now", TourEvent::Enroll),
        ],
        TourPage::Phone => vec![back, (Kind::Primary, "Finish", TourEvent::Close)],
    };
    if page != TourPage::Phone {
        answers.insert(0, (Kind::Quiet, "Skip the tour", TourEvent::Close));
    }
    let gap = unit.px(16.0);
    let widths: Vec<f32> = answers
        .iter()
        .map(|(_, text, _)| controls::button_width(ui, unit, text))
        .collect();
    let mut right = foot.max.x - widths.iter().map(|width| width + gap).sum::<f32>() + gap;
    let mut asked = None;
    for ((kind, text, event), width) in answers.into_iter().zip(widths) {
        let left = if kind == Kind::Quiet {
            foot.min.x
        } else {
            right
        };
        right += width + gap;
        let rect = Rect::from_min_size(pos2(left, foot.min.y), vec2(width, foot.height()));
        // A change that runs can still fail: the tour stays to say it.
        let free = !busy || matches!(event, TourEvent::Next | TourEvent::Back);
        let response = controls::button(ui, unit, rect, kind, text, free, "tour");
        if first && kind == Kind::Primary {
            response.request_focus();
        }
        if response.clicked() {
            asked = Some(event);
        }
    }
    asked
}
