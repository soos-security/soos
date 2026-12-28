//! The lock-screen eyes switch of `soos-gui` (GitHub #840, architect spec
//! `AI/architect_spec_lock_eyes.md` §3.4; matrix LEY5).
//!
//! - [`probe_lock_eyes`] reads `lock-eyes.toml` next to `remote.toml` (the user's
//!   `$XDG_CONFIG_HOME/soos` directory) through the bounded, owner-checked
//!   `soos_lock_eyes::read_setting`; it never writes.
//! - [`set_lock_eyes`] (the body of `FeatureAction::SetLockEyes`, run off the UI thread by
//!   `FeatureRunner`) writes through `soos_lock_eyes::set_enabled` (density read under the
//!   lock); refused as root with [`ROOT_REFUSAL`]. Fixed English strings only.
//!
//! The path rule is the one of `soos_lock_eyes::setting_path` (absolute non-empty
//! `XDG_CONFIG_HOME`, else absolute `HOME` + `.config`), through `remote.toml`'s directory, so
//! the GUI and `soos-lockstatus --watch --eyes` resolve the same file.

#![forbid(unsafe_code)]

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use soos_lock_eyes::design::{read_design, set_design, Design, DESIGN_FILE_NAME};
use soos_lock_eyes::{
    read_setting, set_density, set_enabled, Density, LockEyes, OffReason, WriteError,
    SETTING_FILE_NAME,
};

use crate::feature_control::FeaturePaths;
use crate::settings_state::AS_ROOT;

/// The CSPRNG fill seam of `soos_companion_state::write_atomic` (the temporary file name).
type RandomFill = dyn Fn(&mut [u8]) -> Result<(), getrandom::Error>;

/// The refusal when `soos` runs as root.
pub const ROOT_REFUSAL: &str = "Run soos as your own user to change the lock-screen eyes.";
/// The message of any other failed write (never an OS error text or a path).
pub const WRITE_FAILED: &str = "Could not save the lock-screen eyes setting.";
/// The same, for the design of the lock screen.
pub const DESIGN_NOT_SAVED: &str = "Could not save the design of the lock screen.";

/// The design of the lock screen (GitHub #924), and whether its file was refused: the lock
/// screen then shows the default.
#[must_use]
pub fn probe_design(paths: &FeaturePaths) -> (Design, bool) {
    match beside_remote(paths, DESIGN_FILE_NAME).map(|path| read_design(&path, paths.uid)) {
        Some(Ok(design)) => (design.unwrap_or_default(), false),
        Some(Err(_)) => (Design::default(), true),
        None => (Design::default(), false),
    }
}

/// Writes the design of the lock screen.
///
/// # Errors
///
/// [`AS_ROOT`] as root, else [`DESIGN_NOT_SAVED`].
pub fn set_lock_design(paths: &FeaturePaths, design: Design) -> Result<(), &'static str> {
    if paths.running_as_root {
        return Err(AS_ROOT);
    }
    let path = beside_remote(paths, DESIGN_FILE_NAME).ok_or(DESIGN_NOT_SAVED)?;
    let random: Box<RandomFill> = Box::new(|buf: &mut [u8]| getrandom::fill(buf));
    set_design(&path, paths.uid, design, &random).map_err(|error| match error {
        WriteError::Root => AS_ROOT,
        WriteError::Insecure | WriteError::Locked | WriteError::Io => DESIGN_NOT_SAVED,
    })
}

fn beside_remote(paths: &FeaturePaths, name: &str) -> Option<PathBuf> {
    Some(paths.remote_config.as_deref()?.parent()?.join(name))
}

/// `lock-eyes.toml` next to `remote.toml` (`None` without a configuration directory).
#[must_use]
pub fn lock_eyes_path(paths: &FeaturePaths) -> Option<PathBuf> {
    beside_remote(paths, SETTING_FILE_NAME)
}

/// Reads the setting (bounded, owner-checked); never writes.
#[must_use]
pub fn probe_lock_eyes(paths: &FeaturePaths) -> LockEyes {
    match lock_eyes_path(paths) {
        Some(path) => read_setting(&path, paths.uid).0,
        None => LockEyes::Off(OffReason::NoConfigDir),
    }
}

/// Whether the switch shows on.
#[must_use]
pub fn switch_on(state: LockEyes) -> bool {
    matches!(state, LockEyes::On(_))
}

/// Whether the setting file is there and was refused: not valid, or not safe to read.
#[must_use]
pub fn file_refused(state: LockEyes) -> bool {
    match state {
        LockEyes::Off(
            OffReason::Invalid | OffReason::Insecure | OffReason::TooLarge | OffReason::Unreadable,
        ) => true,
        LockEyes::Off(OffReason::NotConfigured | OffReason::Disabled | OffReason::NoConfigDir)
        | LockEyes::On(_) => false,
    }
}

/// Most `PATH` entries looked at (a bound on the scan).
const MAX_PATH_ENTRIES: usize = 64;

/// Whether an executable regular file `quickshell` is in an absolute entry of `path` (the
/// value of `PATH`). Metadata reads only, no program run; at most [`MAX_PATH_ENTRIES`]
/// entries. Called with every feature refresh, never per frame.
#[must_use]
pub fn quickshell_on_path(path: Option<&OsStr>) -> bool {
    let Some(path) = path else {
        return false;
    };
    std::env::split_paths(path)
        .take(MAX_PATH_ENTRIES)
        .filter(|dir| dir.is_absolute())
        .any(|dir| {
            std::fs::metadata(dir.join("quickshell"))
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

/// Writes how many dots the eyes have.
///
/// # Errors
///
/// [`ROOT_REFUSAL`] as root, else [`WRITE_FAILED`].
pub fn set_eyes_density(paths: &FeaturePaths, density: Density) -> Result<(), &'static str> {
    write_eyes(paths, |path, random| {
        set_density(path, paths.uid, density, random)
    })
}

/// Turns the eyes on or off (keeps a valid density, else 124).
///
/// # Errors
///
/// [`ROOT_REFUSAL`] as root, else [`WRITE_FAILED`].
pub fn set_lock_eyes(paths: &FeaturePaths, enabled: bool) -> Result<(), &'static str> {
    write_eyes(paths, |path, random| {
        set_enabled(path, paths.uid, enabled, random)
    })
}

fn write_eyes(
    paths: &FeaturePaths,
    write: impl FnOnce(&Path, &Box<RandomFill>) -> Result<(), WriteError>,
) -> Result<(), &'static str> {
    if paths.running_as_root {
        return Err(ROOT_REFUSAL);
    }
    let path = lock_eyes_path(paths).ok_or(WRITE_FAILED)?;
    // The CSPRNG seam of the atomic write (temporary file name).
    let random: Box<RandomFill> = Box::new(|buf: &mut [u8]| getrandom::fill(buf));
    write(&path, &random).map_err(|error| match error {
        WriteError::Root => ROOT_REFUSAL,
        WriteError::Insecure | WriteError::Locked | WriteError::Io => WRITE_FAILED,
    })
}
