//! The questions the window asks: a title, what it means, and the answers. The words are final
//! (`Docs/UI_DESIGN.md`); the answer that changes nothing always comes first and takes the keyboard.

use eframe::egui::{Context, Id, Label, RichText, Ui};

use super::controls::Kind;
use super::grid::Unit;
use super::shell::{self, DIALOG_W};
use crate::theme;

/// How long an administrator prompt may stay open before the window says that it waits.
const WAITING_AFTER_S: f64 = 0.4;

/// One question.
#[derive(Clone, Debug, Default)]
pub struct Question<'a> {
    /// Its title. It also tells two questions apart.
    pub title: String,
    /// What it means, in sentences.
    pub text: String,
    /// Why the last answer did not work, shown under the text.
    pub cause: Option<&'a str>,
    /// Commands to copy.
    pub commands: &'a [String],
    /// What stands in place of the answers while the app waits.
    pub waiting: Option<&'a str>,
    /// The answers from left to right. The first one changes nothing: it takes the keyboard, and
    /// Escape or a click outside gives it.
    pub answers: &'a [(Kind, &'a str)],
}

/// Shows `question` over the window. Returns the answer that was given.
pub fn ask(ctx: &Context, unit: Unit, question: &Question<'_>) -> Option<usize> {
    let waits = question.waiting.is_some();
    let (answer, leave) = shell::dialog(ctx, unit, &question.title, DIALOG_W, |ui, opens| {
        shell::heading(ui, unit, &question.title, 40.0);
        shell::words(ui, unit, &question.text, 27.0);
        for command in question.commands {
            shell::command(ui, unit, command);
        }
        if let Some(cause) = question.cause {
            cause_line(ui, unit, cause);
        }
        if let Some(waiting) = question.waiting {
            shell::words(ui, unit, waiting, 27.0);
        }
        if question.answers.is_empty() {
            return None;
        }
        let answers: Vec<(Kind, &str, bool)> = question
            .answers
            .iter()
            .map(|(kind, text)| (*kind, *text, !waits))
            .collect();
        shell::dialog_buttons(ui, unit, &answers, opens.then_some(0))
    });
    let cancelled = leave && !waits && !question.answers.is_empty();
    answer.or(cancelled.then_some(0))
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
    let _ = ask(
        ctx,
        unit,
        &Question {
            title: "Waiting for your password".to_string(),
            text: "Your system is asking for the administrator password in its own window. To \
                   cancel, close that window."
                .to_string(),
            ..Question::default()
        },
    );
}
