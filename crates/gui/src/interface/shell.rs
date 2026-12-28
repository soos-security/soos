//! What surrounds the pages: the bar with its tabs, the notch with the logo and the state of the
//! service, the notices, the short messages, the dialogs, and the change of page.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use std::ops::Range;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Context, Id, Mesh, Order, Popup, Rect, RectAlign, Response,
    Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType,
};

use super::controls::{self, Kind};
use super::glass::Glass;
use super::grid::{Grid, Unit, NOTCH};
use super::icons::{self, Icon};
use super::Ask;
use crate::app::AppTab;
use crate::daemon_control::DaemonState;
use crate::reveal::{next_shape_idx, transform_block, Arriving};
use crate::{brand, motion, theme};

// ---------------------------------------------------------------------------------------------
// Change of page
// ---------------------------------------------------------------------------------------------

/// Length of a change of page.
const FONDU_S: f64 = 0.28;

/// How much of a page is there while two pages cross, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Veil {
    /// Its glass.
    pub glass: f32,
    /// What is on the glass.
    pub text: f32,
}

/// Smooth step of `x` from `a` to `b`.
fn sm(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

impl Veil {
    /// The whole page.
    pub const FULL: Self = Self {
        glass: 1.0,
        text: 1.0,
    };

    /// The page that arrives, `x` of the way.
    pub fn coming(x: f32) -> Self {
        Self {
            glass: sm(0.0, 0.6, x),
            text: sm(0.30, 1.0, x),
        }
    }

    /// The page that leaves, `x` of the way.
    pub fn going(x: f32) -> Self {
        Self {
            glass: 1.0 - sm(0.55, 1.0, x),
            text: 1.0 - sm(0.0, 0.34, x),
        }
    }

    fn times(self, other: Self) -> Self {
        Self {
            glass: self.glass * other.glass,
            text: self.text * other.text,
        }
    }
}

/// The page that leaves during a change of page.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Leaving {
    tab: AppTab,
    /// When it started to leave, and what was there of it at that moment.
    since: f64,
    from: Veil,
}

/// The change of page, "Fondu": the glass never disappears, only the words cross.
#[derive(Debug, Default)]
pub struct Fondu {
    open: Option<AppTab>,
    leaving: Option<Leaving>,
}

impl Fondu {
    /// Follows the open page, once per frame. Returns the page that leaves, if any, with what is left
    /// of it, and what is there of the open one.
    pub fn step(&mut self, ctx: &Context, open: AppTab) -> (Option<(AppTab, Veil)>, Veil) {
        let now = ctx.input(|i| i.time);
        let still = motion::prefs(ctx).reduced;
        if let Some(before) = self.open.replace(open).filter(|tab| *tab != open) {
            // A change that is cut short goes on from what is on screen.
            let from = self.arrived(now);
            self.leaving = (!still).then_some(Leaving {
                tab: before,
                since: now,
                from,
            });
        }
        let x = self.leaving.map_or(1.0, |old| Self::way(now, old.since));
        if x >= 1.0 || still {
            self.leaving = None;
            return (None, Veil::FULL);
        }
        ctx.request_repaint();
        let old = self
            .leaving
            .map(|old| (old.tab, old.from.times(Veil::going(x))));
        (old, Veil::coming(x))
    }

    fn arrived(&self, now: f64) -> Veil {
        self.leaving
            .map_or(Veil::FULL, |old| Veil::coming(Self::way(now, old.since)))
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "a share between 0 and 1, exact enough in f32"
    )]
    fn way(now: f64, since: f64) -> f32 {
        ((now - since) / FONDU_S).clamp(0.0, 1.0) as f32
    }
}

// ---------------------------------------------------------------------------------------------
// Page
// ---------------------------------------------------------------------------------------------

/// What is there of the picture and of the head, which Live and Enrollment share; `None` when the
/// other page draws them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shared {
    /// The picture of the camera.
    pub picture: Option<Veil>,
    /// The head that takes the pose of the person.
    pub head: Option<Veil>,
}

impl Shared {
    /// A page that draws both itself, with `veil` of them there.
    pub const fn own(veil: Veil) -> Self {
        Self {
            picture: Some(veil),
            head: Some(veil),
        }
    }
}

/// Places kept for the glass of one page, under the words of both pages.
const PLACES: usize = 6;

