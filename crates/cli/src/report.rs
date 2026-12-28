//! What a program wrote, as a page. The text of a program is not trusted: [`Captured`] bounds it,
//! [`clean`] drops what could drive the terminal, and only then is it shown.

use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::input::Key;
use crate::style::Look;

/// Bytes of a program's text that are kept.
pub const MAX_CAPTURE: usize = 256 * 1024;

/// Text without control characters (a new line stays, a tab is four spaces), terminal sequences or
/// marks that change the direction or the place of what follows.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => out.push('\n'),
            '\t' => out.push_str("    "),
            '\u{1b}' if chars.next_if_eq(&'[').is_some() => {
                // Up to its last byte.
                while chars
                    .next()
                    .is_some_and(|c| c != '\n' && !('\u{40}'..='\u{7e}').contains(&c))
                {
                }
            }
            '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{061c}'
            | '\u{feff}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// The text of a program as it comes: at most [`MAX_CAPTURE`] bytes, never cut inside a character.
#[derive(Debug, Default)]
pub struct Captured {
    text: String,
    split: Vec<u8>,
    full: bool,
}

impl Captured {
    /// Adds `bytes`; returns their text.
    pub fn push(&mut self, bytes: &[u8]) -> String {
        self.split.extend_from_slice(bytes);
        let whole = match self.split.utf8_chunks().last() {
            // At most three bytes can be the start of a character that is not whole yet.
            Some(chunk) if !chunk.invalid().is_empty() && starts_character(chunk.invalid()) => {
                self.split.len().saturating_sub(chunk.invalid().len())
            }
            _ => self.split.len(),
        };
        let rest = self.split.split_off(whole);
        let text = String::from_utf8_lossy(&self.split).into_owned();
        self.split = rest;
        if self.text.len().saturating_add(text.len()) <= MAX_CAPTURE {
            if !self.full {
                self.text.push_str(&text);
            }
        } else if !self.full {
            self.full = true;
            self.text.push_str("\n(the rest is not shown)\n");
        }
        text
    }

    /// The question that ends the text is answered: what follows is on a new line.
    pub fn answered(&mut self) {
        if !self.full {
            self.text.push('\n');
        }
    }

    /// What was kept.
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// True when `bytes`, which are not a character, could become one with more.
fn starts_character(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_err_and(|e| e.error_len().is_none())
}

/// One row of the page: a label and what follows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    label: String,
    value: String,
}

impl Row {
    /// The whole row.
    pub fn text(&self) -> String {
        format!("{}{}", self.label, self.value)
    }

    /// The row in colours. The words of `soos-admin status` have theirs.
    pub fn line(&self, look: Look) -> Line<'static> {
        let style = match self.value.trim() {
            "READY" | "VERIFIED" | "LOCKED" | "HEALTHY" | "active (running)" => look.good(),
            "OFFLINE" | "UNVERIFIED" | "UNHEALTHY" => look.bad(),
            _ => Style::new(),
        };
        Line::from(vec![
            Span::styled(self.label.clone(), look.dim()),
            Span::styled(self.value.clone(), style),
        ])
    }
}

/// `Label:` and the value after it, when the line reads so.
fn split_label(line: &str) -> (&str, &str) {
    let Some((label, value)) = line
        .find(':')
        .and_then(|at| at.checked_add(1))
        .and_then(|at| line.split_at_checked(at))
    else {
        return ("", line);
    };
    let named = label
        .trim_start()
        .starts_with(|c: char| c.is_ascii_alphabetic())
        && label
            .chars()
            .all(|c| c.is_ascii_alphabetic() || " _-:".contains(c));
    if named && value.starts_with(' ') && !value.trim().is_empty() {
        (label, value)
    } else {
        ("", line)
    }
}

/// `====` or `----` over the width of a report.
fn is_rule(line: &str) -> bool {
    let line = line.trim();
    line.len() >= 8 && (line.bytes().all(|b| b == b'=') || line.bytes().all(|b| b == b'-'))
}

