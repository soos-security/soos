//! Full-screen rendering of the [`Wizard`] with ratatui: the step list with a status mark per
//! step, the current screen, a progress gauge and the key hints. Pure: it only draws into the
//! frame it is given (tested on ratatui's `TestBackend`).

use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Gauge, Paragraph, Wrap};
use ratatui::Frame;

use crate::answers::Mode;
use crate::command::RootPhase;
use crate::decisions::{Decision, Recommended};
use crate::flow::{Choice, FlowState, MAX_ATTEMPTS};
use crate::progress::StepStatus;
use crate::steps::Step;
use crate::wizard::{is_choice, is_text, RetryScope, Screen, Wizard};

/// Width of the step list column.
const STEPS_WIDTH: u16 = 28;

/// The status mark of a step: `[ ]` pending, `[x]` done, `[-]` skipped by setup, `[!]`
/// failed, `[s]` skipped by the user.
pub fn step_mark(w: &Wizard, step: Step) -> &'static str {
    if let FlowState::AwaitingChoice { step: s, .. } | FlowState::Aborted(s) = w.flow().state() {
        if s == step {
            return "[!]";
        }
    }
    if w.skipped().contains(&step) {
        return "[s]";
    }
    match w.report().status(step) {
        StepStatus::Pending => "[ ]",
        StepStatus::Done => "[x]",
        StepStatus::Skipped => "[-]",
        StepStatus::Failed => "[!]",
    }
}

fn selectable(selected: bool, text: String) -> Line<'static> {
    if selected {
        Line::from(Span::styled(
            format!("> {text}"),
            Style::default().add_modifier(Modifier::REVERSED),
        ))
    } else {
        Line::from(format!("  {text}"))
    }
}

fn option_label(d: Decision, value: Option<bool>) -> String {
    let recommended = match d.recommended() {
        Recommended::On => Some(true),
        Recommended::Off => Some(false),
        Recommended::Ask => None,
    };
    let first_install = match recommended {
        Some(true) => "on",
        _ => "off",
    };
    match value {
        None => format!("Keep the current setting (first install: {first_install})"),
        Some(v) => {
            let base = if v { "On" } else { "Off" };
            if Some(v) == recommended {
                format!("{base} (recommended)")
            } else {
                base.to_string()
            }
        }
    }
}

/// The label of one option of a choice question: keep the current setting, or a mode name
/// (`off` is the recommended default, as in soos-daemon).
fn choice_value_label(value: Option<&str>) -> String {
    match value {
        None => "Keep the current setting (first install: off)".to_string(),
        Some("off") => "off (recommended)".to_string(),
        Some(name) => name.to_string(),
    }
}

/// Fixed camera guidance shown when a face enrollment failed (nothing from the script output).
pub const CAMERA_TIPS: [&str; 5] = [
    "Face the camera at arm's length, eyes open, looking at the lens.",
    "Have the light in front of you, not behind you; avoid a bright window at your back.",
    "Keep your whole face visible: nothing covering it, glasses on as you usually wear them.",
    "Stay still while the capture runs, with no one else in view.",
    "Enrollment runs at this PC only (local seat), with the camera connected.",
];

fn choice_label(c: Choice, scope: Option<RetryScope>) -> &'static str {
    match c {
        Choice::Retry if scope == Some(RetryScope::Enrollment) => {
            "Retry enrollment only (the other steps are kept)"
        }
        Choice::Retry if scope == Some(RetryScope::Companion) => {
            "Retry the phone companion only (the other steps are kept)"
        }
        Choice::Retry if scope == Some(RetryScope::RootPhase(RootPhase::Access)) => {
            "Retry socket access only, then the rest of setup"
        }
        Choice::Retry if scope == Some(RetryScope::RootPhase(RootPhase::Presence)) => {
            "Retry presence auto-unlock only, then the rest of setup"
        }
        Choice::Retry if scope == Some(RetryScope::RootPhase(RootPhase::LockWidget)) => {
            "Retry the lock-screen widget only, then the rest of setup"
        }
        Choice::Retry => "Retry: run setup again (finished steps are kept)",
        Choice::Skip => "Skip this step",
        Choice::Abort => "Abort: stop here (password login keeps working)",
    }
}