/// What a page draws with.
pub struct Page<'a> {
    /// Where the page is drawn.
    pub ui: &'a mut Ui,
    /// Places and sizes of this window.
    pub grid: Grid,
    /// Sizes of this window.
    pub unit: Unit,
    glass: Glass,
    veil: Veil,
    /// What Live and Enrollment share.
    pub shared: Shared,
    places: Range<usize>,
    /// Clock of the start-up while it plays: the tiles arrive one after the other.
    pub opening: Option<f32>,
    /// How the last tile arrives, for what is painted on it.
    here: Option<Arriving>,
    /// Where opaque glass hides the cascade, for [`super::stage::Stage::hide_under`].
    pub opaque: Vec<Rect>,
}

/// Paints what `add` paints, with `opacity` of it there, where `here` puts it.
fn arriving<R>(
    ui: &mut Ui,
    opacity: f32,
    here: Option<Arriving>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let Some(Arriving { arrival, place }) = here else {
        return motion::with_opacity(ui, opacity, add);
    };
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let first = next_shape_idx(&ctx, layer);
    let result = motion::with_opacity(ui, opacity * arrival.text, add);
    transform_block(&ctx, layer, first, next_shape_idx(&ctx, layer), place);
    result
}

impl<'a> Page<'a> {
    /// A page on `ui`, with `veil` of it there.
    pub fn new(
        ui: &'a mut Ui,
        grid: Grid,
        glass: Glass,
        veil: Veil,
        shared: Shared,
        places: Range<usize>,
    ) -> Self {
        Self {
            ui,
            unit: grid.unit,
            grid,
            glass,
            veil,
            shared,
            places,
            opening: None,
            here: None,
            opaque: Vec::new(),
        }
    }

    /// Keeps the places of one page in the paint list. To call for both pages before drawing any.
    pub fn places(ui: &Ui) -> Range<usize> {
        let first = ui.painter().add(Shape::Noop).0;
        for _ in 1..PLACES {
            ui.painter().add(Shape::Noop);
        }
        first..first + PLACES
    }

    /// Paints `shape` under the words of both pages, on the last tile.
    pub fn under(&mut self, opacity: f32, mut shape: Shape) {
        let opacity = self.here.map_or(opacity, |here| {
            shape.transform(here.place);
            opacity * here.arrival.text
        });
        self.put(opacity, shape);
    }

    fn put(&mut self, opacity: f32, shape: Shape) {
        if let Some(place) = self.places.next() {
            let mut painter = self.ui.painter().clone();
            painter.multiply_opacity(opacity);
            painter.set(egui::layers::ShapeIdx(place), shape);
        }
    }

    /// Paints the glass of a tile that stands at its place.
    fn put_tile(&mut self, opacity: f32, rect: Rect) {
        if opacity >= 1.0 && !self.places.is_empty() {
            // Clear of the round corners, and of the edges, which fade over one pixel.
            let edge = 2.0 / self.ui.pixels_per_point();
            self.opaque
                .push(rect.shrink(f32::from(self.unit.radius().nw).max(edge)));
        }
        let glass = self.glass.kept(self.ui.ctx(), rect, self.unit);
        self.put(opacity, glass);
    }

    /// Paints one tile: its glass, then what `add` puts on it.
    pub fn tile<R>(&mut self, rect: Rect, add: impl FnOnce(&mut Ui, Unit) -> R) -> R {
        self.veiled_tile(self.veil, rect, add)
    }

    /// The glass of the tiles of this page.
    pub fn glass(&self) -> Glass {
        self.glass
    }

    /// Whether the page, or the window, still arrives.
    pub fn arrives(&self) -> bool {
        self.veil != Veil::FULL || self.opening.is_some()
    }

    /// Paints a tile with a veil of its own.
    pub fn veiled_tile<R>(
        &mut self,
        veil: Veil,
        rect: Rect,
        add: impl FnOnce(&mut Ui, Unit) -> R,
    ) -> R {
        let window = self.grid.window;
        self.here = self.opening.and_then(|at| Arriving::tile(at, window, rect));
        match self.here {
            None => self.put_tile(veil.glass, rect),
            Some(Arriving { arrival, place }) => {
                let light = self.opening.map_or(0.0, soos_scene::tile_light);
                let place = place.mul_rect(rect);
                let glass = self.glass.arriving(place, self.unit, arrival, light);
                self.put(veil.glass, glass);
            }
        }
        self.words(veil.text, add)
    }

