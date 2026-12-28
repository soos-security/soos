//! The Settings page: the eleven sections in a list, and the rows of one of them or those that a
//! search found. Every state is one that was read; the page changes nothing itself.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    clippy::cast_precision_loss,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use eframe::egui::epaint::RectShape;
use eframe::egui::{
    pos2, vec2, Align, Context, EventFilter, Id, Key, Rect, Response, ScrollArea, Sense, Shape,
    Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, WidgetType,
};
use soos_settings::{search, Entry, Known, Section, SECTIONS};

use super::controls::{self, Kind, Tone};
use super::glass::Glass;
use super::grid::Unit;
use super::icons::{self, Icon};
use super::shell::{self, Page, Service};
use super::Ask;
use crate::daemon_control::DaemonState;
use crate::draft::Draft;
use crate::local_time::Zone;
use crate::own_settings::Waiting;
use crate::preferences::Preferences;
use crate::proximity_status::StatusRow;
use crate::settings_state::{on_page, Reading};
use crate::{motion, theme};

mod row;

use row::{lines, row, shown};
pub(super) use row::{note_ink, warns};

/// Where the documentation is.
pub const DOCUMENTATION: &str = "https://github.com/soos-security/soos/tree/main/Docs";
/// The icons of the sections, in their order.
const ICONS: [&Icon; 11] = [
    &icons::FACE,
    &icons::LOCK,
    &icons::PHONE,
    &icons::BELL,
    &icons::KEY,
    &icons::SHIELD,
    &icons::CAMERA,
    &icons::SCREEN,
    &icons::LOOK,
    &icons::SLIDERS,
    &icons::INFO,
];

/// Space round a tile's content, in design pixels.
const PAD: f32 = 34.0;
/// Space over and under the buttons of Save, in design pixels.
const BAR_PAD: f32 = 20.0;
/// Space round the list of sections, in design pixels.
const LIST_PAD: f32 = 22.0;
/// The curve of what arrives and of the marker.
const CURVE: [f32; 4] = [0.22, 1.0, 0.36, 1.0];
/// How long the marker slides, a section leaves, waits and arrives, in seconds.
const MARKER_S: f32 = 0.36;
const LEAVES_S: f32 = 0.17;
const WAITS_S: f32 = 0.06;
const ARRIVES_S: f32 = 0.38;
const APART_S: f32 = 0.038;

/// Everything the page shows.
pub struct View<'a> {
    /// What was read; `None` before the first reading.
    pub reading: Option<&'a Reading>,
    /// The same as if the draft were saved.
    pub planned: Option<&'a Reading>,
    /// The settings of the PC that wait for Save.
    pub draft: &'a Draft,
    /// The service.
    pub service: Service,
    /// A change is running: no other one can start.
    pub busy: bool,
    /// The settings of the person that are on their way to their file.
    pub own: &'a Waiting,
    /// The choices of the person for this app.
    pub preferences: Preferences,
    /// The command line or the environment decides whether things move.
    pub motion_forced: bool,
    /// Nothing moves, by choice or by the system: the start-up has nothing to play.
    pub motion_reduced: bool,
    /// What would end the start-up at once.
    pub warned: Option<&'static str>,
    /// The models were checked when the app started.
    pub models_verified: bool,
    /// What the service says of the nearby phone, while it follows one.
    pub nearby: Option<StatusRow>,
    /// The time zone of this PC.
    pub zone: &'a Zone,
}

impl View<'_> {
    /// What the row `entry` is drawn from. A row of the administrator shows the draft, and says that it
    /// is not saved; the other rows and the list show what is so now.
    fn reading_of(&self, entry: &Entry) -> Option<&Reading> {
        match entry.kind {
            soos_settings::Kind::Administrator => self.planned.or(self.reading),
            _ => self.reading,
        }
    }

    fn known(&self, entry: &Entry) -> &Known {
        self.reading_of(entry)
            .map_or(&EMPTY, |reading| &reading.known)
    }
}

/// Before the first reading.
static EMPTY: Known = Known {
    values: std::collections::BTreeMap::new(),
    facts: std::collections::BTreeMap::new(),
};

/// What the page draws with, kept from one frame to the next.
#[derive(Default)]
pub struct State {
    /// The section shown.
    section: usize,
    /// The section that leaves, and when the change began.
    leaves: Option<(usize, f64)>,
    /// What is looked for.
    text: String,
    /// The rows whose longer text is open.
    open: Vec<&'static str>,
    /// The row to bring into view.
    goes_to: Option<&'static str>,
    /// The control that had the keyboard in the last frame.
    focus: Option<Id>,
}

