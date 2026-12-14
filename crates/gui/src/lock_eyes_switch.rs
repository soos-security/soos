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

use std::path::PathBuf;

use soos_lock_eyes::{
    read_setting, set_enabled, LockEyes, OffReason, WriteError, SETTING_FILE_NAME,
};

use crate::feature_control::FeaturePaths;

/// The CSPRNG fill seam of `soos_companion_state::write_atomic` (the temporary file name).
type RandomFill = dyn Fn(&mut [u8]) -> Result<(), getrandom::Error>;

/// Row title.
pub const ROW_TITLE: &str = "Lock-screen eyes";
/// Row subtitle.
pub const SUBTITLE: &str = "Animated eyes on the quickshell lock screen. Off by default.";
/// Detail line of an invalid or insecure setting file (the switch shows off).
pub const INVALID_DETAIL: &str = "The settings file is invalid; turning the eyes on rewrites it.";
/// The refusal when `soos-gui` runs as root.
pub const ROOT_REFUSAL: &str = "Run soos-gui as your own user to change the lock-screen eyes.";
/// The message of any other failed write (never an OS error text or a path).
pub const WRITE_FAILED: &str = "Could not save the lock-screen eyes setting.";

/// `lock-eyes.toml` next to `remote.toml` (`None` without a configuration directory).
#[must_use]
pub fn lock_eyes_path(paths: &FeaturePaths) -> Option<PathBuf> {
    let remote = paths.remote_config.as_deref()?;
    Some(remote.parent()?.join(SETTING_FILE_NAME))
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

/// The detail line under the row: [`INVALID_DETAIL`] for an invalid or insecure file.
#[must_use]
pub fn row_detail(state: LockEyes) -> Option<&'static str> {
    match state {
        LockEyes::Off(
            OffReason::Invalid | OffReason::Insecure | OffReason::TooLarge | OffReason::Unreadable,
        ) => Some(INVALID_DETAIL),
        LockEyes::Off(OffReason::NotConfigured | OffReason::Disabled | OffReason::NoConfigDir)
        | LockEyes::On(_) => None,
    }
}

/// Turns the eyes on or off (keeps a valid density, else 124).
///
/// # Errors
///
/// [`ROOT_REFUSAL`] as root, else [`WRITE_FAILED`].
pub fn set_lock_eyes(paths: &FeaturePaths, enabled: bool) -> Result<(), &'static str> {
    if paths.running_as_root {
        return Err(ROOT_REFUSAL);
    }
    let path = lock_eyes_path(paths).ok_or(WRITE_FAILED)?;
    // The CSPRNG seam of the atomic write (temporary file name).
    let random: Box<RandomFill> = Box::new(|buf: &mut [u8]| getrandom::fill(buf));
    set_enabled(&path, paths.uid, enabled, &random).map_err(|error| match error {
        WriteError::Root => ROOT_REFUSAL,
        WriteError::Insecure | WriteError::Locked | WriteError::Io => WRITE_FAILED,
    })
}
