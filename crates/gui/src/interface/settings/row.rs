//! The rows of the Settings page: what each one says, its controls, its place.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use std::borrow::Cow;
use std::sync::Arc;

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    pos2, vec2, Align, Color32, Galley, Key, Pos2, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo,
    WidgetType,
};
use soos_settings::{Control, Entry, Known, Range, State as Reads, Value};

use super::{typed_id, Place as Found, Sheet, State, Typed, View, DOCUMENTATION};
use crate::app::AppTab;
use crate::draft::NOT_SAVED;
use crate::interface::controls::{self, Kind};
use crate::interface::grid::Unit;
use crate::interface::icons;
use crate::interface::live::LAYERS;
use crate::interface::Ask;
use crate::phones::{PhoneChange, Place};
use crate::preferences::Preferences;
use crate::proximity_status::RowTone;
use crate::settings_state::{
    has_automatic, writes, Acts, Row, Says, AUTOMATIC, SAVING, TURNING_OFF, TURNING_ON,
};
use crate::theme;

/// One row to draw.
pub(super) struct Line {
    pub(super) entry: &'static Entry,
    pub(super) found: Option<Found>,
    pub(super) row: Row,
    /// The phone or the device of the row, when the row is one of a list.
    pub(super) item: Option<Item>,
}