/// The page of a finished program.
#[derive(Debug, Clone)]
pub struct Report {
    /// What was run, as the menu names it.
    pub title: String,
    /// The command, or how it ended.
    pub note: String,
    /// It ended with 0.
    pub good: bool,
    lines: Vec<String>,
    /// First row shown. `render_report` keeps it inside the text.
    pub first: usize,
}

impl Report {
    /// The page for `text`, which is cleaned here. Rules become blank lines, and the heading
    /// between the first two is dropped: the page has a title.
    pub fn new(title: &str, note: String, good: bool, text: &str) -> Self {
        let text = clean(text);
        let mut raw: Vec<&str> = text
            .lines()
            .map(str::trim_end)
            .skip_while(|line| line.is_empty())
            .collect();
        if let [first, _, third, ..] = raw.as_slice() {
            if is_rule(first) && is_rule(third) {
                raw.drain(..3);
            }
        }
        let mut lines: Vec<String> = Vec::new();
        for line in raw {
            let line = if is_rule(line) { "" } else { line };
            if !line.is_empty() || lines.last().is_some_and(|l| !l.is_empty()) {
                lines.push(line.to_string());
            }
        }
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        if lines.is_empty() {
            lines.push("It wrote nothing.".to_string());
        }
        Self {
            title: title.to_string(),
            note,
            good,
            lines,
            first: 0,
        }
    }

    /// The rows of the text, at most `width` characters each.
    // shortcut: one character is one cell; a wide one is cut at the edge of the page. Needs
    // `unicode-width` if a program starts to write such text.
    pub fn rows(&self, width: usize) -> Vec<Row> {
        let width = width.max(8);
        let mut rows = Vec::new();
        for line in &self.lines {
            let (label, value) = match split_label(line) {
                (label, _) if label.chars().count() >= width => ("", line.as_str()),
                parts => parts,
            };
            let mut value = value.chars();
            rows.push(Row {
                label: label.to_string(),
                value: value
                    .by_ref()
                    .take(width.saturating_sub(label.chars().count()))
                    .collect(),
            });
            while !value.as_str().is_empty() {
                let more = value.by_ref().take(width.saturating_sub(2));
                rows.push(Row {
                    label: String::new(),
                    value: "  ".chars().chain(more).collect(),
                });
            }
        }
        rows
    }

    /// Up and Down move the text.
    pub fn scroll(&mut self, key: Key) {
        match key {
            Key::Up => self.first = self.first.saturating_sub(1),
            Key::Down => self.first = self.first.saturating_add(1),
            _ => {}
        }
    }

    /// Shows the end of the text.
    pub fn to_end(&mut self) {
        self.first = usize::MAX;
    }
}

/// Places the text of a running program in the column of the page, for a terminal that scrolls it.
#[derive(Debug)]
pub struct LiveText {
    left: u16,
    width: usize,
    /// Characters on the open line; `None` when no line is open.
    at: Option<usize>,
}

impl LiveText {
    /// Text after `left` columns, at most `width` characters in a row.
    pub fn new(left: u16, width: u16) -> Self {
        Self {
            left,
            width: usize::from(width).max(1),
            at: None,
        }
    }

    /// True while the last line has no end: it may be a question.
    pub fn open(&self) -> bool {
        self.at.is_some()
    }

    /// Moves to the first column of the page.
    pub fn margin(&self) -> String {
        format!("\x1b[{}G", self.left.saturating_add(1))
    }

    /// What to write for `text`, which is cleaned here. `answered`: the user ended the open line.
    pub fn feed(&mut self, text: &str, answered: bool) -> String {
        if answered {
            self.at = None;
        }
        let mut out = String::new();
        for c in clean(text).chars() {
            if c == '\n' {
                out.push_str("\r\n");
                self.at = None;
                continue;
            }
            if self.at == Some(self.width) {
                out.push_str("\r\n");
                self.at = None;
            }
            if self.at.is_none() {
                out.push_str(&self.margin());
            }
            out.push(c);
            self.at = Some(self.at.unwrap_or(0).saturating_add(1));
        }
        out
    }
}
