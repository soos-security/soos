//! The questions the window asks: a title, what it means, and the answers. The words are final
//! (`Docs/UI_DESIGN.md`); the answer that changes nothing always comes first and takes the keyboard.

#![allow(
    unknown_lints,
    clippy::arithmetic_side_effects,
    reason = "GUI coordinate calculations on bounded f32 values"
)]

use std::time::Duration;

use eframe::egui::{
    pos2, vec2, Context, Id, Label, Mesh, Rect, RichText, ScrollArea, Sense, Ui, Vec2, WidgetInfo,
    WidgetType,
};

use super::controls::Kind;
use super::grid::Unit;
use super::shell::{self, DIALOG_W};
use crate::phone_link::{Picture, Step};
use crate::{brand, motion, theme};

/// How long an administrator prompt may stay open before the window says that it waits.
const WAITING_AFTER_S: f64 = 0.4;

const WAITING: &str = "Your system is asking for the administrator password in its own window. To \
                       cancel, close that window.";

/// One question.
#[derive(Clone, Debug, Default)]
pub struct Question<'a> {
    /// Its title. It also tells two questions apart.
    pub title: String,
    /// What it means, in sentences.
    pub text: String,
    /// Why the last answer did not work, shown under the text.
    pub cause: Option<&'a str>,
    /// What to do, then the lines to copy, which can be empty. Each step has its own "Copy".
    pub commands: &'a [(String, String)],
    /// What stands in place of the answers while the app waits.
    pub waiting: Option<&'a str>,
    /// The answers from left to right. The first one changes nothing: it takes the keyboard, and
    /// Escape or a click outside gives it.
    pub answers: &'a [(Kind, &'a str)],
}

/// Shows `question` over the window. Returns the answer that was given. The numbers after the last
/// answer are the steps, from the first: the one whose lines are to copy.
pub fn ask(ctx: &Context, unit: Unit, question: &Question<'_>) -> Option<usize> {
    let waits = question.waiting.is_some();
    let (answer, leave) = shell::dialog(ctx, unit, &question.title, DIALOG_W, |ui, opens| {
        shell::heading(ui, unit, &question.title, 40.0);
        shell::words(ui, unit, &question.text, 27.0);
        let copy = steps(ui, unit, question.commands)
            .map(|step| question.answers.len().saturating_add(step));
        if let Some(cause) = question.cause {
            cause_line(ui, unit, cause);
        }
        if let Some(text) = question.waiting {
            waiting_line(ui, unit, text);
        }
        if question.answers.is_empty() {
            return copy;
        }
        let answers: Vec<(Kind, &str, bool)> = question
            .answers
            .iter()
            .map(|(kind, text)| (*kind, *text, !waits))
            .collect();
        shell::dialog_buttons(ui, unit, &answers, opens.then_some(0)).or(copy)
    });
    let cancelled = leave && !waits && !question.answers.is_empty();
    answer.or(cancelled.then_some(0))
}

/// Commands with what they do. Many of them scroll: the answers stay on screen. Returns the one to
/// copy.
fn steps(ui: &mut Ui, unit: Unit, steps: &[(String, String)]) -> Option<usize> {
    if steps.is_empty() {
        return None;
    }
    let most = ui.ctx().content_rect().height() * 0.5;
    let scroll = ScrollArea::vertical().max_height(most);
    scroll
        .show(ui, |ui| {
            let mut copy = None;
            for (step, (say, lines)) in steps.iter().enumerate() {
                shell::words(ui, unit, say, 25.0);
                if !lines.is_empty() && shell::command(ui, unit, lines, step) {
                    copy = Some(step);
                }
            }
            copy
        })
        .inner
}

fn cause_line(ui: &mut Ui, unit: Unit, cause: &str) {
    ui.add(
        Label::new(
            RichText::new(cause)
                .font(unit.medium(26.0))
                .color(theme::WINE),
        )
        .selectable(false)
        .wrap(),
    );
}

/// What the app waits for, beside the star of the brand, which turns meanwhile.
fn waiting_line(ui: &mut Ui, unit: Unit, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = unit.px(40.0);
        let (star, _) = ui.allocate_exact_size(Vec2::splat(unit.line(54.0)), Sense::hover());
        let angle = motion::pending_star_rotation(ui.ctx());
        brand::paint_star_rotated(ui, star, theme::BLUE, angle);
        ui.vertical(|ui| shell::words(ui, unit, text, 27.0));
    });
}

/// What the person answers to the code of a phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkAnswer {
    /// Leave: the code goes.
    Close,
    /// Make a new code.
    Again,
    /// Copy the command of this number.
    Copy(usize),
}

/// The commands that make room for a phone, with what they do.
pub const MAKE_ROOM: [(&str, &str); 2] = [
    (
        "See the passkeys, each with its number:",
        "~/.local/bin/soos-remote passkeys list",
    ),
    (
        "Remove one: write its number in place of N.",
        "~/.local/bin/soos-remote passkeys remove N",
    ),
];

