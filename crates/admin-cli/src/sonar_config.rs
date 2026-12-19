//! `soos-admin sonar on|off` and the `Sonar:` line of `soos-admin status` (GitHub #819 PR 4; ADR
//! 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 4"): the only
//! writer of the `[presence] sonar_enabled` and `sonar_max_unconfirmed_s` keys of `daemon.toml`,
//! used by `scripts/setup.sh --sonar`.
//!
//! The experimental sonar is off by default and acts only inside the absence watch of #811, so
//! `on` is refused unless `[presence] absence_lock = "on"` (soos-daemon refuses to start
//! otherwise). The command edits only a managed block, delimited by [`SONAR_BLOCK_BEGIN`] and
//! [`SONAR_BLOCK_END`], inserted right after the single plain `[presence]` header line (after
//! the end of the absence lock block when that header lies inside it). `on` without a bound
//! writes only `sonar_enabled = true`, so soos-daemon's default bound applies; a bound is
//! checked against the range mirrored from soos-daemon (pinned equal by
//! `soos-invariants::sonar_switch_contract`). `off` removes the block (soos-daemon's default is
//! off). Every result must read back as the request with every other key unchanged; otherwise
//! nothing is written. Errors and the status line name keys and paths, never a raw value of the
//! file, and nothing here touches audio: the helper runs in the owner's session.

use std::path::Path;

use soos_camera_v4l::daemon_config::{read_daemon_config_text, DaemonConfigError};

use crate::absence_lock_config::is_presence_header;
use crate::config_write::{read_original, replace_file, strip_managed_block};
use crate::error::AdminCliError;
use crate::presence_mode::parse_absence_lock;

/// `[presence] sonar_max_unconfirmed_s` bounds and default of soos-daemon (GitHub #819 PR 3),
/// mirrored from `soos_presence_core::sonar` (only soos-daemon depends on that crate).
pub(crate) const SONAR_MIN_MAX_UNCONFIRMED_S: u64 = 10;
/// Upper bound, see [`SONAR_MIN_MAX_UNCONFIRMED_S`].
pub(crate) const SONAR_MAX_MAX_UNCONFIRMED_S: u64 = 300;
/// Default, see [`SONAR_MIN_MAX_UNCONFIRMED_S`].
const SONAR_DEFAULT_MAX_UNCONFIRMED_S: u64 = 60;

/// First line of the managed block.
pub const SONAR_BLOCK_BEGIN: &str = "# BEGIN soos-admin presence.sonar";
/// Last line of the managed block.
pub const SONAR_BLOCK_END: &str = "# END soos-admin presence.sonar";
/// The configuration file soos-daemon reads.
pub const DEFAULT_DAEMON_CONFIG: &str = soos_camera_v4l::daemon_config::DEFAULT_DAEMON_CONFIG_PATH;

/// The owner's steps after `on`, printed and never run (the helper and its user unit live in
/// the owner's session; root never plays or records audio).
pub const SONAR_USER_STEPS: &str = "sonar: experimental; some young people and most pets can \
hear the 18-21 kHz tones. As the owner, in the session (not as root): leave the desk, run \
soos-sonar-helper --calibrate (about 2 s of tones; the baseline holds echo magnitudes, never \
audio), then systemctl --user enable --now soos-sonar-helper.service";

/// The owner's step after `off`, printed and never run.
pub const SONAR_USER_STOP: &str = "sonar: as the owner, stop the helper too: systemctl --user \
disable --now soos-sonar-helper.service";

/// Validated `[presence] sonar_*` settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SonarSettings {
    /// `sonar_enabled`.
    pub enabled: bool,
    /// `sonar_max_unconfirmed_s`.
    pub max_unconfirmed_s: u64,
}