fn body(w: &Wizard) -> (String, Vec<Line<'static>>) {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let title = match w.screen() {
        Screen::Welcome => {
            lines.push(Line::from(
                "This wizard sets up soos on this PC. It runs scripts/setup.sh as you; setup asks for sudo only for its system phase.",
            ));
            lines.push(Line::from(
                "Password login keeps working whatever happens: setup never edits the PAM stack.",
            ));
            lines.push(Line::from(""));
            lines.push(Line::from("Choose the question set:"));
            lines.push(selectable(
                w.cursor() == 0,
                "Normal: the essential questions, recommended".to_string(),
            ));
            lines.push(selectable(
                w.cursor() == 1,
                "Advanced: every question".to_string(),
            ));
            "Welcome".to_string()
        }
        Screen::Question(d) => {
            lines.push(Line::from(d.explanation()));
            lines.push(Line::from(""));
            if is_text(d) {
                lines.push(Line::from(format!("Value: {}_", w.input())));
                lines.push(Line::from("Empty keeps the current value. Enter confirms."));
            } else if is_choice(d) {
                for (i, value) in w.choice_values().into_iter().enumerate() {
                    lines.push(selectable(w.cursor() == i, choice_value_label(value)));
                }
            } else {
                for (i, value) in w.option_values().into_iter().enumerate() {
                    lines.push(selectable(w.cursor() == i, option_label(d, value)));
                }
            }
            if let Some(e) = w.error() {
                lines.push(Line::from(""));
                lines.push(Line::from(format!("Error: {e}")));
            }
            let (pos, total) = w.question_position().unwrap_or((1, 1));
            format!("Question {pos} of {total}: {}", d.key())
        }
        Screen::Review => {
            lines.push(Line::from("The wizard runs exactly this command:"));
            lines.push(Line::from(""));
            lines.push(Line::from(w.command_line()));
            lines.push(Line::from(""));
            lines.push(Line::from(
                "The output of setup is shown while it runs; read it, then press Enter to come back here.",
            ));
            if let Some(e) = w.error() {
                lines.push(Line::from(format!("Error: {e}")));
            }
            "Ready to run setup".to_string()
        }
        Screen::Running => {
            lines.push(Line::from("Setup is running in the terminal."));
            "Setup is running".to_string()
        }
        Screen::Result => {
            let (step, attempts) = match w.flow().state() {
                FlowState::AwaitingChoice { step, attempts } => (step, attempts),
                _ => (Step::PamStatus, 0),
            };
            if let Some(o) = w.outcome() {
                lines.push(Line::from(o.summary()));
            }
            lines.push(Line::from(step.explanation()));
            lines.push(Line::from(format!("Attempt {attempts} of {MAX_ATTEMPTS}")));
            let scope = w.retry_scope();
            if scope == Some(RetryScope::Enrollment) {
                lines.push(Line::from(""));
                lines.push(Line::from("Camera tips before the next capture:"));
                for tip in CAMERA_TIPS {
                    lines.push(Line::from(format!("- {tip}")));
                }
            }
            lines.push(Line::from(""));
            for (i, c) in w.choices().into_iter().enumerate() {
                lines.push(selectable(
                    w.cursor() == i,
                    choice_label(c, scope).to_string(),
                ));
            }
            format!("{} failed", step.title())
        }
        Screen::Done => {
            for l in w.final_summary() {
                lines.push(Line::from(l));
            }
            lines.push(Line::from(""));
            lines.push(Line::from("Press Enter to leave."));
            match w.flow().state() {
                FlowState::Finished => "Setup finished".to_string(),
                FlowState::Aborted(_) => "Setup aborted".to_string(),
                _ => "Setup ended".to_string(),
            }
        }
    };
    (title, lines)
}

fn hints(w: &Wizard) -> &'static str {
    match w.screen() {
        Screen::Welcome => "Up/Down choose  Enter confirm  q quit",
        Screen::Question(d) if is_text(d) => "Type the value  Enter confirm  Esc back  Ctrl-C quit",
        Screen::Question(_) => "Up/Down choose  Enter confirm  Esc back  q quit",
        Screen::Review => "Enter run setup  Esc back  q quit without changes",
        Screen::Running => "Setup is running",
        Screen::Result => "Up/Down choose  Enter confirm  r retry  s skip  a abort",
        Screen::Done => "Enter leave",
    }
}

/// Draws the wizard into the whole frame.
pub fn render(frame: &mut Frame<'_>, w: &Wizard) {
    let area = frame.area();
    let [main, gauge_area, hint_area] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .areas(area);
    let [steps_area, body_area] =
        Layout::horizontal([Constraint::Length(STEPS_WIDTH), Constraint::Min(0)]).areas(main);

    let current = match w.flow().state() {
        FlowState::Running(s) | FlowState::Aborted(s) => Some(s),
        FlowState::AwaitingChoice { step, .. } => Some(step),
        FlowState::Finished => None,
    };
    let show_current = matches!(w.screen(), Screen::Result | Screen::Running);
    let step_lines: Vec<Line<'static>> = Step::ALL
        .into_iter()
        .map(|s| {
            let text = format!("{} {}", step_mark(w, s), s.title());
            if show_current && current == Some(s) {
                Line::from(Span::styled(
                    text,
                    Style::default().add_modifier(Modifier::BOLD),
                ))
            } else {
                Line::from(text)
            }
        })
        .collect();
    frame.render_widget(
        Paragraph::new(step_lines).block(Block::default().borders(Borders::ALL).title("Steps")),
        steps_area,
    );

    let (title, lines) = body(w);
    let mode = match w.mode() {
        Mode::Normal => "Normal",
        Mode::Advanced => "Advanced",
    };
    let block_title = if matches!(w.screen(), Screen::Welcome) {
        "soos setup".to_string()
    } else {
        format!("soos setup ({mode}) - {title}")
    };
    let mut content = vec![Line::from(Span::styled(
        title,
        Style::default().add_modifier(Modifier::BOLD),
    ))];
    content.push(Line::from(""));
    content.extend(lines);
    frame.render_widget(
        Paragraph::new(content)
            .wrap(Wrap { trim: false })
            .block(Block::default().borders(Borders::ALL).title(block_title)),
        body_area,
    );

    let total = Step::ALL.len();
    let done = w.completed_steps().min(total);
    let ratio = if total == 0 {
        0.0
    } else {
        f64::from(u32::try_from(done).unwrap_or(0)) / f64::from(u32::try_from(total).unwrap_or(1))
    };
    frame.render_widget(
        Gauge::default()
            .block(Block::default().borders(Borders::ALL).title("Progress"))
            .ratio(ratio.clamp(0.0, 1.0))
            .label(format!("{done} of {total} steps")),
        gauge_area,
    );
    frame.render_widget(Paragraph::new(hints(w)), hint_area);
}
