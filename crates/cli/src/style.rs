//! The colours of `./setup.sh`, which are those of the desktop app (`crates/gui/src/theme.rs`),
//! in what the terminal can show.

use ratatui::crossterm::style::{available_color_count, Colored};
use ratatui::style::{Color, Modifier, Style};

/// How much of the design the terminal can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// ASCII in the colours of the terminal: fewer than 256 colours, or `NO_COLOR`.
    Plain,
    /// The nearest of the 256 colours.
    Indexed,
    /// True colour.
    Rgb,
}

/// A colour: the nearest of the 256, then red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tone(u8, u8, u8, u8);

/// The band, the choice and the keys.
pub const BLUE: Tone = Tone(25, 0, 71, 187);
/// The page.
pub const PALE: Tone = Tone(255, 237, 241, 255);
/// The shackle and the keyhole of the padlock.
pub const PINK: Tone = Tone(176, 229, 155, 220);
/// The eyes of the padlock.
pub const WHITE: Tone = Tone(231, 255, 255, 255);
/// Its eyes and its breath when it sleeps.
pub const DOZE: Tone = Tone(69, 96, 136, 230);
/// The rows of a list, and a line that waits.
pub const TRACK: Tone = Tone(189, 220, 228, 252);
const INK: Tone = Tone(234, 16, 24, 32);
const MUTED: Tone = Tone(241, 90, 98, 112);
const SOFT: Tone = Tone(189, 201, 214, 250);
const GOOD: Tone = Tone(22, 20, 108, 42);
const BAD: Tone = Tone(88, 138, 20, 38);

impl Look {
    /// The look of this terminal, as crossterm sees it (`COLORTERM`, `TERM`, `NO_COLOR`).
    pub fn detect() -> Self {
        Self::of(available_color_count(), Colored::ansi_color_disabled())
    }

    /// The look for a number of colours; `disabled`: the user wants none.
    pub const fn of(colours: u16, disabled: bool) -> Self {
        match colours {
            _ if disabled => Look::Plain,
            u16::MAX => Look::Rgb,
            256.. => Look::Indexed,
            _ => Look::Plain,
        }
    }

    /// True when the page is drawn in the colours of soos.
    pub fn coloured(self) -> bool {
        self != Look::Plain
    }

    /// The colour `tone`; the terminal's own when plain.
    pub const fn colour(self, tone: Tone) -> Color {
        match self {
            Look::Plain => Color::Reset,
            Look::Indexed => Color::Indexed(tone.0),
            Look::Rgb => Color::Rgb(tone.1, tone.2, tone.3),
        }
    }

    fn ink(self, tone: Tone, plain: Color) -> Style {
        Style::new().fg(if self.coloured() {
            self.colour(tone)
        } else {
            plain
        })
    }

    /// The page and its text.
    pub fn page(self) -> Style {
        Style::new().fg(self.colour(INK)).bg(self.colour(PALE))
    }

    /// The sequence that starts the text of the page, for what is written outside ratatui.
    pub fn page_sequence(self) -> String {
        self.sequence(INK, PALE)
    }

    /// The same on the field of the password.
    pub fn field_sequence(self) -> String {
        self.sequence(INK, TRACK)
    }

    fn sequence(self, ink: Tone, back: Tone) -> String {
        match self {
            Look::Plain => "\x1b[0m".to_string(),
            Look::Indexed => format!("\x1b[0;38;5;{};48;5;{}m", ink.0, back.0),
            Look::Rgb => format!(
                "\x1b[0;38;2;{};{};{};48;2;{};{};{}m",
                ink.1, ink.2, ink.3, back.1, back.2, back.3
            ),
        }
    }

    /// Text of less weight.
    pub fn dim(self) -> Style {
        if self.coloured() {
            self.ink(MUTED, Color::Reset)
        } else {
            Style::new().add_modifier(Modifier::DIM)
        }
    }

    /// A key that can be pressed.
    pub fn accent(self) -> Style {
        self.ink(BLUE, Color::Cyan)
    }

    /// What went well.
    pub fn good(self) -> Style {
        self.ink(GOOD, Color::Green)
    }

    /// What did not.
    pub fn bad(self) -> Style {
        self.ink(BAD, Color::Red)
    }

    /// The band without its logo.
    pub fn band(self) -> Style {
        Style::new()
            .fg(self.colour(PALE))
            .bg(self.colour(BLUE))
            .add_modifier(Modifier::BOLD)
    }

    /// The chosen row of a list.
    pub fn pick(self) -> Style {
        if self.coloured() {
            self.band()
        } else {
            self.accent().add_modifier(Modifier::BOLD)
        }
    }

    /// The command on the chosen row.
    pub fn pick_dim(self) -> Style {
        self.ink(SOFT, Color::Cyan)
    }

    /// The other rows of a list, and the field of the password.
    pub fn rest(self) -> Style {
        Style::new().bg(self.colour(TRACK))
    }

    /// `coloured` where the terminal shows the design, else its ASCII form.
    pub fn sign(self, coloured: &'static str, plain: &'static str) -> &'static str {
        if self.coloured() {
            coloured
        } else {
            plain
        }
    }
}