    /// Paints a tile that warns: all of it there on its first frame, during a change of page and
    /// during the start-up too. On the page that leaves it goes with the rest.
    pub fn warning_tile<R>(&mut self, rect: Rect, add: impl FnOnce(&mut Ui, Unit) -> R) -> R {
        if !self.ui.is_enabled() {
            return self.tile(rect, add);
        }
        self.here = None;
        self.put_tile(1.0, rect);
        self.warning(add)
    }

    /// Paints a tile whose words may warn: see [`Self::warning_tile`].
    pub fn tile_that<R>(
        &mut self,
        warns: bool,
        rect: Rect,
        add: impl FnOnce(&mut Ui, Unit) -> R,
    ) -> R {
        if warns {
            self.warning_tile(rect, add)
        } else {
            self.tile(rect, add)
        }
    }

    /// Paints words of this page that need no glass of their own.
    pub fn over<R>(&mut self, add: impl FnOnce(&mut Ui, Unit) -> R) -> R {
        self.words(self.veil.text, add)
    }

    /// Paints a warning: at full strength on its first frame, whatever the page is doing.
    pub fn warning<R>(&mut self, add: impl FnOnce(&mut Ui, Unit) -> R) -> R {
        add(self.ui, self.unit)
    }

    fn words<R>(&mut self, opacity: f32, add: impl FnOnce(&mut Ui, Unit) -> R) -> R {
        let unit = self.unit;
        arriving(self.ui, opacity, self.here, |ui| add(ui, unit))
    }
}

// ---------------------------------------------------------------------------------------------
// Bar
// ---------------------------------------------------------------------------------------------

/// The four pages: tab, name, icon.
pub const TABS: [(AppTab, &str, &Icon); 4] = [
    (AppTab::LiveInspection, "Live", &icons::LIVE),
    (AppTab::GuidedEnrollment, "Enrollment", &icons::ENROLLMENT),
    (AppTab::Profiles, "Profiles", &icons::PROFILES),
    (AppTab::Settings, "Settings", &icons::SETTINGS),
];

/// What the face opens on this PC, from the settings that were read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// Turned off by its flag.
    Off,
    /// The security key unlocks without it.
    Unused,
    /// The security key is needed too.
    WithKey,
    /// The face alone unlocks.
    Alone,
}

/// What the menu under the logo knows about the service. A `None` was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Service {
    /// State of `soos-daemon`.
    pub state: DaemonState,
    /// An administrator prompt is open.
    pub busy: bool,
    /// The pause was made by this window.
    pub paused_here: bool,
    /// What the face opens.
    pub face: Option<Face>,
    /// Lost mode is on.
    pub lost: Option<bool>,
    /// The PC locks when its owner leaves, so the camera stays on.
    pub absence_lock: Option<bool>,
}