/// One of a list: its title, its sentence, its button.
pub(super) struct Item {
    title: String,
    sentence: String,
    button: Option<(&'static str, Ask)>,
}

/// The rows of `entry`: one, or one for each phone and each device.
pub(super) fn lines(view: &View<'_>, entry: &'static Entry, found: Option<Found>) -> Vec<Line> {
    let row = shown(view, entry);
    let line = |row: &Row, item: Option<Item>| Line {
        entry,
        found,
        row: row.clone(),
        item,
    };
    let button = entry.buttons.first().copied();
    let read = view.reading.filter(|_| row.says == Says::Nothing);
    match entry.name {
        "phones.linked" => {
            let Some(phones) = read.and_then(|reading| reading.phones.as_ref()) else {
                let item = Item {
                    title: "Linked phones".to_owned(),
                    sentence: "The phones that hold a passkey of this PC.".to_owned(),
                    button: None,
                };
                return vec![line(&row, Some(item))];
            };
            if phones.is_empty() {
                let words = entry.note("no phone").unwrap_or_default();
                let (title, sentence) = words.split_once(". ").unwrap_or((words, ""));
                let item = Item {
                    title: title.to_owned(),
                    sentence: sentence.to_owned(),
                    button: Some(("Show the code", Ask::LinkPhone)),
                };
                return vec![line(&row, Some(item))];
            }
            let phones = (1_usize..).zip(phones);
            phones
                .map(|(number, phone)| {
                    let place = entry.note(match phone.place {
                        Place::OnePhone => "one device",
                        Place::MaySync => "may sync",
                        Place::Synced => "synced",
                    });
                    let item = Item {
                        title: entry.title.replace("{n}", &number.to_string()),
                        sentence: entry
                            .sentence
                            .replace("{date}", &view.zone.date(phone.since).day())
                            .replace("{fingerprint}", &phone.print.to_string())
                            .replace("{place}", place.unwrap_or_default()),
                        button: button.map(|words| (words, Ask::UnlinkQuestion(phone.print))),
                    };
                    line(&row, Some(item))
                })
                .collect()
        }
        "phones.notifications" => {
            let Some(devices) = read.and_then(|reading| reading.devices.as_ref()) else {
                return vec![line(&row, None)];
            };
            if devices.is_empty() {
                let mut row = row;
                row.says = Says::Value(entry.note("none").unwrap_or_default().to_owned());
                return vec![line(&row, None)];
            }
            let alone = devices.len() == 1;
            let devices = (1_usize..).zip(devices);
            devices
                .map(|(number, device)| {
                    let since = view.zone.date(device.since).day();
                    let mut row = row.clone();
                    row.says = Says::Value(format!("{}, {since}", device.host));
                    let title = if alone {
                        entry.title.to_owned()
                    } else {
                        format!("Notification device {number}")
                    };
                    let forget = Ask::Phone(PhoneChange::Forget(device.since));
                    let item = Item {
                        title,
                        sentence: entry.sentence.to_owned(),
                        button: button.map(|words| (words, forget)),
                    };
                    line(&row, Some(item))
                })
                .collect()
        }
        _ => vec![line(&row, None)],
    }
}

/// What the row says: from the reading, or from this app for the rows that need none.
pub(super) fn shown(view: &View<'_>, entry: &'static Entry) -> Row {
    let quiet = |says: Says| Row {
        says,
        acts: Acts::Nothing,
        commands: false,
    };
    let of_app = entry.name.starts_with("app.") || entry.name.starts_with("about.");
    match entry.name {
        "about.version" => quiet(Says::Value(entry.mark.unwrap_or_default().to_owned())),
        "about.models" if view.models_verified => {
            let words = entry.note("checked when soos started").unwrap_or_default();
            quiet(Says::Value(words.to_owned()))
        }
        "app.shown_at_start" => {
            let on = LAYERS.iter().zip(view.preferences.shown_at_start);
            let on: Vec<&str> = on
                .filter_map(|((_, name), on)| on.then_some(*name))
                .collect();
            let words = if on.is_empty() {
                "Nothing".to_owned()
            } else {
                on.join(", ")
            };
            quiet(Says::Value(words))
        }
        "app.opening_animation" if view.motion_reduced => quiet(Says::Note(
            "Reduce motion is on: the opening does not play".to_owned(),
        )),
        "app.opening_animation" if view.warned.is_some() => quiet(Says::Note(format!(
            "{}: the opening does not play",
            view.warned.unwrap_or_default()
        ))),
        "app.reduce_motion" if view.motion_forced => quiet(Says::Note(
            entry.note("command line").unwrap_or_default().to_owned(),
        )),
        _ if of_app => quiet(Says::Nothing),
        _ => match view.reading_of(entry) {
            None => quiet(Says::Note("Checking...".to_owned())),
            Some(reading) => {
                let mut row = match view.own.on_its_way(entry.name) {
                    Some(to) => reading.row_with(entry, to),
                    None => reading.row(entry),
                };
                let warns = matches!(&row.says, Says::Note(why) if note_ink(why) == theme::WATCH);
                if view.draft.holds(entry.name) && !warns {
                    row.says = Says::Note(NOT_SAVED.to_owned());
                }
                if let ("alarm.threshold", Says::Value(value)) = (entry.name, &mut row.says) {
                    if let Some(from) = reading.threshold_note() {
                        value.push_str(" · ");
                        value.push_str(from);
                    }
                }
                if let ("phones.nearby", Some(phone)) = (entry.name, view.nearby) {
                    let value = phone.value.to_owned();
                    row.says = match phone.tone {
                        RowTone::Bad => Says::Note(value),
                        _ => Says::Value(value),
                    };
                }
                row
            }
        },
    }
}

const QUIET: [&str; 7] = [
    NOT_SAVED,
    "Checking...",
    "Unknown",
    "Protected",
    SAVING,
    TURNING_ON,
    TURNING_OFF,
];

/// The colour of a note: amber, unless it only says that something is not known.
pub(in crate::interface) fn note_ink(words: &str) -> Color32 {
    if QUIET.contains(&words) {
        theme::INK_QUIET
    } else {
        theme::WATCH
    }
}

/// Whether `says`, beside `entry`, is a warning. The note of a row that is closed is not: it only says
/// what has to be done first.
pub(in crate::interface) fn warns(says: &Says, known: &Known, entry: &Entry) -> bool {
    matches!(says, Says::Note(words) if note_ink(words) == theme::WATCH) && !closed(known, entry)
}

/// The controls of a row, from the last one to the first: they are placed from the right.
enum Part {
    Button(&'static str, Ask),
    Switch(bool, bool, Ask),
    /// The words, the one in use, and what each one asks.
    Segments(Vec<&'static str>, Option<usize>, Vec<Ask>),
    /// The same in a list that opens.
    Menu(Vec<&'static str>, Option<usize>, Vec<Ask>),
    /// The row, its number in words, the number and the ones it can take.
    Stepper(&'static str, String, Option<i64>, Range),
    Slider(&'static str, String, Option<i64>, Range),
    /// The row, its text, the most characters and what the empty field says. Its answer is not an
    /// [`Ask`]: see [`super::take_text`].
    Field(&'static str, String, usize, &'static str),
}

/// Width of a field, in design pixels.
const FIELD_W: f32 = 420.0;

fn parts(line: &Line, view: &View<'_>) -> Vec<Part> {
    let name = line.entry.name;
    let preferences = view.preferences;
    if let Some(item) = &line.item {
        let button = item.button.clone();
        return button
            .map(|(words, ask)| Part::Button(words, ask))
            .into_iter()
            .collect();
    }
    match name {
        "app.opening_animation" => {
            let to = Preferences {
                opening_animation: !preferences.opening_animation,
                ..preferences
            };
            let on = preferences.opening_animation;
            let mut parts = vec![Part::Switch(on, true, Ask::Prefer(to))];
            if !view.motion_reduced && view.warned.is_none() {
                parts.push(Part::Button("Play now", Ask::PlayOpening));
            }
            return parts;
        }
        "app.reduce_motion" => {
            let to = [None, Some(true), Some(false)];
            let chosen = to
                .iter()
                .position(|way| *way == preferences.reduce_motion)
                .unwrap_or(0);
            let to = to.map(|reduce_motion| {
                Ask::Prefer(Preferences {
                    reduce_motion,
                    ..preferences
                })
            });
            let ways = vec!["Same as system", "On", "Off"];
            return vec![Part::Segments(ways, Some(chosen), to.into())];
        }
        "app.shown_at_start" => {
            return vec![Part::Button("Open Live", Ask::Open(AppTab::LiveInspection))]
        }
        // A row that is closed, not read yet or refused to root says why.
        "phones.link" if line.row.says == Says::Nothing => {
            return vec![Part::Button("Show the code", Ask::LinkPhone)]
        }
        "phones.sign_out" if line.row.says == Says::Nothing && view.reading.is_some() => {
            let ask = Ask::Phone(PhoneChange::SignOut);
            return vec![Part::Button("Sign out", ask)];
        }
        "about.profiles" => return vec![Part::Button("Open", Ask::Open(AppTab::Profiles))],
        "about.tour" => return vec![Part::Button("Start", Ask::Tour)],
        "about.documentation" => {
            return vec![Part::Button(
                "Copy address",
                Ask::CopyAddress(DOCUMENTATION),
            )]
        }
        _ => {}
    }
    let mut parts = Vec::new();
    match line.row.acts {
        Acts::Nothing => {}
        // Tailscale comes first: the row has a button until it is on.
        Acts::Switch {
            on: false,
            open: true,
        } if name == "remote.allow_funnel" => {
            parts.push(Part::Button("Set up", Ask::Turn(name, true)));
        }
        Acts::Switch { on, open } => parts.push(Part::Switch(on, open, Ask::Turn(name, !on))),
        Acts::Choice { chosen } => {
            let choices = line.entry.choices();
            let ways = choices.iter().map(|choice| choice.title).collect();
            let to = (0..choices.len()).map(|index| Ask::Choose(name, index));
            parts.push(match line.entry.control {
                Control::Menu(_) => Part::Menu(ways, chosen, to.collect()),
                _ => Part::Segments(ways, chosen, to.collect()),
            });
        }
        Acts::Number { at, range, slider } => {
            let known = view.known(line.entry);
            let words = at.map_or_else(String::new, |at| match line.entry.default {
                Some(usual) if at == AUTOMATIC && has_automatic(line.entry) => {
                    known.shown(line.entry, usual)
                }
                _ => known.shown(line.entry, &Value::Number(at)),
            });
            parts.push(match slider {
                true => Part::Slider(name, words, at, range),
                false => Part::Stepper(name, words, at, range),
            });
        }
        Acts::Text { most, hint } => {
            let text = match view.known(line.entry).value(name) {
                Some(Value::Text(text)) => text,
                _ => String::new(),
            };
            parts.push(Part::Field(name, text, most, hint));
        }
        Acts::Buttons { off, on } => {
            if on {
                parts.push(Part::Button("Turn on", Ask::Turn(name, true)));
            }
            if off {
                parts.push(Part::Button("Turn off", Ask::Turn(name, false)));
            }
        }
    }
    let halves = view
        .reading_of(line.entry)
        .map(|reading| reading.missing_half(line.entry))
        .unwrap_or_default();
    if line.row.commands && !halves.is_empty() {
        if halves.iter().any(|half| !view.draft.holds(half.name)) {
            parts.push(Part::Button("Turn on", Ask::Commands(name)));
        }
    } else if line.row.commands {
        let words = match line.entry.kind {
            soos_settings::Kind::Command => line.entry.buttons.first().copied(),
            _ => None,
        };
        let words = words.unwrap_or("Show command");
        parts.push(Part::Button(words, Ask::Commands(name)));
    }
    parts
}

impl Part {
    fn width(&self, ui: &Ui, unit: Unit) -> f32 {
        match self {
            Self::Button(text, _) => controls::button_width(ui, unit, text),
            Self::Switch(..) => unit.px(controls::SWITCH[0]),
            Self::Segments(ways, ..) => controls::segments_width(ui, unit, ways),
            Self::Menu(ways, ..) => controls::menu_width(ui, unit, ways.iter().copied()),
            Self::Stepper(..) => unit.px(controls::STEPPER_W),
            Self::Slider(..) => unit.px(controls::SLIDER_W),
            Self::Field(..) => unit.px(FIELD_W),
        }
    }

    fn show(self, ui: &mut Ui, unit: Unit, middle: Rect, title: &str, free: bool) -> Option<Ask> {
        let tall = |height: f32| {
            Rect::from_center_size(middle.center(), vec2(middle.width(), unit.px(height)))
        };
        match self {
            Self::Button(text, ask) => {
                let rect = tall(controls::BUTTON_H);
                controls::button(ui, unit, rect, Kind::Plain, text, free, title)
                    .on_hover_text(title)
                    .clicked()
                    .then_some(ask)
            }
            Self::Switch(on, open, ask) => {
                let rect = tall(controls::SWITCH[1]);
                controls::switch(ui, unit, rect, Some(on), open && free, title)
                    .clicked()
                    .then_some(ask)
            }
            Self::Segments(ways, chosen, to) => {
                let rect = tall(controls::BUTTON_H);
                // A choice for the app itself waits for nothing.
                let open = free || matches!(to.first(), Some(Ask::Prefer(_)));
                let picked = controls::segments(ui, unit, rect, &ways, chosen, open, title)?;
                to.into_iter().nth(picked)
            }
            Self::Menu(ways, chosen, to) => {
                let rect = tall(controls::BUTTON_H);
                let choice = |text: &&'static str| controls::Choice {
                    text,
                    enabled: free,
                };
                let choices: Vec<controls::Choice<'_>> = ways.iter().map(choice).collect();
                let shown = chosen.and_then(|at| ways.get(at)).copied().unwrap_or("");
                let picked = controls::menu(ui, unit, rect, shown, &choices, None, title)?;
                to.into_iter()
                    .nth(picked)
                    .filter(|_| chosen != Some(picked))
            }
            Self::Stepper(name, words, at, range) => {
                let rect = tall(controls::BUTTON_H);
                // From a number that the row does not offer, a step goes to the next one that it does.
                let to = |up: bool| {
                    let at = at?;
                    let near = if up {
                        at.checked_add(1)?
                    } else {
                        at.checked_sub(range.step)?
                    };
                    range
                        .at_least(near)
                        .filter(|to| (*to > at) == up && *to != at)
                };
                let can = [to(false), to(true)].map(|to| free && to.is_some());
                let step = controls::stepper(ui, unit, rect, &words, can, title)?;
                to(step > 0).map(|to| Ask::Number(name, to))
            }
            Self::Slider(name, words, at, range) => {
                let rect = tall(controls::BUTTON_H);
                let ends = [range.least, range.most];
                let to = controls::slider(ui, unit, rect, &words, at?, ends, free, title)?;
                Some(Ask::Number(name, to))
            }
            Self::Field(name, text, most, hint) => {
                let rect = tall(controls::BUTTON_H);
                let kept: Option<Typed> = ui.data(|data| data.get_temp(typed_id()));
                let kept = kept.filter(|typed| typed.name == name);
                let mut typed = kept.map_or(text, |typed| typed.text);
                let field = controls::field(ui, unit, rect, &mut typed, hint, free, title);
                if field.changed() {
                    let typed = Typed {
                        name,
                        text: typed.chars().take(most).collect(),
                        field: field.id,
                    };
                    ui.data_mut(|data| data.insert_temp(typed_id(), typed));
                }
                if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape)) {
                    ui.data_mut(|data| data.remove::<Typed>(typed_id()));
                }
                None
            }
        }
    }
}

/// Draws one row at `at`, `width` points wide. Returns its height and what was asked.
pub(super) fn row(
    ui: &mut Ui,
    sheet: Sheet<'_>,
    (at, width): (Pos2, f32),
    line: &Line,
    state: &mut State,
) -> (f32, Option<Ask>) {
    let Sheet { unit, view, .. } = sheet;
    let entry = line.entry;
    let known = view.known(entry);
    let item = line.item.as_ref();
    let title = item.map_or_else(|| known.title(entry), |item| item.title.as_str().into());
    let gap = unit.px(26.0);
    let shield = entry.kind == soos_settings::Kind::Administrator;
    let parts = parts(line, view);
    let widths: Vec<f32> = parts.iter().map(|part| part.width(ui, unit)).collect();
    let mut right_width: f32 = widths.iter().map(|width| width + unit.px(18.0)).sum();
    if shield {
        right_width += unit.line(26.0) + unit.px(18.0);
    }
    let (says, tone) = match &line.row.says {
        Says::Nothing => ("", theme::INK_SECOND),
        Says::Value(text) => (text.as_str(), theme::INK),
        Says::Note(text) => (text.as_str(), note_ink(text)),
    };
    let most = unit.line(430.0).min(width * 0.36);
    let mut job = LayoutJob::simple(says.to_owned(), unit.medium(24.0), tone, most);
    job.halign = Align::Max;
    let says_paper = ui.painter().layout_job(job);
    let says_size = if says.is_empty() {
        Vec2::ZERO
    } else {
        says_paper.size()
    };
    if !says.is_empty() {
        right_width += says_size.x + gap;
    }

    // Left: title, sentence, the longer text.
    let left = at.x + gap;
    let words_width = (width - 2.0 * gap - right_width).max(unit.line(200.0));
    let sentence = match entry.name {
        "about.version" => Cow::Borrowed(env!("CARGO_PKG_VERSION")),
        _ => item.map_or_else(
            || known.sentence(entry),
            |item| item.sentence.as_str().into(),
        ),
    };
    let ink = if closed(known, entry) {
        [theme::INK_QUIET; 2]
    } else {
        [theme::INK, theme::INK_SECOND]
    };
    let open = state.open.contains(&entry.name);
    let words = Words {
        title: &title,
        mark: entry.mark.filter(|_| entry.name != "about.version"),
        sentence: &sentence,
        more: entry.more,
        apart: line.found.and_then(|(_, apart)| apart),
        open,
    };
    let top = at.y + unit.px(10.0);
    let paper = words.place(ui, unit, words_width, ink);
    let tall = (paper.height + unit.px(20.0))
        .max(says_size.y + unit.px(20.0))
        .max(unit.px(92.0));
    let one_line = paper.height + unit.px(20.0) <= unit.px(92.0);
    let y = if one_line {
        at.y + (tall - paper.height) / 2.0
    } else {
        top
    };
    let whole = Rect::from_min_size(at, vec2(width, tall));
    if state.goes_to == Some(entry.name) {
        ui.scroll_to_rect(whole, Some(Align::Center));
        state.goes_to = None;
    }

    let place = Rect::from_min_size(pos2(left, y), vec2(words_width, paper.height));
    let toggled = paper.paint(ui, unit, place.min, &title);
    if toggled {
        if open {
            state.open.retain(|name| *name != entry.name);
        } else {
            state.open.push(entry.name);
        }
    }
    let mut ask = None;
    if let Some((section, _)) = line.found {
        // A result opens its row in its section.
        let response = ui.interact(place, ui.id().with(("result", entry.name)), Sense::click());
        controls::focus_mark(
            ui,
            unit,
            &response,
            place.expand(unit.px(4.0)),
            9.0,
            theme::BLUE,
        );
        let response = controls::finish(response, true, || {
            WidgetInfo::labeled(WidgetType::Link, true, format!("{title}, in {section}"))
        });
        if response.clicked() {
            state.open_section(section);
            state.goes_to = Some(entry.name);
        }
    } else {
        let said = if says.is_empty() {
            format!("{title}. {sentence}")
        } else {
            format!("{title}: {says}. {sentence}")
        };
        controls::told(ui, place, &said);
    }

    // Right: what it says, its buttons, its control.
    let middle = if one_line {
        whole.center().y
    } else {
        (at.y + unit.px(46.0)).max(at.y + unit.px(10.0) + says_size.y / 2.0)
    };
    let mut x = whole.max.x - gap;
    let mut places: Vec<(Part, Rect)> = Vec::new();
    for (part, width) in parts.into_iter().zip(widths) {
        let rect = Rect::from_min_max(pos2(x - width, middle), pos2(x, middle));
        x -= width + unit.px(18.0);
        places.push((part, rect));
    }
    if shield {
        let side = unit.line(26.0);
        let square = Rect::from_center_size(pos2(x - side / 2.0, middle), vec2(side, side));
        let color = theme::INK_QUIET;
        icons::paint(ui.painter(), square, &icons::ADMIN, unit.line(2.0), color);
        let mark = ui.interact(square, ui.id().with(("admin", entry.name)), Sense::hover());
        mark.on_hover_text("Changed by an administrator");
        x -= side + unit.px(18.0);
    }
    if !says.is_empty() {
        let place = pos2(x, middle - says_size.y / 2.0);
        ui.painter().galley(place, says_paper, tone);
    }
    // The keyboard goes from left to right.
    for (part, rect) in places.into_iter().rev() {
        ask = ask.or(part.show(ui, unit, rect, &title, !view.busy || writes(entry)));
    }
    follow_focus(ui, whole, state);
    (tall, ask)
}

/// Whether the row cannot be used until something else is so.
fn closed(known: &Known, entry: &Entry) -> bool {
    matches!(known.state(entry), Reads::Closed { .. })
}

/// Brings the row into view when the keyboard arrives in it.
fn follow_focus(ui: &Ui, row: Rect, state: &mut State) {
    let Some(focus) = ui.memory(|m| m.focused()) else {
        return;
    };
    if state.focus == Some(focus) {
        return;
    }
    let inside = ui
        .ctx()
        .read_response(focus)
        .is_some_and(|control| row.contains(control.rect.center()));
    if inside {
        ui.scroll_to_rect(row, None);
        state.focus = Some(focus);
    }
}

/// The words at the left of a row.
struct Words<'a> {
    title: &'a str,
    mark: Option<&'a str>,
    sentence: &'a str,
    more: &'a [&'a str],
    apart: Option<&'a str>,
    open: bool,
}

/// The same, with their places.
struct Paper {
    height: f32,
    lines: Vec<(Vec2, Arc<Galley>)>,
    mark: Option<(Vec2, String)>,
    more: Option<Rect>,
    open: bool,
}

impl Words<'_> {
    fn place(&self, ui: &Ui, unit: Unit, width: f32, ink: [Color32; 2]) -> Paper {
        let painter = ui.painter();
        let mut lines = Vec::new();
        let title = match self.apart {
            Some(group) => format!("{} · {group}", self.title),
            None => self.title.to_owned(),
        };
        let title = painter.layout(title, unit.medium(26.0), ink[0], width);
        let mark = self.mark.map(|mark| {
            let x = title.size().x + unit.px(14.0);
            (vec2(x, title.size().y / 2.0), mark.to_owned())
        });
        let mut y = title.size().y;
        lines.push((vec2(0.0, 0.0), title));
        y += unit.px(2.0);
        let mut more = None;
        let font = unit.font(24.0);
        if !self.sentence.is_empty() {
            let text = painter.layout(self.sentence.to_owned(), font.clone(), ink[1], width);
            let last = text.rows.last().map(|row| row.rect());
            let size = text.size();
            lines.push((vec2(0.0, y), text));
            if !self.more.is_empty() {
                let words = more_words(self.open);
                let long = controls::text_width(ui, words, unit.medium(24.0)) + unit.px(8.0);
                let last = last.unwrap_or(Rect::ZERO);
                let fits = last.max.x + unit.px(10.0) + long <= width;
                let at = if fits {
                    vec2(last.max.x + unit.px(6.0), y + last.min.y)
                } else {
                    vec2(0.0, y + size.y)
                };
                more = Some(Rect::from_min_size(at.to_pos2(), vec2(long, last.height())));
                if !fits {
                    y += last.height();
                }
            }
            y += size.y;
        }
        if self.open {
            for paragraph in self.more {
                y += unit.px(8.0);
                let text = painter.layout((*paragraph).to_owned(), font.clone(), ink[1], width);
                let tall = text.size().y;
                lines.push((vec2(0.0, y), text));
                y += tall;
            }
        }
        Paper {
            height: y,
            lines,
            mark,
            more,
            open: self.open,
        }
    }
}