/// The mode requested on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonarRequest {
    /// `sonar_enabled = true`; `max_unconfirmed_s: None` keeps soos-daemon's default bound.
    On {
        /// `sonar_max_unconfirmed_s`, when given.
        max_unconfirmed_s: Option<u64>,
    },
    /// Remove the managed block (soos-daemon's default is off).
    Off,
}

/// How the file was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonarOutcome {
    /// Already as requested: not rewritten.
    Unchanged,
    /// The managed block was added, replaced or removed.
    Updated,
}

fn sonar_error(message: impl Into<String>) -> AdminCliError {
    AdminCliError::Sonar(message.into())
}

/// Whether any table holds a key containing `sonar` (ASCII case-insensitive) other than exactly
/// `presence.sonar_enabled` and `presence.sonar_max_unconfirmed_s` (soos-daemon refuses it).
fn has_misplaced_sonar_key(prefix: &str, table: &toml::Table) -> bool {
    table.iter().any(|(key, value)| {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        let allowed =
            path == "presence.sonar_enabled" || path == "presence.sonar_max_unconfirmed_s";
        (!allowed && key.to_ascii_lowercase().contains("sonar"))
            || value
                .as_table()
                .is_some_and(|child| has_misplaced_sonar_key(&path, child))
    })
}

/// The `[presence] sonar_*` settings of a `daemon.toml` text with the daemon's rules (a boolean,
/// an integer bound within range, no other key containing `sonar` anywhere); `None` when
/// soos-daemon would refuse them or the text is not TOML. The cross-rule with the absence lock
/// is checked by the callers.
#[must_use]
pub fn parse_sonar(text: &str) -> Option<SonarSettings> {
    let root: toml::Table = text.parse().ok()?;
    if has_misplaced_sonar_key("", &root) {
        return None;
    }
    let mut settings = SonarSettings {
        enabled: false,
        max_unconfirmed_s: SONAR_DEFAULT_MAX_UNCONFIRMED_S,
    };
    let Some(presence) = root.get("presence") else {
        return Some(settings);
    };
    let presence = presence.as_table()?;
    if let Some(raw) = presence.get("sonar_enabled") {
        settings.enabled = raw.as_bool()?;
    }
    if let Some(raw) = presence.get("sonar_max_unconfirmed_s") {
        let bound = u64::try_from(raw.as_integer()?).ok()?;
        if !(SONAR_MIN_MAX_UNCONFIRMED_S..=SONAR_MAX_MAX_UNCONFIRMED_S).contains(&bound) {
            return None;
        }
        settings.max_unconfirmed_s = bound;
    }
    Some(settings)
}

/// Whether a `daemon.toml` text turns the sonar on (by the managed block or by hand); used by
/// `soos-admin absence-lock` to refuse a change that would leave the sonar without the watch.
#[must_use]
pub fn sonar_is_on(text: &str) -> bool {
    text.lines().any(|l| l.trim() == SONAR_BLOCK_BEGIN)
        || parse_sonar(text).is_some_and(|s| s.enabled)
}

/// The `Sonar:` line of `soos-admin status`: what `[presence] sonar_*` of `path` configure, read
/// with the shared bounded reader and validated with the daemon's rules. Only the mode, the
/// bound and a fixed reason are shown, never a raw value of the file and never anything of the
/// owner's session (the helper's state is not readable from here without reaching into the
/// owner's user manager: `systemctl --user status soos-sonar-helper` as the owner shows it).
#[must_use]
pub fn sonar_summary(path: &Path) -> String {
    match read_daemon_config_text(path) {
        Ok(text) => match (parse_sonar(&text), parse_absence_lock(&text)) {
            (Some(SonarSettings { enabled: false, .. }), _) => "off (experimental)".to_string(),
            (
                Some(SonarSettings {
                    enabled: true,
                    max_unconfirmed_s,
                }),
                Some(absence),
            ) if absence.on => format!(
                "ON (experimental; the camera still confirms the owner at least every \
                 {max_unconfirmed_s} s; needs the soos-sonar-helper user unit, calibrated and \
                 running in the owner's session)"
            ),
            (Some(SonarSettings { enabled: true, .. }), _) => {
                "unknown (sonar_enabled = true needs [presence] absence_lock = \"on\": \
                 soos-daemon refuses to start)"
                    .to_string()
            }
            (None, _) => "unknown (invalid [presence] sonar settings: soos-daemon refuses to \
                          start)"
                .to_string(),
        },
        Err(DaemonConfigError::NotFound) => "off (experimental)".to_string(),
        Err(DaemonConfigError::Unreadable(std::io::ErrorKind::PermissionDenied)) => {
            "unknown (permission denied; run as root)".to_string()
        }
        Err(_) => "unknown (daemon.toml unreadable)".to_string(),
    }
}

