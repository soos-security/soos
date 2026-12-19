//! `soos-admin absence-lock on|off`: the only writer of the `[presence] absence_lock*` keys of
//! `daemon.toml` (GitHub #811, ADR 2026-12-12 "Presence Absence Lock (Maximum Security Mode)",
//! amendment of 2026-12-18), used by `scripts/setup.sh --absence-lock`.
//!
//! The command edits only a managed block, delimited by [`ABSENCE_LOCK_BLOCK_BEGIN`] and
//! [`ABSENCE_LOCK_BLOCK_END`]: right after an existing plain `[presence]` header line (keys
//! only), or appended with its own `[presence]` header when the file has no `[presence]` table.
//! `on` without a delay writes only `absence_lock = "on"`, so soos-daemon's default delay
//! applies; a delay is checked against the range mirrored in [`crate::presence_mode`] (pinned
//! equal to soos-daemon's by `soos-invariants::absence_lock_contract`). `off` removes the block
//! (soos-daemon's default is off), which restores the earlier bytes except for a final newline
//! that `on` added to a file without one. Every result must read back as the request with every other
//! key unchanged; otherwise nothing is written. Errors name keys and paths, never a raw value of
//! the file.

use std::path::Path;

use crate::config_write::{read_original, replace_file, strip_managed_block};
use crate::error::AdminCliError;
use crate::presence_mode::{
    parse_absence_lock, AbsenceLockSettings, ABSENCE_LOCK_MAX_DELAY_S, ABSENCE_LOCK_MIN_DELAY_S,
};

/// First line of the managed block.
pub const ABSENCE_LOCK_BLOCK_BEGIN: &str = "# BEGIN soos-admin presence.absence_lock";
/// Last line of the managed block.
pub const ABSENCE_LOCK_BLOCK_END: &str = "# END soos-admin presence.absence_lock";
/// The configuration file soos-daemon reads.
pub const DEFAULT_DAEMON_CONFIG: &str = soos_camera_v4l::daemon_config::DEFAULT_DAEMON_CONFIG_PATH;

/// The mode requested on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbsenceLockRequest {
    /// `absence_lock = "on"`; `delay_s: None` keeps soos-daemon's default delay.
    On {
        /// `absence_lock_delay_s`, when given.
        delay_s: Option<u64>,
    },
    /// Remove the managed block (soos-daemon's default is off).
    Off,
}

/// How the file was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbsenceLockOutcome {
    /// Already as requested: not rewritten.
    Unchanged,
    /// The managed block was added, replaced or removed.
    Updated,
    /// The file did not exist and was created (mode 0644).
    Created,
}

fn absence_error(message: impl Into<String>) -> AdminCliError {
    AdminCliError::AbsenceLock(message.into())
}

/// The settings soos-daemon would apply for `request`, its default delay taken from the
/// mirrored reader (never a copy of the default).
fn expected_settings(request: AbsenceLockRequest) -> Option<AbsenceLockSettings> {
    let default = parse_absence_lock("")?;
    Some(match request {
        AbsenceLockRequest::Off => AbsenceLockSettings {
            on: false,
            delay_s: default.delay_s,
        },
        AbsenceLockRequest::On { delay_s } => AbsenceLockSettings {
            on: true,
            delay_s: delay_s.unwrap_or(default.delay_s),
        },
    })
}

/// Whether `line` is a plain `[presence]` table header, optionally followed by a comment.
pub(crate) fn is_presence_header(line: &str) -> bool {
    line.trim()
        .strip_prefix("[presence]")
        .is_some_and(|rest| rest.trim().is_empty() || rest.trim_start().starts_with('#'))
}

/// Every key of `root` except the two absence lock keys (an emptied `[presence]` dropped).
fn without_absence_keys(mut root: toml::Table) -> toml::Table {
    if let Some(toml::Value::Table(presence)) = root.get_mut("presence") {
        presence.remove("absence_lock");
        presence.remove("absence_lock_delay_s");
        if presence.is_empty() {
            root.remove("presence");
        }
    }
    root
}