/// Title, sentence and button of the service menu.
pub type ServiceWords = (
    &'static str,
    Option<&'static str>,
    Option<(&'static str, Ask)>,
);

impl Service {
    /// The words of the menu: only facts that were read.
    pub fn words(&self) -> ServiceWords {
        let title = match self.state {
            DaemonState::Active => "soos is active",
            DaemonState::Inactive if self.paused_here => "soos is paused",
            DaemonState::Inactive => "soos is not running",
            DaemonState::Unknown => "The state of soos is not known yet.",
        };
        if self.busy {
            return (title, Some("Waiting for the administrator password."), None);
        }
        match self.state {
            DaemonState::Unknown => (title, None, None),
            DaemonState::Inactive => (
                title,
                Some("This PC unlocks with a password only, until you resume soos or restart the PC."),
                Some(("Resume", Ask::Resume)),
            ),
            DaemonState::Active => {
                // Turned on, never "ready": lost mode, which only an administrator can read, may
                // still refuse the face.
                let sentence = match (self.lost, self.face, self.absence_lock) {
                    (Some(true), ..) => Some("Lost mode is on. Only the password opens this PC."),
                    (_, Some(Face::Off), _) => Some("Face unlock is turned off in Settings."),
                    (_, Some(Face::Unused), _) => {
                        Some("Your face is not used to unlock. The security key is.")
                    }
                    (_, Some(Face::WithKey), _) => {
                        Some("Your face and your security key unlock this PC together.")
                    }
                    (_, Some(Face::Alone), Some(true)) => Some(
                        "Face unlock is turned on. The camera stays on to lock this PC when you leave.",
                    ),
                    (_, Some(Face::Alone), Some(false)) => Some(
                        "Face unlock is turned on. The camera turns on only when it is needed.",
                    ),
                    (_, _, _) => None,
                };
                (title, sentence, Some(("Pause", Ask::Pause)))
            }
        }
    }
}

/// Paints the bar and returns what was asked on it. `opening` is the clock of the start-up while it
/// plays: the bar comes down, then the line draws itself in the colour of the real state.
pub fn bar(
    ui: &mut Ui,
    grid: &Grid,
    open: AppTab,
    service: &Service,
    opening: Option<f32>,
) -> Option<Ask> {
    let here = opening.and_then(|at| Arriving::bar(at, grid.window));
    let line = opening.map_or(1.0, soos_scene::status_line);
    arriving(ui, 1.0, here, |ui| whole_bar(ui, grid, open, service, line))
}

fn whole_bar(ui: &mut Ui, grid: &Grid, open: AppTab, service: &Service, line: f32) -> Option<Ask> {
    let unit = grid.unit;
    ui.painter().rect_filled(grid.bar(), 0.0, theme::BLUE);
    let mut ask = None;
    for (index, (tab, name, icon)) in TABS.into_iter().enumerate() {
        if self::tab(ui, grid, index, name, icon, open == tab).clicked() && open != tab {
            ask = Some(Ask::Open(tab));
        }
    }
    notch(ui, grid);
    status_line(ui, grid, service.state, line);
    logo(ui, unit, grid, service).or(ask)
}

fn tab(ui: &mut Ui, grid: &Grid, index: usize, name: &str, icon: &Icon, active: bool) -> Response {
    let unit = grid.unit;
    let pill = grid.tab(index);
    let id = ui.id().with(("tab", name));
    // The whole height of the bar answers.
    let hit = pill
        .with_min_y(grid.bar().min.y)
        .with_max_y(grid.bar().max.y);
    let response = ui.interact(hit, id, Sense::click());
    let on = motion::tween_value(
        ui.ctx(),
        id.with("on"),
        if active { 1.0 } else { 0.0 },
        0.2,
        theme::EASE_STANDARD,
    );
    let corner = unit.corner(11.8);
    if response.hovered() && !active {
        ui.painter()
            .rect_filled(pill, corner, Color32::from_white_alpha(31));
    }
    ui.painter()
        .rect_filled(pill, corner, theme::PALE.gamma_multiply(on));
    let color = motion::mix_color(theme::PALE, theme::BLUE, on);
    let font = unit.medium(23.7);
    let words = controls::text_width(ui, name, font.clone());
    let side = unit.line(27.0);
    let gap = unit.line(10.0);
    // When both no longer fit, the icon leaves first, never the name.
    let with_icon = words + side + gap <= pill.width() - unit.px(16.0);
    let width = if with_icon { words + side + gap } else { words };
    let left = pill.center().x - width / 2.0;
    if with_icon {
        let square =
            Rect::from_center_size(pos2(left + side / 2.0, pill.center().y), Vec2::splat(side));
        icons::paint(ui.painter(), square, icon, unit.line(2.3), color);
    }
    ui.painter().text(
        pos2(left + width - words, pill.center().y),
        Align2::LEFT_CENTER,
        name,
        font,
        color,
    );
    controls::focus_mark(ui, unit, &response, pill, 11.8, theme::PINK);
    controls::finish(response, true, || {
        WidgetInfo::selected(WidgetType::SelectableLabel, true, active, name)
    })
}

/// The lower edge of the notch from left to right, half its width at a time: place and outward
/// direction, in design pixels from the middle of the top edge.
fn notch_edge() -> Vec<(Vec2, Vec2)> {
    let [half, depth] = NOTCH;
    // The straight side, then the rounded corner, then the flat bottom.
    let (side, start, end) = (vec2(half, 0.0), vec2(254.0, 81.5), vec2(216.0, depth));
    let bend = vec2(236.0, 93.4);
    // Points along the straight side too: the shadow gets stronger from the top.
    let mut right: Vec<Vec2> = (0..=5_u8)
        .map(|step| side + (start - side) * (f32::from(step) / 5.0))
        .collect();
    for step in 1..=6_u8 {
        let k = f32::from(step) / 6.0;
        let (a, b) = (start + (bend - start) * k, bend + (end - bend) * k);
        right.push(a + (b - a) * k);
    }
    let mirror = |p: Vec2| vec2(-p.x, p.y);
    let points: Vec<Vec2> = right
        .iter()
        .map(|p| mirror(*p))
        .chain(right.iter().rev().copied())
        .collect();
    let last = points.len() - 1;
    let at = |i: usize| points.get(i).copied().unwrap_or_default();
    (0..points.len())
        .map(|i| {
            let along = (at((i + 1).min(last)) - at(i.saturating_sub(1))).normalized();
            (at(i), vec2(-along.y, along.x))
        })
        .collect()
}

/// The notch and its soft shadow on the cascade.
fn notch(ui: &Ui, grid: &Grid) {
    /// Distance from the edge (negative: under the notch) and strength of each row of the shadow,
    /// a blur of 64 pixels.
    const SHADOW: [(f32, u8); 7] = [
        (-14.0, 114),
        (0.0, 85),
        (16.0, 52),
        (32.0, 27),
        (48.0, 11),
        (68.0, 3),
        (90.0, 0),
    ];
    let (unit, edge) = (grid.unit, notch_edge());
    let middle = pos2(grid.window.center().x, grid.window.min.y);
    let mut shadow = Mesh::default();
    let count = u32::try_from(edge.len()).unwrap_or(0);
    for (row, (away, strength)) in (0_u32..).zip(SHADOW) {
        for (p, out) in &edge {
            // The window cuts the notch at its top: hardly any shadow there.
            let there = ((p.y + 6.0) / 66.0).min(1.0);
            let p = *p + *out * away + vec2(0.0, 8.0);
            shadow.colored_vertex(
                middle + p * unit.u,
                Color32::BLACK.gamma_multiply(f32::from(strength) / 255.0 * there),
            );
        }
        for i in (0..count.saturating_sub(1)).filter(|_| row > 0) {
            let (above, here) = ((row - 1) * count + i, row * count + i);
            shadow.add_triangle(above, above + 1, here);
            shadow.add_triangle(above + 1, here + 1, here);
        }
    }
    ui.painter().add(Shape::mesh(shadow));
    ui.painter().add(Shape::convex_polygon(
        edge.iter().map(|(p, _)| middle + *p * unit.u).collect(),
        theme::BLUE,
        Stroke::NONE,
    ));
}

/// The line under the logo: the state of the service, over `drawn` of its length from its middle.
pub fn status_line(ui: &Ui, grid: &Grid, state: DaemonState, drawn: f32) {
    let unit = grid.unit;
    let drawn = if drawn.is_nan() {
        0.0
    } else {
        drawn.clamp(0.0, 1.0)
    };
    let middle = pos2(
        grid.window.center().x - unit.px(1.0),
        grid.window.min.y + unit.px(78.0),
    );
    let line =
        |half: f32| Rect::from_center_size(middle, vec2(unit.px(2.0 * half + 6.0), unit.px(6.0)));
    let painter = ui.painter();
    let corner = unit.corner(4.0);
    let color = match state {
        DaemonState::Active => theme::LINE_ACTIVE,
        DaemonState::Inactive => theme::LINE_PAUSED,
        DaemonState::Unknown => {
            // Not known is not a colour: a dotted pale line.
            for step in -9..=9_i8 {
                let x = middle.x + unit.px(f32::from(step) * 19.0);
                painter.circle_filled(
                    pos2(x, middle.y),
                    unit.px(3.0),
                    theme::PALE.gamma_multiply(0.33 * drawn),
                );
            }
            return;
        }
    };
    painter.rect_filled(line(171.5), corner, theme::PALE.gamma_multiply(0.28));
    if drawn > 0.0 {
        painter.rect_filled(line(171.5 * drawn), corner, color);
    }
}

/// The logo is a button: it opens the menu of the service.
fn logo(ui: &mut Ui, unit: Unit, grid: &Grid, service: &Service) -> Option<Ask> {
    let middle = grid.window.center().x;
    let top = grid.window.min.y;
    let mark = Rect::from_min_size(
        pos2(middle - unit.px(158.2), top + unit.px(27.0)),
        vec2(unit.px(316.4), unit.px(39.0)),
    );
    brand::paint_wordmark(ui, mark, theme::PALE);
    let hit = Rect::from_min_size(
        pos2(middle - unit.px(270.0), top),
        vec2(unit.px(540.0), unit.px(92.0)),
    );
    let response = ui.interact(hit, ui.id().with("service"), Sense::click());
    controls::focus_mark(
        ui,
        unit,
        &response,
        hit.shrink(unit.px(12.0)),
        12.5,
        theme::PINK,
    );
    let (title, sentence, button) = service.words();
    let response = controls::finish(response, true, || {
        WidgetInfo::labeled(WidgetType::Button, true, format!("Service menu: {title}"))
    });
    let mut ask = None;
    Popup::from_toggle_button_response(&response)
        .align(RectAlign::BOTTOM)
        // Under the notices, never over them.
        .gap((grid.body.min.y - hit.max.y - unit.px(10.0)).max(unit.px(20.0)))
        .width(unit.px(640.0))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(sheet(unit, unit.px(34.0)))
        .show(|ui| {
            ui.set_width(unit.px(572.0));
            ui.spacing_mut().item_spacing.y = unit.px(16.0);
            heading(ui, unit, title, 34.0);
            if let Some(sentence) = sentence {
                words(ui, unit, sentence, 24.0);
            }
            if let Some((text, wanted)) = button {
                let (rect, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), unit.px(controls::BUTTON_H)),
                    Sense::hover(),
                );
                let kind = if service.state == DaemonState::Active {
                    Kind::Plain
                } else {
                    Kind::Primary
                };
                if controls::button(ui, unit, rect, kind, text, true, "service").clicked() {
                    ask = Some(wanted);
                    ui.close();
                }
            }
        });
    ask
}