/// Every key of `root` except the two sonar keys (an emptied `[presence]` dropped).
fn without_sonar_keys(mut root: toml::Table) -> toml::Table {
    if let Some(toml::Value::Table(presence)) = root.get_mut("presence") {
        presence.remove("sonar_enabled");
        presence.remove("sonar_max_unconfirmed_s");
        if presence.is_empty() {
            root.remove("presence");
        }
    }
    root
}

/// `text` with `block` inserted right after its single plain `[presence]` header line, or after
/// the end of the managed block that holds that line (the absence lock block appends its own
/// header when the file had no `[presence]` table), so blocks never nest.
fn insert_in_presence(text: &str, block: &str) -> Result<String, AdminCliError> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let headers: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| is_presence_header(l))
        .map(|(i, _)| i)
        .collect();
    let [header] = headers.as_slice() else {
        return Err(sonar_error(
            "[presence] is not defined by one plain `[presence]` header line (inline table or \
             dotted keys); add the keys by hand",
        ));
    };
    let mut open_block = false;
    for line in lines.iter().take(*header) {
        let trimmed = line.trim();
        if trimmed.starts_with("# BEGIN soos-admin ") {
            open_block = true;
        } else if trimmed.starts_with("# END soos-admin ") {
            open_block = false;
        }
    }
    let at = if open_block {
        lines
            .iter()
            .enumerate()
            .skip(*header)
            .find(|(_, l)| l.trim().starts_with("# END soos-admin "))
            .map(|(i, _)| i)
            .ok_or_else(|| sonar_error("a managed block of daemon.toml is not closed"))?
    } else {
        *header
    };
    let mut out = String::with_capacity(text.len().saturating_add(block.len()).saturating_add(1));
    for (i, line) in lines.iter().enumerate() {
        out.push_str(line);
        if i == at {
            if !line.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(block);
        }
    }
    Ok(out)
}

