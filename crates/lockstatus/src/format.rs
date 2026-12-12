//! Output renderings of a [`LockView`] for the screen lockers.
//!
//! Every string is Pango-markup safe (no `<`, `>` or `&`): hyprlock renders label text as Pango
//! markup.

use crate::motion::{MotionPrefs, T_PENDING_MS};
use crate::view::{LockView, Presented};

/// `--once` output formats (JSON exists only in `--watch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OutputFormat {
    /// Words only (empty while idle).
    Text,
    /// One glyph.
    Glyph,
    /// Glyph and words.
    Label,
}

/// Words while scanning.
pub const SCANNING_TEXT: &str = "Scanning";
/// Words after a failed scan.
pub const NOT_RECOGNIZED_TEXT: &str = "Not recognized";
/// Words while a presence scan waits for the double-blink intent gesture (GitHub #680).
pub const AWAITING_INTENT_TEXT: &str = "Blink twice to unlock";
/// Words while idle (also every transport error): none.
pub const IDLE_TEXT: &str = "";
/// Four-pointed star (brand mark).
pub const IDLE_GLYPH: &str = "\u{2726}";
/// Quarter arcs stepped one per `T_PENDING_MS` while scanning.
pub const SCANNING_GLYPHS: [&str; 4] = ["\u{25DC}", "\u{25DD}", "\u{25DE}", "\u{25DF}"];
/// Static scanning glyph under reduced motion.
pub const SCANNING_STATIC_GLYPH: &str = "\u{25CC}";
/// Glyph after a failed scan.
pub const NOT_RECOGNIZED_GLYPH: &str = "\u{2715}";
/// Words while a `soos-remote` live camera view is served (GitHub #763).
pub const REMOTE_VIEW_TEXT: &str = "Remote camera view";
/// Glyph while a `soos-remote` live camera view is served (fisheye).
pub const REMOTE_VIEW_GLYPH: &str = "\u{25C9}";
/// Separator between the scan rendering and the remote view rendering.
pub const REMOTE_VIEW_SEPARATOR: &str = "  ";

/// Words of a presented state.
#[must_use]
pub fn text(presented: Presented) -> &'static str {
    match presented {
        Presented::Idle => IDLE_TEXT,
        Presented::Scanning => SCANNING_TEXT,
        Presented::NotRecognized => NOT_RECOGNIZED_TEXT,
        Presented::AwaitingIntent => AWAITING_INTENT_TEXT,
    }
}

/// Glyph of a presented state; `now_ms` is `CLOCK_MONOTONIC` in milliseconds. The intent prompt
/// (GitHub #680) is a running scan and turns like `Scanning`.
#[must_use]
pub fn glyph(presented: Presented, now_ms: u64, prefs: MotionPrefs) -> &'static str {
    match presented {
        Presented::Idle => IDLE_GLYPH,
        Presented::NotRecognized => NOT_RECOGNIZED_GLYPH,
        Presented::Scanning | Presented::AwaitingIntent if prefs.reduced => SCANNING_STATIC_GLYPH,
        Presented::Scanning | Presented::AwaitingIntent => {
            let quarters = now_ms / T_PENDING_MS;
            let index = usize::try_from(quarters % 4).unwrap_or(0);
            SCANNING_GLYPHS
                .get(index)
                .copied()
                .unwrap_or(SCANNING_STATIC_GLYPH)
        }
    }
}

/// The glyph alone when the words are empty, else the glyph, two spaces and the words.
#[must_use]
pub fn label(presented: Presented, now_ms: u64, prefs: MotionPrefs) -> String {
    let mark = glyph(presented, now_ms, prefs);
    let words = text(presented);
    if words.is_empty() {
        mark.to_string()
    } else {
        format!("{mark}  {words}")
    }
}

/// One `--watch` JSON object (no newline): the presented state, whether the daemon answered and
/// the transition counter.
///
/// The remote view flag (GitHub #763) is not part of this line: the GNOME Shell extension
/// accepts exactly these three keys. A consumer that reads the flag asks for
/// [`json_with_remote_view`] with `--watch --remote-view` (ADR 2026-12-12 "On-Screen Remote View
/// Indicator").
#[must_use]
pub fn json(view: &LockView) -> String {
    let state = match view.presented() {
        Presented::Idle => "idle",
        Presented::Scanning => "scanning",
        Presented::NotRecognized => "not_recognized",
        Presented::AwaitingIntent => "awaiting_intent",
    };
    format!(
        "{{\"state\":\"{state}\",\"available\":{},\"sequence\":{}}}",
        view.available(),
        view.sequence
    )
}

/// One `--watch --remote-view` JSON object (no newline): the [`json`] keys followed by
/// `remote_view` (GitHub #763), always present; `false` whenever the daemon did not answer.
#[must_use]
pub fn json_with_remote_view(view: &LockView) -> String {
    let base = json(view);
    let head = base.strip_suffix('}').unwrap_or(&base);
    format!("{head},\"remote_view\":{}}}", view.remote_view)
}

/// The exact `--once` stdout bytes (no trailing newline). While a remote camera view is served
/// (GitHub #763) the remote view rendering of the same format follows the scan rendering after
/// [`REMOTE_VIEW_SEPARATOR`] (alone when the scan rendering is empty).
#[must_use]
pub fn once_output(
    format: OutputFormat,
    view: &LockView,
    now_ms: u64,
    prefs: MotionPrefs,
) -> String {
    let presented = view.presented();
    let scan = match format {
        OutputFormat::Text => text(presented).to_string(),
        OutputFormat::Glyph => glyph(presented, now_ms, prefs).to_string(),
        OutputFormat::Label => label(presented, now_ms, prefs),
    };
    if !view.remote_view {
        return scan;
    }
    let remote = match format {
        OutputFormat::Text => REMOTE_VIEW_TEXT.to_string(),
        OutputFormat::Glyph => REMOTE_VIEW_GLYPH.to_string(),
        OutputFormat::Label => format!("{REMOTE_VIEW_GLYPH}  {REMOTE_VIEW_TEXT}"),
    };
    if scan.is_empty() {
        remote
    } else {
        format!("{scan}{REMOTE_VIEW_SEPARATOR}{remote}")
    }
}

/// One `--watch` line (no newline) for `options` (GitHub #743 part 4): the [`json`] keys, then
/// `remote_view` when `options.remote_view`, then `alarm` when `options.alarm`; `alarm` is
/// ignored unless `options.alarm`, so without it the line is [`json`] /
/// [`json_with_remote_view`] byte for byte (the GNOME Shell extension's exact key contract).
#[must_use]
pub fn json_with_options(
    view: &LockView,
    options: crate::poll::WatchOptions,
    alarm: bool,
) -> String {
    let base = if options.remote_view {
        json_with_remote_view(view)
    } else {
        json(view)
    };
    if !options.alarm {
        return base;
    }
    let head = base.strip_suffix('}').unwrap_or(&base);
    format!("{head},\"alarm\":{alarm}}}")
}