// ---------------------------------------------------------------------------------------------
// Sheets, texts
// ---------------------------------------------------------------------------------------------

/// The frame of a menu or a dialog over the page.
pub fn sheet(unit: Unit, margin: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_premultiplied(238, 241, 250, 250))
        .stroke(Stroke::new(1.0, theme::WHITE))
        .corner_radius(unit.corner(20.0))
        .inner_margin(margin)
        .shadow(egui::Shadow {
            offset: [0, 14],
            blur: 40,
            spread: 0,
            color: Color32::from_rgba_premultiplied(4, 10, 30, 110),
        })
}

/// A title in blue, `size` design pixels.
pub fn heading(ui: &mut Ui, unit: Unit, text: &str, size: f32) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(unit.medium(size))
                .color(theme::BLUE),
        )
        .selectable(false)
        .wrap(),
    );
}

/// A sentence, `size` design pixels.
pub fn words(ui: &mut Ui, unit: Unit, text: &str, size: f32) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(unit.font(size))
                .color(theme::INK_SECOND)
                .line_height(Some(unit.line(size * 1.36))),
        )
        .selectable(false)
        .wrap(),
    );
}

// ---------------------------------------------------------------------------------------------
// Notices
// ---------------------------------------------------------------------------------------------

/// A line between the bar and the tiles that must be seen on every page.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// Something failed; otherwise something to know.
    pub failed: bool,
    /// What there is to say.
    pub text: String,
    /// Its button and what it asks for.
    pub button: Option<(&'static str, Ask)>,
    /// It can be closed.
    pub closable: Option<Ask>,
}

