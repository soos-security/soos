//! The Profiles page: the enrolled people in a list, the details of one of them, and one pipe for
//! each face on this PC.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "GUI coordinate calculations on bounded f32 values, and ages in days"
)]

use std::cmp::Reverse;
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Galley, Pos2, Rect, Response,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, TextureId, Ui, UiBuilder, Vec2, WidgetInfo,
    WidgetType,
};
use soos_enrollment_cli::service::{EnrolledUserSummary, MODEL_ID_EMBEDDING};
use soos_inference_ort::{template_matches_model, EMBEDDING_DIMENSION};
use soos_scene::{tube, Tube};

use super::controls::{self, Kind, Tone};
use super::grid::Unit;
use super::icons::{self, Icon};
use super::live;
use super::shell::{self, Page};
use super::stage::Triangles;
use super::Ask;
use crate::local_time::Zone;
use crate::{motion, theme};

/// The sentence that takes the place of every promise when the profiles are those of a developer.
const DEVELOPER: &str = "These profiles are for development. They do not unlock this PC.";
/// What deleting a profile does to its file.
const ERASED: &str = "The file is overwritten, then removed. Some disks can keep a copy.";
/// Pipes shown at most.
const PIPES: usize = 5;
/// Space between a tile and its words, in design pixels.
const PAD: f32 = 34.0;
/// 1 January 2020. soos did not exist before: an older time was written by a clock that was wrong.
const FIRST_DAY: u64 = 1_577_836_800;

/// Everything the page shows.
pub struct View<'a> {
    /// The enrolled people; `None` when the list was not read.
    pub people: Option<&'a [EnrolledUserSummary]>,
    /// Profiles that are on this PC too, but could not be read: they count, without a row.
    pub unread: usize,
    /// The person whose details are shown.
    pub shown: Option<u32>,
    /// This process can read the templates: no administrator password, and "Test live" works.
    pub readable: bool,
    /// The profiles are in a developer store: they unlock nothing.
    pub developer: bool,
    /// An administrator prompt is open.
    pub busy: bool,
    /// The present time, in seconds since 1970.
    pub now: u64,
    /// The time zone of this PC.
    pub zone: &'a Zone,
}

/// What the page draws with, kept from one frame to the next.
#[derive(Default)]
pub struct State {
    mesh: soos_scene::Mesh,
    pipes: [Triangles; PIPES],
    /// The row that had the keyboard in the last frame.
    row: Option<u32>,
}

impl View<'_> {
    /// Days since `person` was enrolled, on the calendar of this PC. `None` when the time cannot be
    /// true: it has not come yet, or it is older than soos.
    fn days(&self, person: &EnrolledUserSummary) -> Option<i64> {
        let at = person.enrollment_timestamp;
        let day = |at| self.zone.date(at).number;
        (FIRST_DAY..=self.now)
            .contains(&at)
            .then(|| (day(self.now) - day(at)).max(0))
    }
}

/// Whether the profile was made with the model that this version uses: the rule of the comparison
/// on Live and of `soos-enroll`.
fn current(person: &EnrolledUserSummary) -> bool {
    template_matches_model(
        MODEL_ID_EMBEDDING,
        Some(EMBEDDING_DIMENSION),
        &person.model_id,
        person.embedding_dim,
    )
}

/// The model in words, with the first two parts of its version.
fn model(person: &EnrolledUserSummary) -> String {
    if !current(person) {
        return "Older model".to_owned();
    }
    let version: Vec<&str> = person.model_version.split('.').take(2).collect();
    format!("SFace {}", version.join("."))
}

fn status(person: &EnrolledUserSummary) -> (&'static str, Tone) {
    if current(person) {
        ("Ready", Tone::Good)
    } else {
        ("Enroll again", Tone::Watch)
    }
}

fn age(days: i64) -> String {
    match days {
        ..=0 => "Today".to_owned(),
        1 => "1 day ago".to_owned(),
        2..=13 => format!("{days} days ago"),
        14..=69 => format!("{} weeks ago", (days + 3) / 7),
        _ => format!("{} months ago", days * 10 / 304),
    }
}

