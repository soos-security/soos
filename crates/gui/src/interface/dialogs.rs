//! The questions the window asks: a title, what it means, and the answers. The words are final
//! (`Docs/UI_DESIGN.md`); the answer that changes nothing always comes first and takes the keyboard.

use eframe::egui::{Context, Id, Label, RichText, ScrollArea, Sense, Ui, Vec2};

use super::controls::Kind;
use super::grid::Unit;
use super::shell::{self, DIALOG_W};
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
