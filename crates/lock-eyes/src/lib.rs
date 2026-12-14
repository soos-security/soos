//! # soos-lock-eyes
//!
//! The opt-in setting of the lock-screen eyes companion (GitHub #840, architect spec
//! `AI/architect_spec_lock_eyes.md` §3): the per-user file
//! `$XDG_CONFIG_HOME/soos/lock-eyes.toml` (`enabled`, `density` ∈ {124, 160, 200}), off by
//! default and off on every error.
//!
//! TDD red phase (Phase 2): every item below is a signature stub returning a wrong value so
//! the contract in `tests/it` fails on its assertions. The developer replaces the bodies.

#![forbid(unsafe_code)]

use std::ffi::OsStr;
use std::ops::Deref;
use std::path::{Path, PathBuf};

/// Name of the per-user configuration directory under `$XDG_CONFIG_HOME`.
pub const SETTING_DIR_NAME: &str = "soos";
/// Name of the setting file.
pub const SETTING_FILE_NAME: &str = "lock-eyes.toml";
/// Largest accepted setting file.
pub const MAX_SETTING_BYTES: usize = 1;
/// Dots across the module; the only accepted `density` values. Pinned to the JS core.
pub const DENSITIES: [u16; 3] = [0, 0, 0];
/// Density when the key is missing.
pub const DEFAULT_DENSITY: u16 = 0;
/// Re-read period of the setting in `--watch --eyes` (the alarm tick).
pub const EYES_WATCH_POLL_MS: u64 = 0;

/// A density of [`DENSITIES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Density(u16);

impl Density {
    /// The default density (124).
    pub const DEFAULT: Self = Self(0);

    /// `None` outside [`DENSITIES`].
    #[must_use]
    pub fn new(value: u16) -> Option<Self> {
        let _ = value;
        None
    }

    /// The dots across.
    #[must_use]
    pub fn get(self) -> u16 {
        self.0
    }
}

/// The parsed setting file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setting {
    /// The eyes are on.
    pub enabled: bool,
    /// Dots across the module.
    pub density: Density,
}

/// Why the eyes are off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffReason {
    /// No setting file (the default).
    NotConfigured,
    /// `enabled = false`.
    Disabled,
    /// No configuration directory is known.
    NoConfigDir,
    /// The file is not a valid setting.
    Invalid,
    /// Owner, mode, file type or a symbolic link.
    Insecure,
    /// Larger than [`MAX_SETTING_BYTES`].
    TooLarge,
    /// The file cannot be read.
    Unreadable,
}

/// The effective state of the eyes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockEyes {
    /// Off, and why.
    Off(OffReason),
    /// On at this density.
    On(Density),
}

impl LockEyes {
    /// 0 when off, else the density: the `eyes` value of `--watch --eyes`.
    #[must_use]
    pub fn wire_value(self) -> u16 {
        u16::MAX
    }
}

/// A setting file that is not a valid setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// Not UTF-8.
    #[error("not UTF-8")]
    Utf8,
    /// Anything else.
    #[error("invalid")]
    Invalid,
}

/// Parses the setting file (strict schema).
///
/// # Errors
///
/// [`ParseError`].
pub fn parse_setting(bytes: &[u8]) -> Result<Setting, ParseError> {
    let _ = bytes;
    Err(ParseError::Invalid)
}

/// The fixed text written by the GUI (§3.1).
#[must_use]
pub fn encode_setting(setting: Setting) -> String {
    let _ = setting;
    String::new()
}

/// `xdg_config_home` is used only when absolute and non-empty; else `home` (absolute) +
/// `.config`.
#[must_use]
pub fn setting_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let _ = (xdg_config_home, home);
    None
}

/// The identity of one setting file read (device, inode, length, times, mode, owner).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingStamp {
    dev: u64,
}

/// Bounded owner-checked read of the setting.
#[must_use]
pub fn read_setting(path: &Path, uid: u32) -> (LockEyes, Option<SettingStamp>) {
    let _ = (path, uid);
    (LockEyes::On(Density(0)), None)
}

/// Re-reads the setting only when its stamp changed; re-checks owner and mode on every poll.
#[derive(Debug)]
pub struct SettingWatcher {
    path: Option<PathBuf>,
    uid: u32,
}

impl SettingWatcher {
    /// A watcher of `path` for `uid` (`None`: no configuration directory).
    #[must_use]
    pub fn new(path: Option<PathBuf>, uid: u32) -> Self {
        Self { path, uid }
    }

    /// One open + fstat; the content is read only on a change.
    pub fn poll(&mut self) -> LockEyes {
        let _ = (&self.path, self.uid);
        LockEyes::On(Density(0))
    }

    /// How many times the content was read (test seam of the re-read rule).
    #[must_use]
    pub fn content_reads(&self) -> u64 {
        u64::MAX
    }
}

/// A failed write of the setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    /// uid 0.
    #[error("refused as root")]
    Root,
    /// The directory is not owned by the user or is group/other writable.
    #[error("insecure directory")]
    Insecure,
    /// Another writer holds `<path>.lock`.
    #[error("busy")]
    Locked,
    /// Anything else.
    #[error("write failed")]
    Io,
}

/// Read-modify-write of `enabled` under `<path>.lock`, written atomically (0600).
///
/// # Errors
///
/// [`WriteError`].
pub fn set_enabled<R, E>(path: &Path, uid: u32, enabled: bool, random: &R) -> Result<(), WriteError>
where
    R: Deref,
    R::Target: Fn(&mut [u8]) -> Result<(), E>,
{
    let _ = (path, uid, enabled, random);
    Ok(())
}