/// Paints the page.
pub fn show(page: &mut Page<'_>, view: &View<'_>, state: &mut State) -> Option<Ask> {
    let tiles = page.grid.profiles();
    let warns = |person: &EnrolledUserSummary| status(person).1.warns();
    let people = view.people.unwrap_or_default();
    let failed = view.people.is_none() && view.readable;
    let any = failed || people.iter().any(warns);
    let in_list = page.tile_that(any, tiles.get(0), |ui, unit| {
        list(ui, unit, tiles.get(0), view, state)
    });
    let shown = people.iter().find(|p| view.shown == Some(p.uid));
    let warns = shown.is_some_and(warns);
    let in_details = page.tile_that(warns, tiles.get(1), |ui, unit| {
        details(ui, unit, tiles.get(1), view)
    });
    let faces_tile = tiles.all.get(2).copied().flatten();
    let in_faces =
        faces_tile.and_then(|tile| page.tile(tile, |ui, unit| faces(ui, unit, tile, view, state)));
    in_list.or(in_details).or(in_faces)
}

// ---------------------------------------------------------------------------------------------
// Words
// ---------------------------------------------------------------------------------------------

/// `text` in `width` points, on as many lines as it needs, `height` points each. With
/// [`Align::Center`] its place is the middle of its top.
fn words(
    ui: &Ui,
    text: &str,
    (font_id, height): (FontId, f32),
    color: Color32,
    width: f32,
    align: Align,
) -> Arc<Galley> {
    let format = TextFormat {
        font_id,
        color,
        line_height: Some(height),
        ..TextFormat::default()
    };
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap.max_width = width.max(1.0);
    job.halign = align;
    ui.painter().layout_job(job)
}

/// Paints lines made by [`words`] at `at`. egui leaves the letters at the top of a line that is
/// taller than they are; the design has them in its middle.
fn put(ui: &Ui, at: Pos2, lines: Arc<Galley>) {
    let letter = lines.rows.first().and_then(|row| row.glyphs.first());
    let above = letter.map_or(0.0, |letter| {
        (letter.line_height - letter.font_height) / 2.0
    });
    ui.painter()
        .galley(at + vec2(0.0, above), lines, theme::INK);
}

