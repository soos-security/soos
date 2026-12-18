//! Full-screen rendering of the [`Menu`] with ratatui: the entry list with the command each
//! entry runs, the notice line and the key hints. Pure: it only draws into the frame it is
//! given (tested on ratatui's `TestBackend`).

use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::Frame;

use crate::menu::{command_line, Menu, Privilege, ENTRIES};

/// Width of the title column.
const TITLE_WIDTH: usize = 26;

/// Draws the menu.
pub fn render(frame: &mut Frame<'_>, menu: &Menu) {
    let [list_area, notice_area, hint_area] = Layout::vertical([
        Constraint::Min(3),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    let lines: Vec<Line<'static>> = ENTRIES
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            let root = match entry.privilege {
                Privilege::Root => " (root)",
                Privilege::User => " (your user, not root)",
                Privilege::AnyUser => "",
            };
            let text = format!(
                "{:<width$}{}{root}",
                entry.title,
                command_line(entry),
                width = TITLE_WIDTH
            );
            if i == menu.selected() {
                Line::from(Span::styled(
                    format!("> {text}"),
                    Style::default().add_modifier(Modifier::REVERSED),
                ))
            } else {
                Line::from(format!("  {text}"))
            }
        })
        .collect();
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" soos-cli: choose an action "),
        ),
        list_area,
    );
    frame.render_widget(
        Paragraph::new(menu.notice().unwrap_or("").to_string())
            .wrap(Wrap { trim: true })
            .block(Block::default().borders(Borders::ALL)),
        notice_area,
    );
    frame.render_widget(
        Paragraph::new("Up/Down: move   Enter: run   q or Esc: quit"),
        hint_area,
    );
}