impl State {
    /// Shows the section with this title.
    pub fn open_section(&mut self, title: &str) {
        self.text.clear();
        self.leaves = None;
        if let Some(index) = SECTIONS.iter().position(|section| section.title == title) {
            self.section = index;
        }
    }

    fn change(&mut self, to: usize, now: f64) {
        self.text.clear();
        if to != self.section {
            self.leaves = Some((self.section, now));
            self.section = to;
        }
    }
}

/// What the tile of the rows is drawn with.
#[derive(Clone, Copy)]
struct Sheet<'a> {
    unit: Unit,
    tile: Rect,
    glass: Glass,
    view: &'a View<'a>,
}

/// Paints the page.
pub fn show(page: &mut Page<'_>, view: &View<'_>, state: &mut State) -> Option<Ask> {
    let tiles = page.grid.settings();
    let known = view.reading.map_or(&EMPTY, |reading| &reading.known);
    let stopped = service_state(view).1.warns();
    let in_list = page.tile_that(stopped, tiles.get(0), |ui, unit| {
        list(ui, unit, tiles.get(0), view, known, state)
    });
    let glass = page.glass();
    let warned = page.arrives()
        && if state.text.trim().is_empty() {
            let mut groups = SECTIONS.get(state.section).into_iter();
            groups.any(|section| section.groups.iter().any(|g| warned(view, g.rows)))
        } else {
            let found = search(state.text.trim()).into_iter();
            let mut found = found.flat_map(|(_, found)| found);
            found.any(|found| warned(view, std::slice::from_ref(found.entry)))
        };
    let in_page = page.tile_that(warned, tiles.get(1), |ui, unit| {
        let whole = tiles.get(1);
        let mut sheet = Sheet {
            unit,
            tile: whole,
            glass,
            view,
        };
        let mut on_bar = None;
        if !view.draft.is_empty() {
            let top = whole.max.y - unit.px(controls::BUTTON_H + 2.0 * BAR_PAD);
            on_bar = save_bar(ui, unit, whole.with_min_y(top), view);
            sheet.tile.max.y = top;
        }
        let in_rows = if state.text.trim().is_empty() {
            sections(ui, sheet, state)
        } else {
            results(ui, sheet, state)
        };
        on_bar.or(in_rows)
    });
    in_list.or(in_page)
}

/// Whether the page shows one of `rows` with a warning.
fn warned(view: &View<'_>, rows: &'static [Entry]) -> bool {
    let mut rows = rows.iter().filter(|row| on_page(view.known(row), row));
    rows.any(|row| warns(&shown(view, row).says, view.known(row), row))
}

/// The text that the person types in a row, until [`take_text`] gives it to the app.
#[derive(Debug, Clone)]
struct Typed {
    name: &'static str,
    text: String,
    field: Id,
}

fn typed_id() -> Id {
    Id::new("text typed in a setting")
}

/// The text that was typed in a row, once, when its field was left, or `now`. It does not wait for the
/// page to be drawn: a click can lead anywhere.
pub fn take_text(ctx: &Context, now: bool) -> Option<(&'static str, String)> {
    let typed: Typed = ctx.data(|data| data.get_temp(typed_id()))?;
    if !now && ctx.memory(|memory| memory.has_focus(typed.field)) {
        return None;
    }
    ctx.data_mut(|data| data.remove::<Typed>(typed_id()));
    Some((typed.name, typed.text))
}

/// What waits for Save, at the bottom of the page: nothing here is written before the question.
fn save_bar(ui: &mut Ui, unit: Unit, rect: Rect, view: &View<'_>) -> Option<Ask> {
    let inner = rect.shrink2(vec2(unit.px(PAD), unit.px(BAR_PAD)));
    shell::hairline(ui, unit, pos2(inner.min.x, rect.min.y), inner.max.x);
    let known = view.reading.map_or(&EMPTY, |reading| &reading.known);
    let words = match view.draft.changes(known).len() {
        1 => "1 change is not saved".to_owned(),
        many => format!("{many} changes are not saved"),
    };
    let mut right = inner.max.x;
    let mut asked = None;
    for (kind, text, ask) in [
        (Kind::Primary, "Save", Ask::SaveDraft),
        (Kind::Plain, "Discard", Ask::DiscardDraft),
    ] {
        let width = controls::button_width(ui, unit, text);
        let place = Rect::from_min_max(pos2(right - width, inner.min.y), pos2(right, inner.max.y));
        let button = controls::button(
            ui,
            unit,
            place,
            kind,
            text,
            !view.busy,
            "settings of the PC",
        );
        if button.clicked() {
            asked = Some(ask);
        }
        right -= width + unit.px(18.0);
    }
    let line = inner.with_max_x(right);
    let font = unit.medium(26.0);
    controls::line(ui, line, Align::Min, &words, font, theme::INK);
    controls::told(ui, line, &words);
    asked
}