/// The code that links a phone, from its making to its end. `left`: how long it can still be used.
pub fn link(ctx: &Context, unit: Unit, step: &Step, left: Duration) -> Option<LinkAnswer> {
    let (answer, leave) = shell::dialog(ctx, unit, "link", DIALOG_W, |ui, opens| {
        shell::heading(ui, unit, "Link a phone", 40.0);
        let mut copy = None;
        let mut again = None;
        match step {
            Step::Preparing => waiting_line(ui, unit, "Making the code..."),
            Step::Code(picture) => {
                shell::words(ui, unit, SCAN, 27.0);
                let most = unit.px(620.0).min(ui.ctx().content_rect().height() * 0.45);
                let (area, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), most), Sense::hover());
                symbol(ui, area, picture, 2.0);
                let clock = format!("Valid for {} at most. It works once.", clock(left));
                shell::words(ui, unit, &clock, 25.0);
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
            Step::Linked => shell::words(ui, unit, LINKED, 27.0),
            Step::Expired => {
                shell::words(ui, unit, "This code has expired.", 27.0);
                again = Some("New code");
            }
            Step::Full => {
                let commands = MAKE_ROOM.map(|(say, run)| (say.to_owned(), run.to_owned()));
                shell::words(ui, unit, FULL, 27.0);
                copy = steps(ui, unit, &commands);
            }
            Step::Failed => {
                cause_line(ui, unit, "The code could not be made.");
                shell::words(ui, unit, FAILED, 27.0);
                again = Some("Try again");
            }
        }
        let mut answers = vec![(Kind::Quiet, "Close", true)];
        answers.extend(again.map(|again| (Kind::Primary, again, true)));
        match shell::dialog_buttons(ui, unit, &answers, opens.then_some(0)) {
            Some(0) => Some(LinkAnswer::Close),
            Some(_) => Some(LinkAnswer::Again),
            None => copy.map(LinkAnswer::Copy),
        }
    });
    answer.or(leave.then_some(LinkAnswer::Close))
}

const SCAN: &str =
    "On the phone, turn on Tailscale, signed in to your account. Then scan this code \
                    with the camera and create the passkey. Keep the code to yourself.";
const LINKED: &str = "Done: a new passkey was registered. The page of this PC opens with it.";
const FULL: &str = "This PC has four passkeys already, and accepts no more. Remove one, then show \
                    the code again.";
const FAILED: &str =
    "The phone companion did not answer, or its program is not in ~/.local/bin. If \
                      this lasts, run the soos setup again.";

/// What is left of the life of a code. Rounded up: the last second is a second.
pub(super) fn clock(left: Duration) -> String {
    let s = left.as_secs().saturating_add(1).min(300);
    format!("{}:{:02}", s / 60, s % 60)
}

/// The symbol in the middle of `area`, dark on white. A module is a whole number of pixels, at least
/// `least`, so that a phone reads it.
pub(super) fn symbol(ui: &Ui, area: Rect, picture: &Picture, least: f32) {
    let px = ui.ctx().pixels_per_point();
    let most = area.width().min(area.height());
    let module = (most * px / picture.side() as f32).floor().max(least) / px;
    let side = module * picture.side() as f32;
    let response = ui.interact(area, ui.id().with("symbol"), Sense::hover());
    response.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Image, true, "Code to scan with the phone")
    });
    let whole = |at: f32| (at * px).round() / px;
    let from = pos2(
        whole(area.center().x - side / 2.0),
        whole(area.center().y - side / 2.0),
    );
    let ground = Rect::from_min_size(from, Vec2::splat(side));
    ui.painter().rect_filled(ground, 6.0, theme::WHITE);
    let mut mesh = Mesh::default();
    for (y, row) in picture.rows().enumerate() {
        let mut x = 0;
        // Neighbours are one surface: no line of light between them.
        for run in row.chunk_by(|a, b| a == b) {
            if run.first() == Some(&true) {
                let at = from + vec2(x as f32, y as f32) * module;
                let size = vec2(run.len() as f32, 1.0) * module;
                mesh.add_colored_rect(Rect::from_min_size(at, size), theme::INK);
            }
            x += run.len();
        }
    }
    ui.painter().add(mesh);
}

/// Says that the system asks for the administrator password in its own window, while it does. The
/// app can only wait, so nothing here offers to cancel.
pub fn waiting(ctx: &Context, unit: Unit, open: bool) {
    let id = Id::new("soos_prompt_open_since");
    if !open {
        ctx.data_mut(|d| d.remove::<f64>(id));
        return;
    }
    let now = ctx.input(|i| i.time);
    let since = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    let left = since + WAITING_AFTER_S - now;
    if left > 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        return;
    }
    let _ = shell::dialog(ctx, unit, "waiting", DIALOG_W, |ui, _| {
        shell::heading(ui, unit, "Waiting for your password", 40.0);
        waiting_line(ui, unit, WAITING);
    });
}
