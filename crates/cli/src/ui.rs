//! The pages of the menu, in the look of `./setup.sh`: a band of slats with the logo, and below it a
//! title, the text and the keys. Pure: it only draws into the frame it is given (tested on
//! ratatui's `TestBackend`). Every page returns the first row below its content, where the
//! padlock may live.

#![allow(
    clippy::arithmetic_side_effects,
    reason = "rows and columns of a window: small u16, subtracted with saturating_sub"
)]

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::menu::{command_line, Menu, Privilege, ENTRIES};
use crate::report::Report;
use crate::slats;
use crate::style::{Look, BLUE, TRACK};

/// Width of the title column of the list.
const TITLE_WIDTH: usize = 26;
/// Columns of the logo.
const LOGO_COLS: u16 = 76;
/// Rows of a usual page, as in `setup.sh`: the logo leaves them free.
const TEXT_ROWS: u16 = 18;
/// Text before the field of the password.
pub const PASSWORD: &str = "Password: ";

/// Where things are in the window. Rows and columns count from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    /// Rows of the window.
    pub rows: u16,
    /// Columns of the window.
    pub cols: u16,
    /// Rows of the band.
    pub head: u16,
    /// Size of a pixel of the logo; 0 when the band is a line of text.
    pub scale: u16,
    /// First column of the page.
    pub left: u16,
    /// Its columns.
    pub width: u16,
    /// Its first row.
    pub top: u16,
}

/// The layout of `setup.sh`: the largest logo that leaves room for the page, the page as wide as the
/// logo, and a third of the free rows above the page.
pub fn measure(area: Rect, look: Look) -> Page {
    let (rows, cols) = (area.height, area.width);
    let mut page = Page {
        rows,
        cols,
        head: 1,
        scale: 0,
        left: 0,
        width: cols.saturating_sub(4).clamp(1, LOGO_COLS),
        top: 0,
    };
    if let Some(scale) = [2, 1].into_iter().find(|scale| {
        look.coloured()
            && cols >= LOGO_COLS * scale + 4
            && rows >= (20 * scale).max(TEXT_ROWS + 6 * scale)
    }) {
        page.scale = scale;
        page.width = LOGO_COLS * scale;
        page.head = 6 * scale;
    }
    page.left = cols.saturating_sub(page.width) / 2;
    page.top = page.head + 1 + (rows.saturating_sub(page.head + TEXT_ROWS) / 3).min(4);
    page
}

/// Writes `line` on row `row` of the page, cut at its width.
fn put(buf: &mut Buffer, page: &Page, row: u16, line: &Line<'_>) {
    if row < page.rows {
        let width = page.width.min(page.cols.saturating_sub(page.left));
        buf.set_line(page.left, row, line, width);
    }
}

/// The empty page below its band.
fn sheet(frame: &mut Frame<'_>, look: Look) -> Page {
    let area = frame.area();
    let page = measure(area, look);
    let buf = frame.buffer_mut();
    buf.set_style(area, look.page());
    if page.scale > 0 {
        slats::band(buf, &page, look);
    } else {
        buf.set_style(Rect { height: 1, ..area }.intersection(area), look.band());
        put(buf, &page, 0, &Line::from("soos"));
    }
    page
}

fn bold(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), Style::new().add_modifier(Modifier::BOLD))
}

/// `key  What it does`, for each pair.
fn keys(look: Look, pairs: &[(&'static str, &'static str)]) -> Line<'static> {
    let mut spans = Vec::new();
    for (key, what) in pairs {
        spans.push(Span::styled(*key, look.accent()));
        spans.push(Span::styled(format!("  {what}    "), look.dim()));
    }
    Line::from(spans)
}

fn arrows(look: Look) -> &'static str {
    look.sign("↑↓", "Up/Down")
}

/// Words of `text` in rows of at most `width` characters.
fn wrap(text: &str, width: u16) -> Vec<String> {
    let mut rows = vec![String::new()];
    for word in text.split_whitespace() {
        let full = rows.last().is_some_and(|row| {
            !row.is_empty() && row.chars().count() + word.chars().count() >= usize::from(width)
        });
        if full {
            rows.push(String::new());
        }
        if let Some(row) = rows.last_mut() {
            if !row.is_empty() {
                row.push(' ');
            }
            row.push_str(word);
        }
    }
    rows
}