/// Gives `text`, which is painted in `rect`, to assistive tools.
fn spoken(ui: &Ui, rect: Rect, text: &str) -> Response {
    let response = ui.interact(rect, ui.id().with(("words", text)), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    response
}

/// Title and sentence at the top of a tile. Returns where they end.
fn heading(ui: &Ui, unit: Unit, at: Pos2, widths: [f32; 2], title: &str, text: &str) -> f32 {
    let line = Rect::from_min_size(at, vec2(widths[0], unit.line(42.0)));
    let font = unit.medium(34.0);
    controls::line(ui, line, Align::Min, title, font, theme::BLUE);
    let font = (unit.font(24.0), unit.line(32.0));
    let galley = words(ui, text, font, theme::INK_SECOND, widths[1], Align::Min);
    let below = Rect::from_min_size(line.left_bottom() + vec2(0.0, unit.px(4.0)), galley.size());
    put(ui, below.min, galley);
    spoken(ui, line.union(below), &format!("{title}. {text}"));
    below.max.y
}

/// A message in the middle of a tile, and its button. One without an icon is quieter.
fn message(
    ui: &mut Ui,
    unit: Unit,
    tile: Rect,
    icon: Option<&Icon>,
    [title, text]: [&str; 2],
    button: Option<(&str, bool, Ask)>,
) -> Option<Ask> {
    let width = (tile.width() - unit.px(120.0)).min(unit.line(860.0));
    let gap = unit.px(16.0);
    let title_font = if icon.is_some() {
        (unit.medium(34.0), unit.line(42.0))
    } else {
        (unit.medium(26.0), unit.line(34.0))
    };
    let text_font = (unit.font(24.0), unit.line(32.0));
    let icon_side = icon.map_or(0.0, |_| unit.line(76.0));
    let galleys = [
        (title, title_font, theme::BLUE),
        (text, text_font, theme::INK_SECOND),
    ]
    .into_iter()
    .filter(|(text, ..)| !text.is_empty())
    .map(|(text, font, color)| words(ui, text, font, color, width, Align::Center));
    let galleys: Vec<Arc<Galley>> = galleys.collect();
    let button_h = unit.px(controls::BUTTON_H);
    let all = icon.map_or(0.0, |_| icon_side + gap)
        + galleys.iter().map(|g| g.size().y + gap).sum::<f32>()
        - gap
        + button
            .as_ref()
            .map_or(0.0, |_| gap + unit.px(14.0) + button_h);
    let x = tile.center().x;
    let mut y = tile.center().y - all / 2.0;
    if let Some(icon) = icon {
        let square = Rect::from_center_size(pos2(x, y + icon_side / 2.0), Vec2::splat(icon_side));
        icons::paint(ui.painter(), square, icon, unit.line(4.75), theme::BLUE);
        y += icon_side + gap;
    }
    for galley in galleys {
        let height = galley.size().y;
        put(ui, pos2(x, y), galley);
        y += height + gap;
    }
    spoken(ui, tile, &format!("{title}. {text}"));
    let (text, enabled, ask) = button?;
    let size = vec2(controls::button_width(ui, unit, text), button_h);
    let center = pos2(x, y + unit.px(14.0) + button_h / 2.0);
    let rect = Rect::from_center_size(center, size);
    controls::button(ui, unit, rect, Kind::Primary, text, enabled, "message")
        .clicked()
        .then_some(ask)
}

/// Paints `buttons`, which are given from the last one on screen to the first: the keyboard goes
/// the other way.
fn buttons<'a>(
    ui: &mut Ui,
    unit: Unit,
    salt: &str,
    buttons: impl DoubleEndedIterator<Item = (Rect, Kind, &'a str, bool, Ask)>,
) -> Option<Ask> {
    let mut asked = None;
    for (rect, kind, text, enabled, ask) in buttons.rev() {
        if controls::button(ui, unit, rect, kind, text, enabled, salt).clicked() {
            asked = Some(ask);
        }
    }
    asked
}

/// The first letter of `name` in a disc of `size` points across.
fn initial(ui: &Ui, center: Pos2, size: f32, name: &str, font: FontId, colors: [Color32; 2]) {
    ui.painter().circle_filled(center, size / 2.0, colors[0]);
    let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    ui.painter()
        .text(center, Align2::CENTER_CENTER, letter, font, colors[1]);
}

/// The words of the button that reads the list, which is not known.
fn ask_for_list(view: &View<'_>) -> &'static str {
    if view.readable {
        "Refresh"
    } else {
        "Show profiles"
    }
}

// ---------------------------------------------------------------------------------------------
// List
// ---------------------------------------------------------------------------------------------

fn list(ui: &mut Ui, unit: Unit, tile: Rect, view: &View<'_>, state: &mut State) -> Option<Ask> {
    let Some(people) = view.people else {
        let said = if view.readable {
            ["The profiles could not be read", ""]
        } else {
            [
                "Profiles are protected",
                "They are kept in the system store. Your administrator password is needed to list \
                 them.",
            ]
        };
        let button = (ask_for_list(view), !view.busy, Ask::ListProfiles);
        return message(ui, unit, tile, Some(&icons::LOCK), said, Some(button));
    };
    let inner = tile.shrink(unit.px(PAD));
    let mut right = inner.max.x;
    let line: Vec<_> = [
        (Kind::Primary, "Enroll a face", true, Ask::Enroll(None)),
        (Kind::Plain, "Refresh", !view.busy, Ask::ListProfiles),
    ]
    .into_iter()
    // With nobody in the list the first one is in the middle of the tile.
    .skip(usize::from(people.is_empty()))
    .map(|(kind, text, enabled, ask)| {
        let left = right - controls::button_width(ui, unit, text);
        let bottom = inner.min.y + unit.px(controls::BUTTON_H);
        let rect = Rect::from_min_max(pos2(left, inner.min.y), pos2(right, bottom));
        right = left - unit.px(16.0);
        (rect, kind, text, enabled, ask)
    })
    .collect();
    let ask = buttons(ui, unit, "list", line.into_iter());
    if people.is_empty() {
        let text = if view.developer {
            DEVELOPER
        } else {
            "Enroll your face to unlock this PC without typing. It takes about twenty seconds, and \
             your password always keeps working."
        };
        let said = ["No one is enrolled yet", text];
        let button = ("Enroll a face", true, Ask::Enroll(None));
        return message(ui, unit, tile, Some(&icons::FACE), said, Some(button)).or(ask);
    }
    let text = if view.developer {
        DEVELOPER
    } else {
        "The people this PC recognizes."
    };
    let width = right - inner.min.x;
    let bottom = heading(ui, unit, inner.min, [width; 2], "Profiles", text);
    let place = inner.with_min_y(bottom + unit.px(28.0));
    table(ui, unit, place, view, people, state).or(ask)
}

/// The five columns of the row `row`.
fn columns(unit: Unit, row: Rect) -> [Rect; 5] {
    let gap = unit.px(20.0);
    let inner = row.shrink2(vec2(unit.px(27.0), 0.0));
    let share = (inner.width() - 4.0 * gap) / 5.6;
    let mut left = inner.min.x;
    [1.5, 0.6, 1.1, 1.3, 1.1].map(|width| {
        let column = Rect::from_x_y_ranges(left..=left + width * share, row.y_range());
        left = column.max.x + gap;
        column
    })
}

/// Width of the lines of the list, in points.
fn border(unit: Unit) -> f32 {
    unit.px(1.5).max(0.75)
}

/// The list itself. Its titles stay; its rows scroll when the tile is too low for them.
fn table(
    ui: &mut Ui,
    unit: Unit,
    place: Rect,
    view: &View<'_>,
    people: &[EnrolledUserSummary],
    state: &mut State,
) -> Option<Ask> {
    let round = unit.corner(14.0);
    let (head_h, row_h) = (unit.px(59.0), unit.px(112.0));
    // The border has a little room of its own: rounding alone never brings a scroll bar.
    let whole = head_h + row_h * people.len() as f32 + unit.px(1.0);
    let frame = place.with_max_y(place.max.y.min(place.min.y + whole));
    let head = frame.with_max_y(frame.min.y + head_h);
    let rows = frame.with_min_y(head.max.y);
    ui.painter()
        .rect_filled(frame, round, theme::PALE.gamma_multiply(0.5));
    let top = CornerRadius {
        sw: 0,
        se: 0,
        ..round
    };
    ui.painter().rect_filled(head, top, theme::BLUE);
    let titles = ["Account", "User ID", "Model", "Enrolled", "Status"];
    for (column, title) in columns(unit, head).into_iter().zip(titles) {
        let font = unit.medium(24.0);
        controls::line(ui, column, Align::Min, title, font, theme::WHITE);
    }

    let still = motion::prefs(ui.ctx()).reduced;
    let mut ask = None;
    let mut keyboard = None;
    ui.scope_builder(UiBuilder::new().max_rect(rows), |ui| {
        let area = ScrollArea::vertical()
            .id_salt("people")
            .auto_shrink(false)
            .animated(!still)
            // Clear of the round corners.
            .scroll_bar_rect(rows.shrink2(vec2(0.0, unit.px(14.0))));
        area.show(ui, |ui| {
            ui.set_clip_rect(rows.intersect(ui.clip_rect()));
            let size = vec2(ui.available_width(), row_h * people.len() as f32);
            let (all, _) = ui.allocate_exact_size(size, Sense::hover());
            for (index, person) in people.iter().enumerate() {
                let top = all.min.y + row_h * index as f32;
                let row = Rect::from_x_y_ranges(rows.x_range(), top..=top + row_h);
                let response =
                    ui.interact(row, ui.id().with(("person", person.uid)), Sense::click());
                if response.has_focus() {
                    keyboard = Some(person.uid);
                    if state.row != keyboard {
                        response.scroll_to_me(None);
                    }
                }
                let chosen = view.shown == Some(person.uid);
                let cut = ui.is_rect_visible(row)
                    && paint_row(ui, unit, row, view, person, (chosen, response.hovered()));
                let edge = row.shrink(unit.px(10.0));
                controls::focus_mark(ui, unit, &response, edge, 9.0, theme::BLUE);
                let response = controls::finish(response, true, || {
                    let facts = facts(view, person);
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, chosen, facts)
                });
                if response.clicked() {
                    ask = Some(Ask::ShowPerson(person.uid));
                }
                if cut {
                    response.on_hover_text(facts(view, person));
                }
            }
        });
    });
    state.row = keyboard;
    let edge = Stroke::new(border(unit), theme::BLUE.gamma_multiply(0.3));
    ui.painter()
        .rect_stroke(frame, round, edge, StrokeKind::Inside);
    ask
}

/// A row in one sentence.
fn facts(view: &View<'_>, person: &EnrolledUserSummary) -> String {
    format!(
        "{}, user {}, {}, enrolled {}, {}",
        person.username,
        person.uid,
        model(person),
        view.zone.date(person.enrollment_timestamp).minute(),
        status(person).0
    )
}

/// Paints one row. Returns whether a text had to be cut.
fn paint_row(
    ui: &Ui,
    unit: Unit,
    row: Rect,
    view: &View<'_>,
    person: &EnrolledUserSummary,
    (chosen, hovered): (bool, bool),
) -> bool {
    let painter = ui.painter();
    let seen = row.intersect(ui.clip_rect());
    // The last row that is seen follows the round corners of the list.
    let foot = if row.max.y + 1.0 >= ui.clip_rect().max.y {
        CornerRadius {
            nw: 0,
            ne: 0,
            ..unit.corner(14.0)
        }
    } else {
        CornerRadius::ZERO
    };
    if chosen {
        painter.rect_filled(seen, foot, theme::BLUE.gamma_multiply(0.122));
        let bar = seen.with_max_x(seen.min.x + unit.px(8.0));
        painter
            .with_clip_rect(bar)
            .rect_filled(seen, foot, theme::BLUE);
    } else if hovered {
        painter.rect_filled(seen, foot, theme::BLUE.gamma_multiply(0.06));
    }
    let line = border(unit);
    let color = theme::BLUE.gamma_multiply(0.18);
    painter.hline(
        row.x_range(),
        row.min.y + line / 2.0,
        Stroke::new(line, color),
    );

    let [account, uid, model_at, enrolled, state_at] = columns(unit, row);
    let disc = unit.px(64.0);
    let center = pos2(account.min.x + disc / 2.0, account.center().y);
    let colors = [theme::BLUE, theme::WHITE];
    initial(
        ui,
        center,
        disc,
        &person.username,
        unit.medium(27.0),
        colors,
    );
    let name = account.with_min_x(account.min.x + disc + unit.px(20.0));
    let date = view.zone.date(person.enrollment_timestamp).minute();
    let mut cut = false;
    for (cell, text, font) in [
        (name, person.username.clone(), unit.medium(25.0)),
        (uid, person.uid.to_string(), unit.font(25.0)),
        (model_at, model(person), unit.font(25.0)),
        (enrolled, date, unit.font(25.0)),
    ] {
        cut |= controls::text_width(ui, &text, font.clone()) > cell.width();
        controls::line(ui, cell, Align::Min, &text, font, theme::INK);
    }
    let (text, tone) = status(person);
    controls::tag(ui, unit, state_at.left_center(), tone, text);
    cut
}

// ---------------------------------------------------------------------------------------------
// Details
// ---------------------------------------------------------------------------------------------

fn details(ui: &mut Ui, unit: Unit, tile: Rect, view: &View<'_>) -> Option<Ask> {
    let people = view.people.unwrap_or_default();
    let Some(person) = people.iter().find(|p| view.shown == Some(p.uid)) else {
        let text = if people.is_empty() {
            "The details of a profile appear here."
        } else {
            "Pick someone in the list to see the details."
        };
        return message(ui, unit, tile, None, ["No profile selected", text], None);
    };
    let inner = tile.shrink(unit.px(PAD));
    let disc = unit.px(96.0);
    let center = inner.min + Vec2::splat(disc / 2.0);
    let name = &person.username;
    let colors = [theme::BLUE, theme::WHITE];
    initial(ui, center, disc, name, unit.medium(40.0), colors);
    let left = inner.min.x + disc + unit.px(20.0);
    let line = |from: f32, to: f32| {
        Rect::from_min_max(
            pos2(left, center.y + unit.line(from)),
            pos2(inner.max.x, center.y + unit.line(to)),
        )
    };
    let (above, below) = (line(-37.0, 5.0), line(5.0, 37.0));
    let font = unit.medium(34.0);
    controls::line(ui, above, Align::Min, name, font.clone(), theme::BLUE);
    let user = format!("User {}", person.uid);
    let second = theme::INK_SECOND;
    controls::line(ui, below, Align::Min, &user, unit.font(24.0), second);
    let said = spoken(ui, above.union(below), &format!("{name}. {user}"));
    if controls::text_width(ui, name, font) > above.width() {
        said.on_hover_text(name);
    }

    // From the bottom up: what deleting does, the buttons, and the facts in what is left.
    let font = (unit.font(24.0), unit.line(32.0));
    let erased = words(ui, ERASED, font, second, inner.width(), Align::Min);
    let under = inner.with_min_y(inner.max.y - erased.size().y);
    put(ui, under.min, erased);
    spoken(ui, under, ERASED);
    let above = inner.with_max_y(under.min.y - unit.px(12.0));
    let (ask, bottom) = actions(ui, unit, above, view, person);

    let date = view.zone.date(person.enrollment_timestamp);
    let (state, tone) = status(person);
    let exact = format!(
        "Model {}, version {}, dimension {}",
        person.model_id, person.model_version, person.embedding_dim
    );
    let rows = [
        ("Status", (state.to_owned(), Some(tone)), ""),
        ("Recognition model", (model(person), None), exact.as_str()),
        ("Enrolled", (date.day(), None), &date.minute()),
    ];
    let first = center.y + disc / 2.0 + unit.px(22.0);
    let height = ((bottom - first) / rows.len() as f32).min(unit.px(62.0));
    for (index, (label, (value, tone), note)) in rows.into_iter().enumerate() {
        let top = first + height * index as f32;
        let row = Rect::from_x_y_ranges(inner.x_range(), top..=top + height);
        live::row(ui, unit, row, label, (&value, tone), note);
        if index > 0 {
            shell::hairline(ui, unit, row.left_top(), row.max.x);
        }
    }
    ask
}

/// The buttons at the bottom of `place`: what was asked, and where they begin.
fn actions(
    ui: &mut Ui,
    unit: Unit,
    place: Rect,
    view: &View<'_>,
    person: &EnrolledUserSummary,
) -> (Option<Ask>, f32) {
    let (ready, height) = (current(person), unit.px(controls::BUTTON_H));
    let line = |bottom: f32| place.with_max_y(bottom).with_min_y(bottom - height);
    let gap = unit.px(14.0);
    let low = line(place.max.y);
    let half = (low.width() - gap) / 2.0;
    let left = low.with_max_x(low.min.x + half);
    let right = low.with_min_x(low.max.x - half);
    let whole = line(low.min.y - gap);
    let again = Ask::Enroll(Some(person.username.clone()));
    let test = Ask::TestLive(person.uid);
    let delete = Ask::DeleteQuestion(person.uid);
    let mut all = vec![(right, Kind::Danger, "Delete", !view.busy, delete)];
    let first = if ready { Kind::Plain } else { Kind::Primary };
    match (view.readable, ready) {
        // Without the template there is nothing to compare with.
        (false, _) => all.push((left, first, "Enroll again", true, again)),
        (true, true) => {
            all.push((left, Kind::Plain, "Enroll again", true, again));
            all.push((whole, Kind::Primary, "Test live", true, test));
        }
        (true, false) => {
            all.push((left, Kind::Plain, "Test live", false, test));
            all.push((whole, Kind::Primary, "Enroll again", true, again));
        }
    }
    let top = if view.readable { whole } else { low }.min.y;
    (buttons(ui, unit, "details", all.into_iter()), top)
}

// ---------------------------------------------------------------------------------------------
// Faces on this PC
// ---------------------------------------------------------------------------------------------

fn faces(ui: &mut Ui, unit: Unit, tile: Rect, view: &View<'_>, state: &mut State) -> Option<Ask> {
    let people = view.people.unwrap_or_default();
    let title = match (view.people, people.len() + view.unread) {
        (None, _) => "Faces on this PC".to_owned(),
        (_, 0) => "No face on this PC".to_owned(),
        (_, 1) => "1 face on this PC".to_owned(),
        (_, count) => format!("{count} faces on this PC"),
    };
    let text = if people.len() > 1 {
        "The newest stands tallest."
    } else {
        "A numeric description, never a picture."
    };
    let head = tile.shrink2(vec2(unit.px(PAD), unit.px(28.0)));
    let mark = controls::tag_width(ui, unit, "Encrypted");
    let at = pos2(head.max.x - mark, head.min.y + unit.line(16.0));
    controls::tag(ui, unit, at, Tone::Good, "Encrypted");
    let place = Rect::from_center_size(at + vec2(mark / 2.0, 0.0), vec2(mark, unit.line(32.0)));
    spoken(ui, place, "Encrypted");
    let widths = [head.width() - mark - unit.px(16.0), head.width()];
    let bottom = heading(ui, unit, head.min, widths, &title, text);

    let room = tile.shrink(unit.px(15.4));
    let room = room.with_min_y(bottom + unit.px(20.0));
    let free = if people.is_empty() {
        room
    } else {
        room.with_min_x(room.max.x - unit.px(118.0))
    };
    // A time that cannot be true does not make a profile the newest one.
    let mut newest: Vec<_> = people.iter().map(|p| (view.days(p), p)).collect();
    newest.sort_by_key(|(days, p)| (days.is_none(), Reverse(p.enrollment_timestamp)));
    let gap = unit.px(10.0);
    let count = newest.len().min(PIPES) as f32;
    let width = (free.min.x - room.min.x) / count.max(1.0) - gap;
    let mut ask = None;
    let State { mesh, pipes, .. } = state;
    for (index, ((days, person), drawn)) in newest.iter().zip(pipes).enumerate() {
        let left = room.min.x + (width + gap) * index as f32;
        let place = Rect::from_x_y_ranges(left..=left + width, room.y_range());
        if pipe(ui, unit, place, view, (person, *days), (&mut *mesh, drawn)) {
            ask = Some(Ask::ShowPerson(person.uid));
        }
    }
    ask.or(free_place(ui, unit, free, view))
}

/// The pipe of one person, in the room `place`. Returns whether it was clicked.
fn pipe(
    ui: &mut Ui,
    unit: Unit,
    place: Rect,
    view: &View<'_>,
    (person, days): (&EnrolledUserSummary, Option<i64>),
    (mesh, drawn): (&mut soos_scene::Mesh, &mut Triangles),
) -> bool {
    /// Letters of a pipe that is not chosen.
    const LETTERS: Color32 = Color32::from_rgb(0x23, 0x32, 0x4D);
    let ctx = ui.ctx().clone();
    let id = ui.id().with(("pipe", person.uid));
    let chosen = view.shown == Some(person.uid);
    let ease = |what: &str, target: f32, seconds: f32| {
        motion::tween_value(&ctx, id.with(what), target, seconds, theme::EASE_STANDARD)
    };
    let share = days.map_or(0.58, |days| 0.58 + 0.42 * (-days as f32 / 150.0).exp());
    let height = place.height() * ease("height", share, 0.5);
    let on = ease("chosen", f32::from(chosen), 0.28);
    let rect = place.with_min_y(place.max.y - height);
    let response = ui.interact(rect, id, Sense::click());

    let ready = current(person);
    mesh.clear();
    tube(
        mesh,
        &Tube {
            left: rect.min.x,
            right: rect.max.x,
            top: rect.min.y,
            bottom: rect.max.y,
            scale: unit.u,
            chosen: on,
            old: !ready,
        },
        1.0 / ctx.pixels_per_point(),
    );
    drawn.set(mesh, Pos2::ZERO, TextureId::default());
    drawn.paint(ui.painter());
    if response.hovered() {
        let shape = Shape::convex_polygon(
            arch(unit, rect),
            Color32::from_white_alpha(46),
            Stroke::NONE,
        );
        ui.painter().add(shape);
    }

    let date = view.zone.date(person.enrollment_timestamp);
    // "Today" is true on the calendar of this PC only. When that is not known, the date is said.
    let known = date.local && view.zone.date(view.now).local;
    let when = days.filter(|_| known).map_or_else(|| date.day(), age);
    let said = if ready { &when } else { "Enroll again" };
    let ink = motion::mix_color(LETTERS, theme::WHITE, on);
    let inner = rect.shrink2(vec2(unit.px(8.0), 0.0));
    // No word is broken: in the thinnest pipe the longest one goes nearer to the edges.
    let longest = said
        .split(' ')
        .map(|word| controls::text_width(ui, word, unit.font(24.0)))
        .fold(inner.width(), f32::max);
    let font = (unit.font(24.0), unit.line(30.0));
    let under = words(ui, said, font, ink, longest, Align::Center);
    let under_h = under.size().y + unit.px(4.0);
    let name_h = unit.line(32.0);
    let disc = unit.px(64.0);
    // In a low pipe the initial leaves first, then the age. The name of the control has them all.
    let mut foot = rect.max.y - unit.px(24.0);
    let top = rect.min.y + unit.px(26.0);
    if foot - under_h - name_h >= top + disc {
        let center = pos2(rect.center().x, top + disc / 2.0);
        let colors = [
            motion::mix_color(theme::BLUE, theme::WHITE, on),
            motion::mix_color(theme::WHITE, theme::BLUE, on),
        ];
        initial(
            ui,
            center,
            disc,
            &person.username,
            unit.medium(27.0),
            colors,
        );
    }
    if foot - under_h - name_h >= rect.min.y + unit.px(20.0) {
        let at = pos2(rect.center().x, foot - under.size().y);
        put(ui, at, under);
        foot -= under_h;
    }
    let name = Rect::from_x_y_ranges(inner.x_range(), foot - name_h..=foot);
    let font = unit.medium(27.0);
    controls::line(ui, name, Align::Center, &person.username, font, ink);

    controls::focus_mark(ui, unit, &response, rect, 9.0, theme::BLUE);
    let exact = format!(
        "{}, enrolled: {when}. {}",
        person.username,
        status(person).0
    );
    controls::finish(response, true, || {
        WidgetInfo::selected(WidgetType::SelectableLabel, true, chosen, &exact)
    })
    .on_hover_text(&exact)
    .clicked()
}

/// The outline of a pipe: round at the top, almost straight at the foot.
fn arch(unit: Unit, rect: Rect) -> Vec<Pos2> {
    let round = (rect.size() / 2.0).min(Vec2::splat(unit.px(110.0)));
    let foot = (rect.size() / 2.0).min(Vec2::splat(unit.px(9.0)));
    let corner = |at: Pos2, radius: Vec2, quarter: u8| {
        (0..=12_u8).map(move |step| {
            let (sin, cos) = ((f32::from(quarter) + f32::from(step) / 12.0) * FRAC_PI_2).sin_cos();
            at + vec2(cos * radius.x, sin * radius.y)
        })
    };
    let mut points: Vec<Pos2> = corner(rect.right_bottom() - foot, foot, 0)
        .chain(corner(rect.left_bottom() + vec2(foot.x, -foot.y), foot, 1))
        .chain(corner(rect.left_top() + round, round, 2))
        .chain(corner(rect.right_top() + vec2(-round.x, round.y), round, 3))
        .collect();
    points.dedup_by(|a, b| a.distance(*b) < 0.01);
    points
}

/// Where the next pipe will stand: a plus to enroll, a lock while the list is not known.
fn free_place(ui: &mut Ui, unit: Unit, rect: Rect, view: &View<'_>) -> Option<Ask> {
    let (icon, name, ask, enabled) = if view.people.is_some() {
        (&icons::PLUS, "Enroll a face", Ask::Enroll(None), true)
    } else {
        let name = ask_for_list(view);
        (&icons::LOCK, name, Ask::ListProfiles, !view.busy)
    };
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.id().with(("free", name)), sense);
    let line = unit.px(2.0).max(0.75);
    let outline = arch(unit, rect.shrink(line / 2.0));
    if enabled && response.hovered() {
        let light = theme::BLUE.gamma_multiply(0.08);
        let shape = Shape::convex_polygon(outline.clone(), light, Stroke::NONE);
        ui.painter().add(shape);
    }
    let edge = Stroke::new(line, theme::BLUE.gamma_multiply(0.35));
    ui.painter().add(Shape::closed_line(outline, edge));
    let square = Rect::from_center_size(rect.center(), Vec2::splat(unit.line(44.0)));
    icons::paint(ui.painter(), square, icon, unit.line(3.7), theme::BLUE);
    controls::focus_mark(ui, unit, &response, rect, 9.0, theme::BLUE);
    controls::finish(response, enabled, || {
        WidgetInfo::labeled(WidgetType::Button, enabled, name)
    })
    .on_hover_text(name)
    .clicked()
    .then_some(ask)
}