const NOTICE_GAP: f32 = 12.0;

fn notice_text(
    ui: &Ui,
    unit: Unit,
    notice: &Notice,
    width: f32,
) -> (std::sync::Arc<egui::Galley>, f32) {
    let buttons = notice.button.as_ref().map_or(0.0, |(text, _)| {
        controls::button_width(ui, unit, text) + unit.px(16.0)
    }) + if notice.closable.is_some() {
        unit.px(58.0)
    } else {
        0.0
    };
    let free = (width - unit.px(22.0 + 28.0 + 22.0) - buttons).max(unit.px(200.0));
    let galley = ui
        .painter()
        .layout(notice.text.clone(), unit.medium(25.0), theme::WHITE, free);
    let height = (galley.size().y + unit.px(24.0)).max(unit.px(66.0));
    (galley, height)
}

/// Height, in points, that `notices` need above the tiles.
pub fn notices_height(ui: &Ui, grid: &Grid, notices: &[Notice]) -> f32 {
    let width = grid.body.width();
    notices
        .iter()
        .map(|notice| notice_text(ui, grid.unit, notice, width).1 + grid.unit.px(NOTICE_GAP))
        .sum()
}

/// Paints `notices` from `grid.notices` down, always at full strength.
pub fn notices(ui: &mut Ui, grid: &Grid, notices: &[Notice]) -> Option<Ask> {
    let unit = grid.unit;
    let mut top = grid.notices(0.0).min.y;
    let mut ask = None;
    for (index, notice) in notices.iter().enumerate() {
        let (galley, height) = notice_text(ui, unit, notice, grid.body.width());
        let rect = Rect::from_min_max(
            pos2(grid.body.min.x, top),
            pos2(grid.body.max.x, top + height),
        );
        top += height + unit.px(NOTICE_GAP);
        ui.painter().rect_filled(rect, unit.radius(), theme::DARK);
        let dot = if notice.failed {
            theme::DOT_BAD
        } else {
            theme::DOT_WATCH
        };
        ui.painter().circle_filled(
            pos2(rect.min.x + unit.px(29.0), rect.center().y),
            unit.line(7.0),
            dot,
        );
        let text = pos2(
            rect.min.x + unit.px(50.0),
            rect.center().y - galley.size().y / 2.0,
        );
        let label = Rect::from_min_size(text, galley.size());
        ui.painter().galley(text, galley, theme::WHITE);
        ui.interact(label, ui.id().with(("notice", index)), Sense::hover())
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &notice.text));
        let mut right = rect.max.x - unit.px(12.0);
        if let Some(close) = &notice.closable {
            let cross = Rect::from_center_size(
                pos2(right - unit.px(23.0), rect.center().y),
                Vec2::splat(unit.px(46.0)),
            );
            right = cross.min.x - unit.px(12.0);
            let name = format!("Close: {}", notice.text);
            if controls::icon_button(ui, unit, cross, &icons::CLOSE, theme::WHITE, &name).clicked()
            {
                ask = Some(close.clone());
            }
        }
        if let Some((text, wanted)) = &notice.button {
            let width = controls::button_width(ui, unit, text);
            let button = Rect::from_center_size(
                pos2(right - width / 2.0, rect.center().y),
                vec2(width, unit.px(46.0)),
            );
            if controls::button(ui, unit, button, Kind::OnDark, text, true, index).clicked() {
                ask = Some(wanted.clone());
            }
        }
    }
    ask
}