// ---------------------------------------------------------------------------------------------
// List
// ---------------------------------------------------------------------------------------------

fn list(
    ui: &mut Ui,
    unit: Unit,
    tile: Rect,
    view: &View<'_>,
    known: &Known,
    state: &mut State,
) -> Option<Ask> {
    let inner = tile.shrink(unit.px(LIST_PAD));
    find(
        ui,
        unit,
        inner.with_max_y(inner.min.y + unit.px(64.0)),
        state,
    );
    let foot = inner.with_min_y(inner.max.y - unit.px(controls::BUTTON_H + 18.0));
    let ask = service(ui, unit, foot, view);

    let top = inner.min.y + unit.px(78.0);
    let room = Rect::from_min_max(pos2(inner.min.x, top), pos2(inner.max.x, foot.min.y));
    let gap = unit.px(4.0);
    // The rows follow the letters, then the room that is left.
    let height = unit
        .px(78.0)
        .min(room.height() / SECTIONS.len() as f32 - gap)
        .max(unit.line(40.0));
    ui.scope_builder(UiBuilder::new().max_rect(room), |ui| {
        let area = ScrollArea::vertical()
            .id_salt("sections")
            .auto_shrink(false);
        area.show(ui, |ui| {
            let all = vec2(room.width(), (height + gap) * SECTIONS.len() as f32 - gap);
            let (all, _) = ui.allocate_exact_size(all, Sense::hover());
            let place = |at: f32| {
                let min = pos2(all.min.x, all.min.y + (height + gap) * at);
                Rect::from_min_size(min, vec2(all.width(), height))
            };
            let marker = motion::tween_value(
                ui.ctx(),
                ui.id().with("marker"),
                state.section as f32,
                MARKER_S,
                CURVE,
            );
            let searches = !state.text.trim().is_empty();
            if !searches {
                ui.painter()
                    .rect_filled(place(marker), unit.radius(), theme::BLUE);
            }
            let mut to = None;
            for (index, (section, icon)) in SECTIONS.iter().zip(ICONS).enumerate() {
                let chosen = index == state.section && !searches;
                // The marker colours what it covers.
                let covered = if searches {
                    0.0
                } else {
                    (1.0 - (marker - index as f32).abs()).clamp(0.0, 1.0)
                };
                let response = item(
                    ui,
                    unit,
                    place(index as f32),
                    (section, icon, known.section_state(section)),
                    chosen,
                    covered,
                );
                if response.clicked() {
                    to = Some(index);
                }
                to = arrows(ui, &response, index).or(to);
            }
            if let Some((to, section)) = to.and_then(|to| Some((to, SECTIONS.get(to)?))) {
                // Now that every section has been drawn: only the chosen one keeps the keyboard.
                ui.memory_mut(|m| m.request_focus(item_id(ui, section)));
                state.change(to, ui.input(|i| i.time));
            }
        });
    });
    ask
}

/// The search field.
fn find(ui: &mut Ui, unit: Unit, rect: Rect, state: &mut State) {
    let words = Rect::from_min_max(
        pos2(rect.min.x + unit.px(62.0), rect.min.y),
        pos2(rect.max.x - unit.px(22.0), rect.max.y),
    );
    let name = "Find a setting";
    let text = &mut state.text;
    let response = controls::field_with_room(ui, unit, rect, words, text, name, true, name);
    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
        state.text.clear();
    }
    let icon = Rect::from_center_size(
        pos2(rect.min.x + unit.px(36.0), rect.center().y),
        vec2(unit.line(30.0), unit.line(30.0)),
    );
    let width = unit.line(2.4);
    icons::paint(ui.painter(), icon, &icons::SEARCH, width, theme::BLUE);
}