/// The new text of a `daemon.toml` whose current text is `original`, for `request`; `None`
/// when the file already says what is requested.
///
/// # Errors
///
/// [`AdminCliError::AbsenceLock`] when the delay is outside the daemon's range, the markers are
/// unbalanced or repeated, the text is not TOML, the keys are set by hand outside the block with
/// other values, `[presence]` is defined other than by a plain header line, `on` meets
/// `[presence] enabled = false`, the experimental sonar is on and the request changes the file
/// (GitHub #819 PR 4), or the result would not read back as the request with every other key
/// unchanged.
pub fn render_absence_lock(
    original: &str,
    request: AbsenceLockRequest,
) -> Result<Option<String>, AdminCliError> {
    if let AbsenceLockRequest::On { delay_s: Some(d) } = request {
        if !(ABSENCE_LOCK_MIN_DELAY_S..=ABSENCE_LOCK_MAX_DELAY_S).contains(&d) {
            return Err(absence_error(format!(
                "--delay-s must be within {ABSENCE_LOCK_MIN_DELAY_S} to \
                 {ABSENCE_LOCK_MAX_DELAY_S} seconds"
            )));
        }
    }
    let expected = expected_settings(request)
        .ok_or_else(|| absence_error("the daemon defaults do not parse"))?;
    // GitHub #819 PR 4: the sonar needs the watch (soos-daemon refuses `sonar_enabled = true`
    // without it), and its block may sit after the `[presence]` header of this block; while it
    // is on, the file is left as it is when it already says what is requested, and any change
    // waits until the sonar is off.
    if crate::sonar_config::sonar_is_on(original) {
        if parse_absence_lock(original) == Some(expected) {
            return Ok(None);
        }
        return Err(absence_error(
            "the experimental sonar is on ([presence] sonar_enabled); turn it off first with \
             soos-admin sonar off",
        ));
    }
    let stripped = strip_managed_block(original, ABSENCE_LOCK_BLOCK_BEGIN, ABSENCE_LOCK_BLOCK_END)
        .ok_or_else(|| {
            absence_error(
                "the managed [presence] absence_lock block markers are unbalanced or repeated; \
                 fix the file by hand",
            )
        })?;
    let root: toml::Table = stripped.parse().map_err(|_| {
        absence_error("the configuration does not parse as TOML; fix it before changing the mode")
    })?;
    let presence = root.get("presence");
    let by_hand = presence
        .and_then(toml::Value::as_table)
        .is_some_and(|t| t.contains_key("absence_lock") || t.contains_key("absence_lock_delay_s"));
    if by_hand {
        let current = parse_absence_lock(original);
        let same = match (current, request) {
            (Some(c), AbsenceLockRequest::Off) => !c.on,
            (Some(c), AbsenceLockRequest::On { .. }) => c == expected,
            (None, _) => false,
        };
        if same && stripped == original {
            return Ok(None);
        }
        return Err(absence_error(
            "[presence] absence_lock or absence_lock_delay_s is set outside the managed block \
             with other settings; edit them there by hand",
        ));
    }
    let text = match request {
        AbsenceLockRequest::Off => stripped.clone(),
        AbsenceLockRequest::On { delay_s } => {
            if presence
                .and_then(toml::Value::as_table)
                .and_then(|t| t.get("enabled"))
                .and_then(toml::Value::as_bool)
                == Some(false)
            {
                return Err(absence_error(
                    "[presence] enabled = false: the absence lock needs presence enabled",
                ));
            }
            let mut block = format!("{ABSENCE_LOCK_BLOCK_BEGIN}\n");
            let keys = match delay_s {
                Some(d) => format!("absence_lock = \"on\"\nabsence_lock_delay_s = {d}\n"),
                None => "absence_lock = \"on\"\n".to_string(),
            };
            if presence.is_some() {
                block.push_str(&keys);
                block.push_str(ABSENCE_LOCK_BLOCK_END);
                block.push('\n');
                insert_after_presence_header(&stripped, &block)?
            } else {
                block.push_str("[presence]\n");
                block.push_str(&keys);
                block.push_str(ABSENCE_LOCK_BLOCK_END);
                block.push('\n');
                let mut text = stripped.clone();
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&block);
                text
            }
        }
    };
    let reread: Option<toml::Table> = text.parse().ok();
    let keeps_the_rest = reread.map(without_absence_keys) == Some(without_absence_keys(root));
    let reads_back = parse_absence_lock(&text).is_some_and(|s| match request {
        AbsenceLockRequest::Off => !s.on,
        AbsenceLockRequest::On { .. } => s == expected,
    });
    if !keeps_the_rest || !reads_back {
        return Err(absence_error(
            "the updated configuration would not load as requested in soos-daemon; nothing was \
             written",
        ));
    }
    Ok((text != original).then_some(text))
}

/// `text` with `block` inserted right after its single plain `[presence]` header line.
fn insert_after_presence_header(text: &str, block: &str) -> Result<String, AdminCliError> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let headers: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| is_presence_header(l))
        .map(|(i, _)| i)
        .collect();
    let [at] = headers.as_slice() else {
        return Err(absence_error(
            "[presence] is not defined by one plain `[presence]` header line (inline table or \
             dotted keys); add the keys by hand",
        ));
    };
    let mut out = String::with_capacity(text.len().saturating_add(block.len()).saturating_add(1));
    for (i, line) in lines.iter().enumerate() {
        out.push_str(line);
        if i == *at {
            if !line.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(block);
        }
    }
    Ok(out)
}

/// Sets the mode in `config_path`: reads it without following a symbolic link (bounded),
/// renders the managed block with [`render_absence_lock`] and replaces the file atomically
/// (mode kept, 0644 for a new file). `off` on a missing file creates nothing.
///
/// # Errors
///
/// [`AdminCliError::AbsenceLock`]; the file is then unchanged.
pub fn write_absence_lock(
    config_path: &Path,
    request: AbsenceLockRequest,
) -> Result<AbsenceLockOutcome, AdminCliError> {
    let original = read_original(config_path, AdminCliError::AbsenceLock)?;
    let current = original.as_ref().map_or("", |o| o.text.as_str());
    let Some(text) = render_absence_lock(current, request)? else {
        return Ok(AbsenceLockOutcome::Unchanged);
    };
    replace_file(
        config_path,
        &text,
        original.as_ref(),
        AdminCliError::AbsenceLock,
    )?;
    Ok(if original.is_some() {
        AbsenceLockOutcome::Updated
    } else {
        AbsenceLockOutcome::Created
    })
}
