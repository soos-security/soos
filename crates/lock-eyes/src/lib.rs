//! # soos-lock-eyes
//!
//! The opt-in setting of the lock-screen eyes companion (GitHub #840, architect spec
//! `AI/architect_spec_lock_eyes.md` §3): the per-user file
//! `$XDG_CONFIG_HOME/soos/lock-eyes.toml` (`enabled`, `density` ∈ {124, 160, 200}), off by
//! default and off on every error.
//!
//! Readers ([`read_setting`], [`SettingWatcher`]) open the file once with
//! `O_NOFOLLOW | O_NONBLOCK`, check the descriptor with `fstat` (regular file, owned by the
//! user, not group- or other-writable, at most [`MAX_SETTING_BYTES`]) and read through a
//! bounded `take`. The only writer ([`set_enabled`], used by `soos-gui`) goes through the
//! owner-checked lock and atomic write of `soos-companion-state`. [`design`] holds the second
//! setting, the design of the GNOME lock screen (GitHub #924), under the same rules. Nothing here
//! logs.

#![forbid(unsafe_code)]

pub mod design;

use std::ffi::OsStr;
use std::fs::{DirBuilder, File, Metadata, OpenOptions};
use std::io::{ErrorKind, Read};
use std::ops::Deref;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use nix::errno::Errno;
use nix::fcntl::OFlag;
use serde::Deserialize;
use soos_companion_state::{check_parent_dir, try_lock_file, write_atomic, StateFileError};

/// Name of the per-user configuration directory under `$XDG_CONFIG_HOME`.
pub const SETTING_DIR_NAME: &str = "soos";
/// Name of the setting file.
pub const SETTING_FILE_NAME: &str = "lock-eyes.toml";
/// Largest accepted setting file.
pub const MAX_SETTING_BYTES: usize = 512;
/// Dots across the module; the only accepted `density` values. Pinned to the JS core.
pub const DENSITIES: [u16; 3] = [124, 160, 200];
/// Density when the key is missing.
pub const DEFAULT_DENSITY: u16 = 124;
/// Re-read period of the setting in `--watch --eyes` (the alarm tick).
pub const EYES_WATCH_POLL_MS: u64 = 500;

/// The comment line of the fixed text written by the GUI (§3.1).
const SETTING_COMMENT: &str =
    "# soos lock-screen eyes (Docs/LOCKSCREEN_WIDGET.md section 14). Off by default.";

/// A density of [`DENSITIES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Density(u16);

impl Density {
    /// The default density (124).
    pub const DEFAULT: Self = Self(DEFAULT_DENSITY);

    /// `None` outside [`DENSITIES`].
    #[must_use]
    pub fn new(value: u16) -> Option<Self> {
        DENSITIES.contains(&value).then_some(Self(value))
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
        match self {
            Self::Off(_) => 0,
            Self::On(density) => density.get(),
        }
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

/// The strict schema of the file: `enabled` required, `density` optional, nothing else.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSetting {
    enabled: bool,
    density: Option<u16>,
}

/// Parses the setting file (strict schema).
///
/// # Errors
///
/// [`ParseError`].
pub fn parse_setting(bytes: &[u8]) -> Result<Setting, ParseError> {
    let text = std::str::from_utf8(bytes).map_err(|_| ParseError::Utf8)?;
    let raw: RawSetting = toml::from_str(text).map_err(|_| ParseError::Invalid)?;
    let density = match raw.density {
        None => Density::DEFAULT,
        Some(value) => Density::new(value).ok_or(ParseError::Invalid)?,
    };
    Ok(Setting {
        enabled: raw.enabled,
        density,
    })
}

/// The fixed text written by the GUI (§3.1).
#[must_use]
pub fn encode_setting(setting: Setting) -> String {
    format!(
        "{SETTING_COMMENT}\nenabled = {}\ndensity = {}\n",
        setting.enabled,
        setting.density.get()
    )
}

/// `xdg_config_home` is used only when absolute and non-empty; else `home` (absolute) +
/// `.config`.
#[must_use]
pub fn setting_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let config = match absolute(xdg_config_home) {
        Some(xdg) => xdg.to_path_buf(),
        None => absolute(home)?.join(".config"),
    };
    Some(config.join(SETTING_DIR_NAME).join(SETTING_FILE_NAME))
}