/// One section in the list.
fn item(
    ui: &Ui,
    unit: Unit,
    rect: Rect,
    (section, icon, word): (&Section, &Icon, Option<&str>),
    chosen: bool,
    covered: f32,
) -> Response {
    // Tab reaches the chosen one only: the arrows go through the others.
    let sense = if chosen { Sense::click() } else { Sense::CLICK };
    let response = ui.interact(rect, item_id(ui, section), sense);
    if response.hovered() && !chosen {
        ui.painter()
            .rect_filled(rect, unit.radius(), controls::HOVER);
    }
    let inner = rect.shrink2(vec2(unit.px(20.0), 0.0));
    let side = unit.line(30.0);
    let square = Rect::from_center_size(
        pos2(inner.min.x + side / 2.0, rect.center().y),
        vec2(side, side),
    );
    let color = motion::mix_color(theme::BLUE, theme::WHITE, covered);
    icons::paint(ui.painter(), square, icon, unit.line(2.4), color);
    let state_width = word.map_or(0.0, |word| {
        controls::text_width(ui, word, unit.font(24.0)) + unit.px(14.0)
    });
    if let Some(word) = word {
        let color = motion::mix_color(theme::INK_SECOND, theme::WHITE, covered);
        controls::line(ui, inner, Align::Max, word, unit.font(24.0), color);
    }
    let words = Rect::from_min_max(
        pos2(square.max.x + unit.px(20.0), rect.min.y),
        pos2(inner.max.x - state_width, rect.max.y),
    );
    let color = motion::mix_color(theme::INK, theme::WHITE, covered);
    let font = unit.medium(27.0);
    controls::line(ui, words, Align::Min, section.title, font, color);
    controls::focus_mark(ui, unit, &response, rect, 12.5, theme::BLUE);
    let said = word.map_or_else(
        || section.title.to_owned(),
        |word| format!("{}: {word}", section.title),
    );
    controls::finish(response, true, || {
        WidgetInfo::selected(WidgetType::SelectableLabel, true, chosen, &said)
    })
}

fn item_id(ui: &Ui, section: &Section) -> Id {
    ui.id().with(("section", section.title))
}