/// The menu in plain text.
pub fn render(frame: &mut Frame<'_>, menu: &Menu) {
    render_menu(frame, menu, Look::Plain);
}

/// The menu, or its notice when it has one.
pub fn render_menu(frame: &mut Frame<'_>, menu: &Menu, look: Look) -> u16 {
    let page = sheet(frame, look);
    if let Some(notice) = menu.notice() {
        return render_notice(frame, &page, menu, notice, look);
    }
    let buf = frame.buffer_mut();
    let room = page.rows.saturating_sub(page.top);
    // In a very small window the list takes the place of the title and of the keys.
    let (first_row, visible) = if room >= 5 {
        put(
            buf,
            &page,
            page.top,
            &Line::from(bold("What do you want to do?")),
        );
        (page.top + 2, room - 4)
    } else {
        let start = page.rows.saturating_sub(1).min(1);
        (start, page.rows.saturating_sub(start))
    };
    let visible = usize::from(visible).clamp(1, ENTRIES.len());
    // The chosen entry is always drawn (F-061 of GitHub #965).
    let first = menu
        .selected()
        .saturating_sub(visible / 2)
        .min(ENTRIES.len().saturating_sub(visible));
    let mut row = first_row;
    for (i, entry) in ENTRIES.iter().enumerate().skip(first).take(visible) {
        let who = match entry.privilege {
            Privilege::Root => " (root)",
            Privilege::User if menu.is_root() => " (your user, not root)",
            Privilege::User | Privilege::AnyUser => "",
        };
        let chosen = i == menu.selected();
        let sign = if chosen { look.sign("›", ">") } else { " " };
        let title = format!(" {sign} {:<TITLE_WIDTH$}", entry.title);
        let command = format!("{:<120}", command_line(entry) + who);
        let line = if chosen {
            Line::from(vec![
                Span::styled(title, look.pick()),
                Span::styled(
                    command,
                    look.pick()
                        .remove_modifier(Modifier::BOLD)
                        .patch(look.pick_dim()),
                ),
            ])
        } else {
            Line::from(vec![Span::raw(title), Span::styled(command, look.dim())]).style(look.rest())
        };
        put(buf, &page, row, &line);
        row += 1;
    }
    if room >= 5 {
        let mut line = keys(
            look,
            &[(arrows(look), "Choose"), ("Enter", "Open"), ("q", "Quit")],
        );
        if visible < ENTRIES.len() {
            line.push_span(Span::styled(
                format!("{} of {}", menu.selected() + 1, ENTRIES.len()),
                look.dim(),
            ));
        }
        put(buf, &page, row + 1, &line);
        row += 2;
    }
    row
}

fn render_notice(frame: &mut Frame<'_>, page: &Page, menu: &Menu, notice: &str, look: Look) -> u16 {
    let buf = frame.buffer_mut();
    let title = ENTRIES.get(menu.selected()).map_or("", |e| e.title);
    put(buf, page, page.top, &Line::from(bold(title)));
    let mut row = page.top + 2;
    // The command after the last `: ` keeps a row of its own, to be copied.
    let (text, command) = notice.rsplit_once(": ").unwrap_or((notice, ""));
    for part in wrap(text, page.width) {
        put(buf, page, row, &Line::from(part));
        row += 1;
    }
    if !command.is_empty() {
        put(buf, page, row + 1, &Line::from(bold(command)));
        row += 2;
    }
    put(
        buf,
        page,
        row + 1,
        &keys(look, &[("Enter", "Back to the menu")]),
    );
    row + 2
}