/// `value` as an absolute, non-empty path.
fn absolute(value: Option<&OsStr>) -> Option<&Path> {
    value
        .filter(|v| !v.is_empty())
        .map(Path::new)
        .filter(|p| p.is_absolute())
}

/// The identity of one setting file read (device, inode, length, times, mode, owner).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingStamp {
    dev: u64,
    ino: u64,
    len: u64,
    mtime: i64,
    mtime_nsec: i64,
    ctime: i64,
    ctime_nsec: i64,
    mode: u32,
    uid: u32,
}

impl SettingStamp {
    fn of(metadata: &Metadata) -> Self {
        Self {
            dev: metadata.dev(),
            ino: metadata.ino(),
            len: metadata.len(),
            mtime: metadata.mtime(),
            mtime_nsec: metadata.mtime_nsec(),
            ctime: metadata.ctime(),
            ctime_nsec: metadata.ctime_nsec(),
            mode: metadata.mode(),
            uid: metadata.uid(),
        }
    }
}

/// Opens `path` without following a link and without blocking, then checks the descriptor:
/// a regular file owned by `uid`, not group- or other-writable, at most
/// [`MAX_SETTING_BYTES`]. Never a `stat` of the path before the `open` (no race).
fn open_checked(path: &Path, uid: u32) -> Result<(File, SettingStamp), OffReason> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(
            (OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC | OFlag::O_NOCTTY).bits(),
        )
        .open(path)
        .map_err(|e| match e.raw_os_error().map(Errno::from_raw) {
            Some(Errno::ENOENT | Errno::ENOTDIR) => OffReason::NotConfigured,
            Some(Errno::ELOOP) => OffReason::Insecure,
            _ if e.kind() == ErrorKind::NotFound => OffReason::NotConfigured,
            _ => OffReason::Unreadable,
        })?;
    let metadata = file.metadata().map_err(|_| OffReason::Unreadable)?;
    if !metadata.file_type().is_file() {
        return Err(OffReason::Insecure);
    }
    if metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
        return Err(OffReason::Insecure);
    }
    let max = u64::try_from(MAX_SETTING_BYTES).unwrap_or(u64::MAX);
    if metadata.len() > max {
        return Err(OffReason::TooLarge);
    }
    Ok((file, SettingStamp::of(&metadata)))
}

/// Reads at most [`MAX_SETTING_BYTES`] + 1 bytes from the checked descriptor; a file that
/// grew past the bound after `fstat` is [`OffReason::TooLarge`].
fn read_bounded(file: File) -> Result<Vec<u8>, OffReason> {
    let max = u64::try_from(MAX_SETTING_BYTES).unwrap_or(u64::MAX);
    let mut bytes = Vec::with_capacity(MAX_SETTING_BYTES.saturating_add(1));
    file.take(max.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| OffReason::Unreadable)?;
    if bytes.len() > MAX_SETTING_BYTES {
        return Err(OffReason::TooLarge);
    }
    Ok(bytes)
}

/// Reads and decodes the checked descriptor.
fn read_checked(file: File) -> LockEyes {
    let bytes = match read_bounded(file) {
        Ok(bytes) => bytes,
        Err(reason) => return LockEyes::Off(reason),
    };
    match parse_setting(&bytes) {
        Ok(Setting {
            enabled: true,
            density,
        }) => LockEyes::On(density),
        Ok(Setting { enabled: false, .. }) => LockEyes::Off(OffReason::Disabled),
        Err(ParseError::Utf8 | ParseError::Invalid) => LockEyes::Off(OffReason::Invalid),
    }
}