/// The arrows go from the section that has the keyboard to the next one, which opens.
fn arrows(ui: &Ui, response: &Response, index: usize) -> Option<usize> {
    if !response.has_focus() {
        return None;
    }
    let filter = EventFilter {
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
    let pressed = |key| ui.input(|i| i.key_pressed(key));
    let to = if pressed(Key::ArrowDown) {
        index.checked_add(1)?
    } else if pressed(Key::ArrowUp) {
        index.checked_sub(1)?
    } else {
        return None;
    };
    (to < SECTIONS.len()).then_some(to)
}

fn service_state(view: &View<'_>) -> (&'static str, Tone) {
    match view.service.state {
        DaemonState::Active => ("Service active", Tone::Good),
        DaemonState::Inactive if view.service.paused_here => ("Service paused", Tone::Watch),
        DaemonState::Inactive => ("Service not running", Tone::Watch),
        DaemonState::Unknown => ("Service not known yet", Tone::Quiet),
    }
}

/// The state of the service, and the button that changes it.
fn service(ui: &mut Ui, unit: Unit, rect: Rect, view: &View<'_>) -> Option<Ask> {
    shell::hairline(ui, unit, rect.left_top(), rect.max.x);
    let (text, tone) = service_state(view);
    let middle = rect.max.y - unit.px(controls::BUTTON_H / 2.0);
    let left = rect.min.x + unit.px(12.0);
    controls::tag(ui, unit, pos2(left, middle), tone, text);
    let (button, ask) = match view.service.state {
        DaemonState::Active => ("Pause", Ask::Pause),
        DaemonState::Inactive => ("Resume", Ask::Resume),
        DaemonState::Unknown => return None,
    };
    let width = controls::button_width(ui, unit, button);
    let right = rect.max.x - unit.px(12.0);
    let place = Rect::from_min_max(
        pos2(right - width, rect.max.y - unit.px(controls::BUTTON_H)),
        pos2(right, rect.max.y),
    );
    let free = !view.service.busy && !view.busy;
    controls::button(ui, unit, place, Kind::Plain, button, free, "service")
        .clicked()
        .then_some(ask)
}

// ---------------------------------------------------------------------------------------------
// Sections
// ---------------------------------------------------------------------------------------------

/// How much of a block is there, and how far it is from its place, in design pixels.
#[derive(Clone, Copy)]
struct Move {
    opacity: f32,
    away: f32,
}

const STILL: Move = Move {
    opacity: 1.0,
    away: 0.0,
};

/// The section shown, and for a moment the one that it replaces.
fn sections(ui: &mut Ui, sheet: Sheet<'_>, state: &mut State) -> Option<Ask> {
    let now = ui.input(|i| i.time);
    let shown = state.section;
    let change = state
        .leaves
        .map(|(from, at)| (from, seconds(now - at)))
        .filter(|_| !motion::prefs(ui.ctx()).reduced);
    let section = SECTIONS.get(shown)?;
    let blocks = section.groups.len();
    let whole = WAITS_S + ARRIVES_S + APART_S * blocks as f32;
    let Some((from, at)) = change.filter(|(_, at)| *at < whole) else {
        state.leaves = None;
        return one_section(ui, sheet, state, shown, &|_| STILL);
    };
    ui.ctx().request_repaint();
    let way = if shown > from { 1.0 } else { -1.0 };
    // A group that holds a warning is there at once, with nothing over it.
    let groups = section.groups.iter();
    let warned: Vec<bool> = groups.map(|group| warned(sheet.view, group.rows)).collect();
    if at < LEAVES_S && !warned.contains(&true) {
        let t = at / LEAVES_S;
        let leaving = Move {
            opacity: 1.0 - t,
            away: -18.0 * way * t,
        };
        ui.add_enabled_ui(false, |ui| {
            ui.style_mut().visuals.disabled_alpha = 1.0;
            one_section(ui, sheet, state, from, &|_| leaving);
        });
    }
    let arrives = |block: usize| {
        // The first block is the title of the section.
        let group = block.checked_sub(1).and_then(|group| warned.get(group));
        if group == Some(&true) {
            return STILL;
        }
        let since = at - WAITS_S - APART_S * block as f32;
        let t = motion::cubic_bezier(CURVE, (since / ARRIVES_S).clamp(0.0, 1.0));
        Move {
            opacity: t,
            away: 26.0 * way * (1.0 - t),
        }
    };
    one_section(ui, sheet, state, shown, &arrives)
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "seconds since a change, exact enough in f32"
)]
fn seconds(since: f64) -> f32 {
    since.max(0.0) as f32
}

fn one_section(
    ui: &mut Ui,
    sheet: Sheet<'_>,
    state: &mut State,
    index: usize,
    at: &dyn Fn(usize) -> Move,
) -> Option<Ask> {
    let section = SECTIONS.get(index)?;
    let groups: Vec<Block<'_>> = section
        .groups
        .iter()
        .map(|group| Block {
            title: group.title,
            rows: group.rows.iter().map(|row| (row, None)).collect(),
        })
        .collect();
    let title = (section.title, section.sentence.to_owned());
    blocks(ui, sheet, title, &groups, state, at)
}

/// What a search found.
fn results(ui: &mut Ui, sheet: Sheet<'_>, state: &mut State) -> Option<Ask> {
    let Sheet {
        unit, tile, view, ..
    } = sheet;
    state.leaves = None;
    let text = state.text.trim().to_owned();
    let groups: Vec<Block<'_>> = search(&text)
        .into_iter()
        .map(|(section, found)| Block {
            title: section.title,
            rows: found
                .into_iter()
                .filter(|found| on_page(view.known(found.entry), found.entry))
                .map(|found| (found.entry, Some((section.title, found.apart))))
                .collect(),
        })
        .filter(|group| !group.rows.is_empty())
        .collect();
    let title = ("Results", format!("For “{text}”"));
    let ask = blocks(ui, sheet, title, &groups, state, &|_| STILL);
    if groups.is_empty() {
        let line = Rect::from_center_size(tile.center(), vec2(tile.width(), unit.line(40.0)));
        let text = "No setting has this name. Try a shorter word.";
        controls::line(
            ui,
            line,
            Align::Center,
            text,
            unit.medium(26.0),
            theme::INK_SECOND,
        );
        controls::told(ui, line, text);
    }
    ask
}

/// The section of a row that a search found, and its group when another row has the same title.
type Place = (&'static str, Option<&'static str>);

/// Rows drawn together. A row that a search found says the section that it opens, and its group
/// when its title is not alone.
struct Block<'a> {
    title: &'a str,
    rows: Vec<(&'static Entry, Option<Place>)>,
}