fn more_words(open: bool) -> &'static str {
    if open {
        "Less"
    } else {
        "More"
    }
}

impl Paper {
    /// Paints the words at `at`. Returns whether "More" was pressed.
    fn paint(self, ui: &mut Ui, unit: Unit, at: Pos2, title: &str) -> bool {
        for (place, line) in self.lines {
            ui.painter().galley(at + place, line, theme::INK);
        }
        if let Some((place, mark)) = self.mark {
            controls::badge(ui, unit, at + place, &mark);
        }
        let Some(more) = self.more else {
            return false;
        };
        let rect = more.translate(at.to_vec2());
        let response = ui.interact(rect, ui.id().with(("more", title)), Sense::click());
        let words = more_words(self.open);
        let inner = rect.shrink2(vec2(unit.px(4.0), 0.0));
        let font = unit.medium(24.0);
        controls::line(ui, inner, Align::Min, words, font, theme::BLUE);
        ui.painter().hline(
            inner.x_range(),
            rect.max.y - unit.px(2.0),
            Stroke::new(unit.px(1.5).max(0.75), theme::BLUE),
        );
        controls::focus_mark(ui, unit, &response, rect, 6.0, theme::BLUE);
        let name = format!("{words} about {title}");
        controls::finish(response, true, || {
            WidgetInfo::labeled(WidgetType::Button, true, &name)
        })
        .clicked()
    }
}