// ---------------------------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------------------------

/// How long a message stays.
const MESSAGE_S: f64 = 3.6;

/// The short message at the bottom of the window. Only something that succeeded is said this way.
#[derive(Debug, Default)]
pub struct Message(Option<(String, Option<f64>)>);

impl Message {
    /// Says `text`, in place of the message on screen.
    pub fn say(&mut self, text: impl Into<String>) {
        self.0 = Some((text.into(), None));
    }

    /// The message on screen.
    pub fn text(&self) -> Option<&str> {
        self.0.as_ref().map(|(text, _)| text.as_str())
    }

    /// Paints the message, and forgets it when its time is over.
    pub fn show(&mut self, ctx: &Context, grid: &Grid) {
        let now = ctx.input(|i| i.time);
        let Some((text, since)) = &mut self.0 else {
            return;
        };
        let since = *since.get_or_insert(now);
        let left = since + MESSAGE_S - now;
        if left <= 0.0 {
            self.0 = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        let unit = grid.unit;
        let id = Id::new("soos_message");
        let shown = motion::fade_in_on_change(ctx, id, Id::new(since.to_bits()).value(), 0.2);
        egui::Area::new(id)
            .order(Order::Foreground)
            .interactable(false)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -unit.px(76.0)))
            .show(ctx, |ui| {
                ui.set_opacity(shown);
                egui::Frame::new()
                    .fill(theme::DARK)
                    .corner_radius(unit.corner(14.0))
                    .inner_margin(egui::Margin::symmetric(17, 11))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let side = unit.line(30.0);
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                            icons::paint(
                                ui.painter(),
                                rect,
                                &icons::CHECK,
                                unit.line(2.6),
                                theme::MARK_DONE,
                            );
                            ui.add(egui::Label::new(
                                egui::RichText::new(text.as_str())
                                    .font(unit.medium(27.0))
                                    .color(theme::WHITE),
                            ));
                        });
                    });
            });
    }
}

// ---------------------------------------------------------------------------------------------
// Dialogs
// ---------------------------------------------------------------------------------------------

/// Width of a dialog, and of the tour, in design pixels.
pub const DIALOG_W: f32 = 980.0;

/// The dialog on screen: where the keyboard was before it, and the last pass that drew it.
#[derive(Clone, Copy)]
struct Shown {
    origin: Option<Id>,
    pass: u64,
}

fn shown_id() -> Id {
    Id::new("soos_dialog_shown")
}

