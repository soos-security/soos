//! `soos-admin face|presence enable|disable`: the two root-owned kill-switch flags of
//! `/etc/soos` (GitHub #758, review finding GUI-08 part B; owner decision Q3 of 2026-12-10 on
//! #553).
//!
//! These subcommands replace the `pkexec /usr/bin/touch <flag>` and `pkexec /usr/bin/rm -f --
//! <flag>` calls of `soos-gui` (assumption AS-2 of ADR 2026-10-13), so the Polkit dialog is the
//! dedicated `org.soos.admin` action instead of the generic "run a program as the super user".
//! The effect is unchanged: `disable` creates the flag (an empty file, mode 0644), `enable`
//! removes it. The flag directory is fixed: the binary has no path option, and the library
//! functions take the directory only so that tests can use a temporary one.
//!
//! The flag names duplicate `soos_daemon::presence::{GLOBAL_DISABLE_FLAG,
//! PRESENCE_DISABLE_FLAG}` rather than depending on `soos-daemon` (this CLI never links the
//! daemon's Tokio/camera/inference graph); parity is pinned by `tests/feature_switch_tests.rs`.

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::error::AdminCliError;
use crate::network_lock::FileAction;

/// Directory of the soos kill-switch flags (the daemon's and `pam_soos.so`'s default).
pub const SOOS_ETC_DIR: &str = "/etc/soos";

/// Global flag: stops face authentication and presence auto-unlock.
pub const GLOBAL_DISABLE_FLAG: &str = "disabled";

/// Presence flag: stops presence auto-unlock only.
pub const PRESENCE_DISABLE_FLAG: &str = "presence.disable";

/// Mode of a created flag (what `touch` gives under the installer's `umask 022`).
pub const FLAG_FILE_MODE: u32 = 0o644;

/// A soos feature switched by one flag file of [`SOOS_ETC_DIR`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureSwitch {
    /// Face authentication (and presence, which needs it): `/etc/soos/disabled`.
    Face,
    /// Presence auto-unlock only: `/etc/soos/presence.disable`.
    Presence,
}

impl FeatureSwitch {
    /// File name of the flag that turns the feature off.
    #[must_use]
    pub const fn flag_name(self) -> &'static str {
        match self {
            Self::Face => GLOBAL_DISABLE_FLAG,
            Self::Presence => PRESENCE_DISABLE_FLAG,
        }
    }

    /// Absolute path of the flag in [`SOOS_ETC_DIR`].
    #[must_use]
    pub fn flag_path(self) -> PathBuf {
        Path::new(SOOS_ETC_DIR).join(self.flag_name())
    }

    /// User-facing feature name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Face => "Face unlock",
            Self::Presence => "Presence auto-unlock",
        }
    }
}

/// Turns the feature off: creates its flag in `etc_dir` (mode [`FLAG_FILE_MODE`]).
///
/// Idempotent: an existing entry of any type is left untouched and reported as
/// [`FileAction::Written`], because the daemon and `pam_soos.so` already treat any entry
/// there as "off" (fail closed). The create uses `O_CREAT | O_EXCL`, so it never writes
/// through a symbolic link.
///
/// # Errors
/// [`AdminCliError::FeatureSwitch`] when `etc_dir` is missing or the create fails for a reason
/// other than the entry already existing.
pub fn disable_feature(etc_dir: &Path, switch: FeatureSwitch) -> Result<FileAction, AdminCliError> {
    let path = etc_dir.join(switch.flag_name());
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FLAG_FILE_MODE)
        .open(&path)
    {
        // `fchmod` on the descriptor just created: the mode does not depend on the umask.
        Ok(file) => file
            .set_permissions(std::fs::Permissions::from_mode(FLAG_FILE_MODE))
            .map(|()| FileAction::Written)
            .map_err(|err| {
                AdminCliError::FeatureSwitch(format!(
                    "failed to set the mode of '{}': {err}",
                    path.display()
                ))
            }),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(FileAction::Written),
        Err(err) => Err(AdminCliError::FeatureSwitch(format!(
            "failed to create '{}': {err}",
            path.display()
        ))),
    }
}

/// Turns the feature back on: removes its flag from `etc_dir` (a symbolic link itself, never
/// its target). Idempotent ([`FileAction::Absent`] when there was no flag).
///
/// # Errors
/// [`AdminCliError::FeatureSwitch`] when the unlink fails for a reason other than `NotFound`
/// (for example a directory in place of the flag).
pub fn enable_feature(etc_dir: &Path, switch: FeatureSwitch) -> Result<FileAction, AdminCliError> {
    let path = etc_dir.join(switch.flag_name());
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(FileAction::Removed),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(FileAction::Absent),
        Err(err) => Err(AdminCliError::FeatureSwitch(format!(
            "failed to remove '{}': {err}",
            path.display()
        ))),
    }
}