/// The new text of a `daemon.toml` whose current text is `original`, for `request`; `None` when
/// the file already says what is requested.
///
/// # Errors
///
/// [`AdminCliError::Sonar`] when the bound is outside the daemon's range, `on` meets an absence
/// lock that is not on, the markers are unbalanced or repeated, the text is not TOML, the keys
/// are set by hand outside the block with other values, `[presence]` is defined other than by a
/// plain header line, or the result would not read back as the request with every other key
/// unchanged.
pub fn render_sonar(
    original: &str,
    request: SonarRequest,
) -> Result<Option<String>, AdminCliError> {
    if let SonarRequest::On {
        max_unconfirmed_s: Some(bound),
    } = request
    {
        if !(SONAR_MIN_MAX_UNCONFIRMED_S..=SONAR_MAX_MAX_UNCONFIRMED_S).contains(&bound) {
            return Err(sonar_error(format!(
                "--max-unconfirmed-s must be within {SONAR_MIN_MAX_UNCONFIRMED_S} to \
                 {SONAR_MAX_MAX_UNCONFIRMED_S} seconds"
            )));
        }
    }
    let expected = match request {
        SonarRequest::Off => SonarSettings {
            enabled: false,
            max_unconfirmed_s: SONAR_DEFAULT_MAX_UNCONFIRMED_S,
        },
        SonarRequest::On { max_unconfirmed_s } => SonarSettings {
            enabled: true,
            max_unconfirmed_s: max_unconfirmed_s.unwrap_or(SONAR_DEFAULT_MAX_UNCONFIRMED_S),
        },
    };
    let stripped =
        strip_managed_block(original, SONAR_BLOCK_BEGIN, SONAR_BLOCK_END).ok_or_else(|| {
            sonar_error(
                "the managed [presence] sonar block markers are unbalanced or repeated; fix the \
                 file by hand",
            )
        })?;
    let root: toml::Table = stripped.parse().map_err(|_| {
        sonar_error("the configuration does not parse as TOML; fix it before changing the mode")
    })?;
    if let SonarRequest::On { .. } = request {
        if !parse_absence_lock(&stripped).is_some_and(|a| a.on) {
            return Err(sonar_error(
                "the sonar acts only inside the absence lock: turn it on first with \
                 soos-admin absence-lock on ([presence] absence_lock = \"on\")",
            ));
        }
    }
    let presence = root.get("presence");
    let by_hand = presence.and_then(toml::Value::as_table).is_some_and(|t| {
        t.contains_key("sonar_enabled") || t.contains_key("sonar_max_unconfirmed_s")
    });
    if by_hand {
        let same = match (parse_sonar(original), request) {
            (Some(c), SonarRequest::Off) => !c.enabled,
            (Some(c), SonarRequest::On { .. }) => c == expected,
            (None, _) => false,
        };
        if same && stripped == original {
            return Ok(None);
        }
        return Err(sonar_error(
            "[presence] sonar_enabled or sonar_max_unconfirmed_s is set outside the managed \
             block with other settings; edit them there by hand",
        ));
    }
    let text = match request {
        SonarRequest::Off => stripped.clone(),
        SonarRequest::On { max_unconfirmed_s } => {
            let mut block = format!("{SONAR_BLOCK_BEGIN}\nsonar_enabled = true\n");
            if let Some(bound) = max_unconfirmed_s {
                block.push_str(&format!("sonar_max_unconfirmed_s = {bound}\n"));
            }
            block.push_str(SONAR_BLOCK_END);
            block.push('\n');
            insert_in_presence(&stripped, &block)?
        }
    };
    let reread: Option<toml::Table> = text.parse().ok();
    let keeps_the_rest = reread.map(without_sonar_keys) == Some(without_sonar_keys(root));
    let reads_back = parse_sonar(&text).is_some_and(|s| match request {
        SonarRequest::Off => !s.enabled,
        SonarRequest::On { .. } => s == expected,
    });
    let watch_kept = parse_absence_lock(&text).is_some_and(|a| a.on) || !expected.enabled;
    if !keeps_the_rest || !reads_back || !watch_kept {
        return Err(sonar_error(
            "the updated configuration would not load as requested in soos-daemon; nothing was \
             written",
        ));
    }
    Ok((text != original).then_some(text))
}

/// Sets the mode in `config_path`: reads it without following a symbolic link (bounded), renders
/// the managed block with [`render_sonar`] and replaces the file atomically (mode kept). `off`
/// on a missing file creates nothing; `on` needs the absence lock, so a missing file is refused.
///
/// # Errors
///
/// [`AdminCliError::Sonar`]; the file is then unchanged.
pub fn write_sonar(
    config_path: &Path,
    request: SonarRequest,
) -> Result<SonarOutcome, AdminCliError> {
    let original = read_original(config_path, AdminCliError::Sonar)?;
    let current = original.as_ref().map_or("", |o| o.text.as_str());
    let Some(text) = render_sonar(current, request)? else {
        return Ok(SonarOutcome::Unchanged);
    };
    replace_file(config_path, &text, original.as_ref(), AdminCliError::Sonar)?;
    Ok(SonarOutcome::Updated)
}