/// Notes that the dialog `name` is drawn in this pass. Returns whether it just opened, also in the
/// place of another one.
fn dialog_opens(ctx: &Context, name: &str) -> bool {
    let drawn = Id::new(("soos_dialog_drawn", name));
    let (pass, focused) = (ctx.cumulative_pass_nr(), ctx.memory(|m| m.focused()));
    ctx.data_mut(|d| {
        let before = d.get_temp::<Shown>(shown_id());
        let origin = before.map_or(focused, |shown| shown.origin);
        d.insert_temp(shown_id(), Shown { origin, pass });
        let last = d.get_temp::<u64>(drawn);
        d.insert_temp(drawn, pass);
        last.is_none_or(|last| last.saturating_add(1) < pass)
    })
}

/// To call once at the end of a frame: when the dialog has closed, the keyboard goes back to where it
/// was before.
pub fn dialogs_done(ctx: &Context) {
    let pass = ctx.cumulative_pass_nr();
    let closed = ctx.data_mut(|d| {
        let shown = d.get_temp::<Shown>(shown_id()).filter(|s| s.pass < pass)?;
        d.remove::<Shown>(shown_id());
        Some(shown.origin)
    });
    if let Some(Some(origin)) = closed {
        ctx.memory_mut(|m| m.request_focus(origin));
    }
}

/// A dialog over the whole window, `width` design pixels wide. `add` learns whether it just opened.
/// Returns what `add` returns, and whether the person wants to leave (Escape or a click outside). The
/// keyboard stays inside.
pub fn dialog<R>(
    ctx: &Context,
    unit: Unit,
    name: &str,
    width: f32,
    add: impl FnOnce(&mut Ui, bool) -> R,
) -> (R, bool) {
    let opens = dialog_opens(ctx, name);
    let modal = egui::Modal::new(Id::new(("soos_dialog", name)))
        .frame(sheet(unit, unit.px(48.0)))
        .backdrop_color(Color32::from_rgba_premultiplied(4, 9, 27, 115))
        .show(ctx, |ui| {
            ui.set_width(unit.px(width) - unit.px(96.0));
            ui.spacing_mut().item_spacing = vec2(unit.px(16.0), unit.px(20.0));
            add(ui, opens)
        });
    let leave = modal.should_close();
    (modal.inner, leave)
}

/// The buttons at the bottom of a dialog, from left to right against the right edge. Returns the one
/// that was pressed. `first` takes the keyboard, when the dialog opens.
pub fn dialog_buttons(
    ui: &mut Ui,
    unit: Unit,
    buttons: &[(Kind, &str, bool)],
    first: Option<usize>,
) -> Option<usize> {
    let gap = unit.px(16.0);
    let widths: Vec<f32> = buttons
        .iter()
        .map(|(_, text, _)| controls::button_width(ui, unit, text))
        .collect();
    let all: f32 = widths.iter().map(|w| w + gap).sum::<f32>() - gap;
    let (row, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), unit.px(controls::BUTTON_H)),
        Sense::hover(),
    );
    let mut x = row.max.x - all;
    let mut pressed = None;
    for (index, ((kind, text, enabled), width)) in buttons.iter().zip(widths).enumerate() {
        let rect = Rect::from_min_size(pos2(x, row.min.y), vec2(width, row.height()));
        x += width + gap;
        let response = controls::button(ui, unit, rect, *kind, text, *enabled, index);
        if first == Some(index) {
            response.request_focus();
        }
        if response.clicked() {
            pressed = Some(index);
        }
    }
    pressed
}

/// Commands in a dark block, with a button to copy them. `salt` tells two blocks apart. Returns whether
/// the button was pressed.
pub fn command(ui: &mut Ui, unit: Unit, text: &str, salt: usize) -> bool {
    let button = vec2(
        controls::button_width(ui, unit, "Copy"),
        unit.px(controls::BUTTON_H),
    );
    let block = egui::Frame::new()
        .fill(theme::INK)
        .corner_radius(unit.radius())
        .inner_margin(egui::Margin::symmetric(13, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - button.x - unit.px(16.0));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .font(egui::FontId::monospace(unit.line(24.0)))
                        .color(theme::PALE),
                )
                .wrap(),
            );
        });
    let top = block.response.rect.right_top() + vec2(unit.px(16.0), 0.0);
    let place = Rect::from_min_size(top, button);
    controls::button(ui, unit, place, Kind::Plain, "Copy", true, salt).clicked()
}

/// A thin line between two rows.
pub fn hairline(ui: &Ui, unit: Unit, from: egui::Pos2, to_x: f32) {
    ui.painter().line_segment(
        [from, pos2(to_x, from.y)],
        Stroke::new(
            unit.px(1.5).max(0.75),
            Color32::from_rgba_premultiplied(0, 18, 47, 64),
        ),
    );
}
