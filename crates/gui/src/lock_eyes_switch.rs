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
//! TDD red phase (Phase 2): signature stubs returning wrong values.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use soos_lock_eyes::LockEyes;

use crate::feature_control::FeaturePaths;

/// Row title.
pub const ROW_TITLE: &str = "";
/// Row subtitle.
pub const SUBTITLE: &str = "";
/// Detail line of an invalid or insecure setting file (the switch shows off).
pub const INVALID_DETAIL: &str = "";
/// The refusal when `soos-gui` runs as root.
pub const ROOT_REFUSAL: &str = "";
/// The message of any other failed write (never an OS error text or a path).
pub const WRITE_FAILED: &str = "";

/// `lock-eyes.toml` next to `remote.toml` (`None` without a configuration directory).
#[must_use]
pub fn lock_eyes_path(paths: &FeaturePaths) -> Option<PathBuf> {
    let _ = paths;
    None
}

/// Reads the setting (bounded, owner-checked); never writes.
#[must_use]
pub fn probe_lock_eyes(paths: &FeaturePaths) -> LockEyes {
    let _ = paths;
    LockEyes::Off(soos_lock_eyes::OffReason::Unreadable)
}

/// Whether the switch shows on.
#[must_use]
pub fn switch_on(state: LockEyes) -> bool {
    let _ = state;
    true
}

/// The detail line under the row: [`INVALID_DETAIL`] for an invalid or insecure file.
#[must_use]
pub fn row_detail(state: LockEyes) -> Option<&'static str> {
    let _ = state;
    None
}

/// Turns the eyes on or off (keeps a valid density, else 124).
///
/// # Errors
///
/// [`ROOT_REFUSAL`] as root, else [`WRITE_FAILED`].
pub fn set_lock_eyes(paths: &FeaturePaths, enabled: bool) -> Result<(), &'static str> {
    let _ = (paths, enabled);
    Ok(())
}
