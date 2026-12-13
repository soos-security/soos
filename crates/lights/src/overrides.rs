//! The optional per-device override file `$XDG_CONFIG_HOME/soos/lights.toml` (spec §3.4,
//! Revision 9 and 10): `[devices]` keyed by the location-free `id_stable` hash, values
//! `strobe`, `pulse` or `steady`; the optional `[keyboard_backlight]` table (`mode`,
//! `pattern`; Part 5 §5.3); read once at startup; any refusal is exit 78.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::driver::Pattern;
use crate::kbd::KbdMode;
use crate::sdk::codec::MAX_CONTROLLERS;

/// The file name under `$XDG_CONFIG_HOME/soos/`.
pub const OVERRIDES_FILE_NAME: &str = "lights.toml";
/// Largest accepted file (read through `take(MAX + 1)`).
pub const MAX_OVERRIDES_BYTES: u64 = 16 * 1024;
/// The exit code of a configuration refusal (`EX_CONFIG`).
pub const EXIT_CONFIG: i32 = 78;
/// The fixed WARN text of an ambiguous override.
pub const WARN_OVERRIDE_AMBIGUOUS: &str = "light override ambiguous";

/// The parsed overrides: `id_stable` → pattern.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overrides {
    /// At most `MAX_CONTROLLERS` entries.
    pub devices: BTreeMap<String, Pattern>,
    /// The optional `[keyboard_backlight]` table (Part 5 §5.3).
    pub keyboard_backlight: KbdTable,
}

/// The `[keyboard_backlight]` table of `lights.toml`: both keys optional; a file without the
/// table means `auto` and the strobe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KbdTable {
    /// `mode = "auto" | "on" | "off"`.
    pub mode: Option<KbdMode>,
    /// `pattern = "strobe" | "pulse" | "steady"`.
    pub pattern: Option<Pattern>,
}

/// A refusal of the file. Every variant is exit 78.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OverrideError {
    /// A symlink or a non-regular file.
    #[error("lights.toml is not a regular file")]
    NotRegular,
    /// Owned by another uid.
    #[error("lights.toml has the wrong owner")]
    WrongOwner,
    /// Group- or other-writable.
    #[error("lights.toml is group- or other-writable")]
    InsecureMode,
    /// Larger than [`MAX_OVERRIDES_BYTES`].
    #[error("lights.toml is too large")]
    TooLarge,
    /// Malformed TOML or an unknown top-level key.
    #[error("lights.toml is malformed")]
    Malformed,
    /// A key that is not exactly 64 lowercase hex characters.
    #[error("lights.toml has an invalid device key")]
    BadKey,
    /// A value other than `strobe`, `pulse` or `steady`.
    #[error("lights.toml has an invalid pattern")]
    BadValue,
    /// More than `MAX_CONTROLLERS` entries.
    #[error("lights.toml has too many entries")]
    TooMany,
    /// Any other I/O error.
    #[error("lights.toml I/O error")]
    Io,
}

impl OverrideError {
    /// Always [`EXIT_CONFIG`].
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        EXIT_CONFIG
    }
}

/// The file layout: `[devices]` and the optional `[keyboard_backlight]` (unknown top-level
/// keys are refused).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OverridesFile {
    #[serde(default)]
    devices: BTreeMap<String, String>,
    #[serde(default)]
    keyboard_backlight: Option<KbdTableFile>,
}

/// The `[keyboard_backlight]` table as written (unknown keys refused, values matched
/// exactly afterwards).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KbdTableFile {
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
}

/// A pattern value (`strobe`, `pulse` or `steady`, lowercase).
fn pattern_value(value: &str) -> Result<Pattern, OverrideError> {
    match value {
        "strobe" => Ok(Pattern::Strobe),
        "pulse" => Ok(Pattern::Pulse),
        "steady" => Ok(Pattern::Steady),
        _ => Err(OverrideError::BadValue),
    }
}

/// A keyboard mode value (`auto`, `on` or `off`, lowercase).
fn mode_value(value: &str) -> Result<KbdMode, OverrideError> {
    match value {
        "auto" => Ok(KbdMode::Auto),
        "on" => Ok(KbdMode::On),
        "off" => Ok(KbdMode::Off),
        _ => Err(OverrideError::BadValue),
    }
}

