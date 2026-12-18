//! The user-facing name of the desktop app and its deprecated alias (GitHub #832, ADR
//! 2026-12-18 "Two User-Facing Entry Points: `soos` and `soos-cli`").
//!
//! The program of the `soos-gui` package is installed as `soos`. Every packaging path installs
//! `soos-gui` as a relative symbolic link to it for at least one release, so scripts, desktop
//! files and habits that run `soos-gui` keep working; started through that name, the app logs
//! [`DEPRECATED_ALIAS_NOTICE`] once on stderr and otherwise behaves exactly the same.

#![forbid(unsafe_code)]

use std::ffi::OsStr;
use std::path::Path;

/// The program name of the desktop app: the `Exec=` of the desktop entry and the AppStream
/// `<binary>`.
pub const APP_BINARY: &str = "soos";

/// The former program name, kept as a deprecated alias (a symbolic link to [`APP_BINARY`]).
pub const DEPRECATED_ALIAS: &str = "soos-gui";

/// Logged once when the app is started through [`DEPRECATED_ALIAS`]. Names no path, user or
/// argument.
pub const DEPRECATED_ALIAS_NOTICE: &str =
    "soos-gui is a deprecated alias of soos and will be removed in a later release; run soos";

/// True when `argv0` (the first process argument) names the deprecated alias, as a bare name
/// or as the last component of a path (`/usr/bin/soos-gui`). Anything else, an empty value
/// included, is not the alias.
#[must_use]
pub fn started_through_deprecated_alias(argv0: &OsStr) -> bool {
    Path::new(argv0).file_name() == Some(OsStr::new(DEPRECATED_ALIAS))
}
