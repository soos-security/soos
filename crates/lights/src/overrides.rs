//! The optional per-device override file `$XDG_CONFIG_HOME/soos/lights.toml` (spec §3.4,
//! Revision 9 and 10): `[devices]` keyed by the location-free `id_stable` hash, values
//! `strobe`, `pulse` or `steady`; read once at startup; any refusal is exit 78.
//!
//! Phase 2 (TDD Red) skeleton.

use std::collections::BTreeMap;
use std::path::Path;

use crate::driver::Pattern;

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
        0
    }
}

/// Parses the file content.
///
/// # Errors
/// [`OverrideError::Malformed`], [`OverrideError::BadKey`], [`OverrideError::BadValue`],
/// [`OverrideError::TooMany`].
pub fn parse_overrides(_bytes: &[u8]) -> Result<Overrides, OverrideError> {
    Ok(Overrides::default())
}

/// Reads the file: `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, fstat (regular, owned by `uid`,
/// `mode & 0o022 == 0`), at most [`MAX_OVERRIDES_BYTES`]; a missing file is no override.
///
/// # Errors
/// Every [`OverrideError`].
pub fn read_overrides(_path: &Path, _uid: u32) -> Result<Overrides, OverrideError> {
    Ok(Overrides::default())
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
pub fn resolve_overrides(_overrides: &Overrides, _stable_ids: &[String]) -> Resolution {
    Resolution::default()
}