fn is_key(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Parses the file content.
///
/// # Errors
/// [`OverrideError::Malformed`], [`OverrideError::BadKey`], [`OverrideError::BadValue`],
/// [`OverrideError::TooMany`].
pub fn parse_overrides(bytes: &[u8]) -> Result<Overrides, OverrideError> {
    let text = std::str::from_utf8(bytes).map_err(|_| OverrideError::Malformed)?;
    let file: OverridesFile = toml::from_str(text).map_err(|_| OverrideError::Malformed)?;
    if file.devices.len() > usize::try_from(MAX_CONTROLLERS).unwrap_or(usize::MAX) {
        return Err(OverrideError::TooMany);
    }
    let mut devices = BTreeMap::new();
    for (key, value) in file.devices {
        if !is_key(&key) {
            return Err(OverrideError::BadKey);
        }
        devices.insert(key, pattern_value(&value)?);
    }
    let keyboard_backlight = match file.keyboard_backlight {
        Some(t) => KbdTable {
            mode: t.mode.as_deref().map(mode_value).transpose()?,
            pattern: t.pattern.as_deref().map(pattern_value).transpose()?,
        },
        None => KbdTable::default(),
    };
    Ok(Overrides {
        devices,
        keyboard_backlight,
    })
}

/// Reads the file: `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, fstat (regular, owned by `uid`,
/// `mode & 0o022 == 0`), at most [`MAX_OVERRIDES_BYTES`]; a missing file is no override.
///
/// # Errors
/// Every [`OverrideError`].
pub fn read_overrides(path: &Path, uid: u32) -> Result<Overrides, OverrideError> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Overrides::default()),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENXIO)) => {
            return Err(OverrideError::NotRegular)
        }
        Err(_) => return Err(OverrideError::Io),
    };
    let meta = file.metadata().map_err(|_| OverrideError::Io)?;
    if !meta.file_type().is_file() {
        return Err(OverrideError::NotRegular);
    }
    if meta.uid() != uid {
        return Err(OverrideError::WrongOwner);
    }
    if meta.mode() & 0o022 != 0 {
        return Err(OverrideError::InsecureMode);
    }
    let mut buf = Vec::new();
    file.take(MAX_OVERRIDES_BYTES.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| OverrideError::Io)?;
    if u64::try_from(buf.len()).unwrap_or(u64::MAX) > MAX_OVERRIDES_BYTES {
        return Err(OverrideError::TooLarge);
    }
    parse_overrides(&buf)
}

/// The path of the override file (auditor constraint C29): `$XDG_CONFIG_HOME/soos/lights.toml`
/// when `XDG_CONFIG_HOME` is absolute (a relative value is ignored, as the XDG specification
/// requires), else `$HOME/.config/soos/lights.toml`; `None` when neither applies.
#[must_use]
pub fn overrides_path(xdg_config_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    if let Some(base) = xdg_config_home.map(Path::new).filter(|p| p.is_absolute()) {
        return Some(base.join("soos").join(OVERRIDES_FILE_NAME));
    }
    home.map(Path::new)
        .filter(|p| p.is_absolute())
        .map(|h| h.join(".config").join("soos").join(OVERRIDES_FILE_NAME))
}

/// The `soos` state directory of the durable base copy (Part 3b §3b.3a):
/// `<XDG_STATE_HOME>/soos` when `XDG_STATE_HOME` is absolute, else
/// `<HOME>/.local/state/soos` when `HOME` is absolute, else `None` (an empty or relative
/// value is ignored, as the XDG specification requires).
#[must_use]
pub fn state_dir(xdg_state_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    if let Some(base) = xdg_state_home.map(Path::new).filter(|p| p.is_absolute()) {
        return Some(base.join("soos"));
    }
    home.map(Path::new)
        .filter(|p| p.is_absolute())
        .map(|h| h.join(".local").join("state").join("soos"))
}

/// The overrides that apply to the connected devices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resolution {
    /// One entry per device, in input order.
    pub patterns: Vec<Option<Pattern>>,
    /// An entry matched two or more devices (ignored for all of them; one WARN).
    pub ambiguous: bool,
}

/// Applies the overrides by `id_stable`: an entry applies only when its hash is unique among
/// `stable_ids`; a hash that matches no device is ignored silently.
#[must_use]
pub fn resolve_overrides(overrides: &Overrides, stable_ids: &[String]) -> Resolution {
    let mut ambiguous = false;
    let patterns = stable_ids
        .iter()
        .map(|id| {
            let pattern = overrides.devices.get(id).copied()?;
            if stable_ids.iter().filter(|other| *other == id).count() == 1 {
                Some(pattern)
            } else {
                ambiguous = true;
                None
            }
        })
        .collect();
    Resolution {
        patterns,
        ambiguous,
    }
}