/// The density of a trusted, valid file at `path` (on or off), else the default.
fn trusted_density(path: &Path, uid: u32) -> Density {
    open_checked(path, uid)
        .and_then(|(file, _)| read_bounded(file))
        .ok()
        .and_then(|bytes| parse_setting(&bytes).ok())
        .map_or(Density::DEFAULT, |setting| setting.density)
}

/// Bounded owner-checked read of the setting.
#[must_use]
pub fn read_setting(path: &Path, uid: u32) -> (LockEyes, Option<SettingStamp>) {
    match open_checked(path, uid) {
        Ok((file, stamp)) => (read_checked(file), Some(stamp)),
        Err(reason) => (LockEyes::Off(reason), None),
    }
}

/// Re-reads the setting only when its stamp changed; re-checks owner and mode on every poll.
#[derive(Debug)]
pub struct SettingWatcher {
    path: Option<PathBuf>,
    uid: u32,
    stamp: Option<SettingStamp>,
    last: LockEyes,
    reads: u64,
}

impl SettingWatcher {
    /// A watcher of `path` for `uid` (`None`: no configuration directory).
    #[must_use]
    pub fn new(path: Option<PathBuf>, uid: u32) -> Self {
        Self {
            path,
            uid,
            stamp: None,
            last: LockEyes::Off(OffReason::NotConfigured),
            reads: 0,
        }
    }

    /// One open + fstat; the content is read only on a change.
    pub fn poll(&mut self) -> LockEyes {
        let Some(path) = self.path.as_deref() else {
            return LockEyes::Off(OffReason::NoConfigDir);
        };
        match open_checked(path, self.uid) {
            Err(reason) => {
                self.stamp = None;
                self.last = LockEyes::Off(reason);
            }
            Ok((file, stamp)) => {
                if self.stamp != Some(stamp) {
                    self.reads = self.reads.saturating_add(1);
                    self.last = read_checked(file);
                    self.stamp = Some(stamp);
                }
            }
        }
        self.last
    }

    /// How many times the content was read (test seam of the re-read rule).
    #[must_use]
    pub fn content_reads(&self) -> u64 {
        self.reads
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

fn map_state_error(error: StateFileError) -> WriteError {
    match error {
        StateFileError::Insecure => WriteError::Insecure,
        StateFileError::Io | StateFileError::TooLarge => WriteError::Io,
    }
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
    // Read under the lock: a valid density is kept, anything untrusted falls back to 124.
    write_locked(path, uid, random, || {
        encode_setting(Setting {
            enabled,
            density: trusted_density(path, uid),
        })
    })
}

/// Writes how many dots the eyes have, under the same rules; they stay on or off.
///
/// # Errors
///
/// [`WriteError`].
pub fn set_density<R, E>(
    path: &Path,
    uid: u32,
    density: Density,
    random: &R,
) -> Result<(), WriteError>
where
    R: Deref,
    R::Target: Fn(&mut [u8]) -> Result<(), E>,
{
    write_locked(path, uid, random, || {
        encode_setting(Setting {
            enabled: matches!(read_setting(path, uid).0, LockEyes::On(_)),
            density,
        })
    })
}

/// Writes `text()`, called under `<path>.lock`, atomically (0600). Root is refused.
fn write_locked<R, E>(
    path: &Path,
    uid: u32,
    random: &R,
    text: impl FnOnce() -> String,
) -> Result<(), WriteError>
where
    R: Deref,
    R::Target: Fn(&mut [u8]) -> Result<(), E>,
{
    if uid == 0 {
        return Err(WriteError::Root);
    }
    let soos_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or(WriteError::Io)?;
    // The configuration directory (parent of `soos`) must exist and be private enough; it is
    // never created.
    check_parent_dir(soos_dir, uid).map_err(map_state_error)?;
    match DirBuilder::new().mode(0o700).create(soos_dir) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(_) => return Err(WriteError::Io),
    }
    let lock = try_lock_file(path, uid)
        .map_err(map_state_error)?
        .ok_or(WriteError::Locked)?;
    let written = write_atomic(path, soos_dir, text().as_bytes(), random).map_err(map_state_error);
    drop(lock);
    written
}