/// The page while a program runs, at the step `tick`: a light passes along its line.
pub fn render_running(
    frame: &mut Frame<'_>,
    title: &str,
    command: &str,
    tick: u16,
    look: Look,
) -> u16 {
    let page = sheet(frame, look);
    let buf = frame.buffer_mut();
    put(buf, &page, page.top, &Line::from(bold(title)));
    put(
        buf,
        &page,
        page.top + 2,
        &Line::styled(command.to_string(), look.dim()),
    );
    let head = tick.wrapping_mul(2) % (page.width + 16);
    let bar: Vec<Span<'_>> = (0..page.width)
        .map(|x| {
            if x < head && head - x <= 16 {
                Span::styled(look.sign("━", "#"), look.accent().fg(look.colour(BLUE)))
            } else {
                Span::styled(look.sign("━", "-"), Style::new().fg(look.colour(TRACK)))
            }
        })
        .collect();
    put(buf, &page, page.top + 4, &Line::from(bar));
    put(buf, &page, page.top + 6, &keys(look, &[("Ctrl-C", "Stop")]));
    page.top + 7
}

/// The head of the page of a program that talks: its text goes below, from the row returned.
pub fn render_live(frame: &mut Frame<'_>, title: &str, command: &str, look: Look) -> u16 {
    let page = sheet(frame, look);
    let buf = frame.buffer_mut();
    put(buf, &page, page.top, &Line::from(bold(title)));
    let mut line = Line::styled(format!("{command}    "), look.dim());
    line.push_span(Span::styled("Ctrl-C", look.accent()));
    line.push_span(Span::raw("  Stop"));
    put(buf, &page, page.top + 2, &line);
    page.top + 4
}

/// The page of a finished program.
pub fn render_report(frame: &mut Frame<'_>, report: &mut Report, look: Look) -> u16 {
    let page = sheet(frame, look);
    let buf = frame.buffer_mut();
    let mark = if report.good {
        Span::styled(look.sign("✓", "*"), look.good())
    } else {
        Span::styled(look.sign("✗", "x"), look.bad())
    };
    let title = Line::from(vec![mark, Span::raw("  "), bold(&report.title)]);
    put(buf, &page, page.top, &title);
    put(
        buf,
        &page,
        page.top + 2,
        &Line::styled(report.note.clone(), look.dim()),
    );
    let rows = report.rows(usize::from(page.width.saturating_sub(3)));
    let visible = usize::from(page.rows.saturating_sub(page.top + 6)).clamp(1, rows.len().max(1));
    let last = rows.len().saturating_sub(visible);
    report.first = report.first.min(last);
    let mut row = page.top + 4;
    for text in rows.iter().skip(report.first).take(visible) {
        let mut line = text.line(look);
        line.spans.insert(0, Span::raw("   "));
        put(buf, &page, row, &line);
        row += 1;
    }
    let mut line = if last > 0 {
        keys(
            look,
            &[(arrows(look), "Scroll"), ("Enter", "Back to the menu")],
        )
    } else {
        keys(look, &[("Enter", "Back to the menu")])
    };
    if last > 0 {
        line.push_span(Span::styled(
            format!(
                "{}-{} of {}",
                report.first + 1,
                report.first + visible,
                rows.len()
            ),
            look.dim(),
        ));
    }
    put(buf, &page, row + 1, &line);
    row + 2
}

/// The page of the password. Returns the row where `sudo` writes [`PASSWORD`] and reads.
pub fn render_password(frame: &mut Frame<'_>, title: &str, command: &str, look: Look) -> u16 {
    let page = sheet(frame, look);
    let buf = frame.buffer_mut();
    put(buf, &page, page.top, &Line::from(bold("Your password")));
    let mut row = page.top + 2;
    let text = format!(
        "\"{title}\" needs administrator rights. Type the password of this account, then Enter. It is not shown."
    );
    for part in wrap(&text, page.width) {
        put(buf, &page, row, &Line::from(part));
        row += 1;
    }
    put(
        buf,
        &page,
        row + 1,
        &Line::styled(command.to_string(), look.dim()),
    );
    let row = (row + 3).min(page.rows.saturating_sub(1));
    let field = " ".repeat(usize::from(page.width).saturating_sub(PASSWORD.len()));
    let line = Line::from(vec![Span::raw(PASSWORD), Span::styled(field, look.rest())]);
    put(buf, &page, row, &line);
    row
}