fn blocks(
    ui: &mut Ui,
    sheet: Sheet<'_>,
    (title, sentence): (&str, String),
    groups: &[Block<'_>],
    state: &mut State,
    at: &dyn Fn(usize) -> Move,
) -> Option<Ask> {
    let Sheet {
        unit, tile, view, ..
    } = sheet;
    let inner = tile.shrink(unit.px(PAD));
    let head = at(0);
    let shift = vec2(0.0, unit.px(head.away));
    let bottom = motion::with_opacity(ui, head.opacity, |ui| {
        let line = Rect::from_min_size(inner.min + shift, vec2(inner.width(), unit.line(42.0)));
        controls::line(ui, line, Align::Min, title, unit.medium(34.0), theme::BLUE);
        let below = line.left_bottom() + vec2(0.0, unit.px(2.0));
        let font = unit.font(24.0);
        let tall =
            controls::paragraph(ui, below, inner.width(), &sentence, font, theme::INK_SECOND);
        controls::told(
            ui,
            line.with_max_y(below.y + tall),
            &format!("{title}. {sentence}"),
        );
        below.y + tall - shift.y
    });
    // The focus marks and the scroll bar stand in the margin.
    let margin = unit.px(PAD) - 1.0;
    let area = Rect::from_min_max(
        pos2(inner.min.x - margin, bottom + unit.px(16.0)),
        pos2(tile.max.x - 1.0, tile.max.y - 1.0),
    );
    let mut ask = None;
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        let still = motion::prefs(ui.ctx()).reduced;
        let scroll = ScrollArea::vertical()
            .id_salt(("rows", title))
            .auto_shrink(false)
            .animated(!still)
            // Clear of the round corners.
            .scroll_bar_rect(area.with_max_y(area.max.y - unit.px(14.0)));
        let shown = scroll.show(ui, |ui| {
            let (left, right) = (inner.min.x, inner.max.x);
            let mut y = ui.max_rect().min.y + unit.px(6.0);
            let top = y;
            for (index, group) in groups.iter().enumerate() {
                let rows = group
                    .rows
                    .iter()
                    .filter(|(row, _)| on_page(view.known(row), row));
                let rows: Vec<_> = rows
                    .flat_map(|(entry, found)| lines(sheet.view, entry, *found))
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                let block = at(index.saturating_add(1));
                let away = unit.px(block.away);
                motion::with_opacity(ui, block.opacity, |ui| {
                    let name = Rect::from_min_max(
                        pos2(left + unit.px(4.0), y + away),
                        pos2(right, y + away + unit.line(32.0)),
                    );
                    let font = unit.medium(25.0);
                    controls::line(ui, name, Align::Min, group.title, font, theme::INK_SECOND);
                    controls::told(ui, name, group.title);
                    y += unit.line(32.0) + unit.px(9.0);
                    let frame = ui.painter().add(Shape::Noop);
                    let first = y;
                    for (place, line) in rows.iter().enumerate() {
                        if place > 0 {
                            shell::hairline(ui, unit, pos2(left, y + away), right);
                        }
                        let place = (pos2(left, y + away), right - left);
                        let (tall, asked) = row(ui, sheet, place, line, state);
                        ask = ask.take().or(asked);
                        y += tall;
                    }
                    let tray = Rect::from_min_max(pos2(left, first + away), pos2(right, y + away));
                    ui.painter().set(
                        frame,
                        RectShape::new(
                            tray,
                            unit.corner(14.0),
                            controls::TRAY,
                            Stroke::new(unit.px(1.5).max(0.75), controls::EDGE),
                            StrokeKind::Inside,
                        ),
                    );
                });
                y += unit.px(22.0);
            }
            let end = vec2(area.width(), y - top + unit.px(24.0));
            ui.allocate_exact_size(end, Sense::hover());
        });
        // What goes on under the edge fades out.
        let fade = unit.px(70.0);
        let below = shown.content_size.y - shown.state.offset.y - shown.inner_rect.height();
        let edge = Rect::from_min_max(
            pos2(inner.min.x - unit.px(6.0), area.max.y - fade),
            pos2(inner.max.x + unit.px(6.0), area.max.y),
        );
        if below > 0.0 {
            ui.painter().add(sheet.glass.fade(edge, below / fade));
        }
    });
    ask
}
