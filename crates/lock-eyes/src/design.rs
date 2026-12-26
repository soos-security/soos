//! The design that soos shows on the lock screen (GitHub #924, spec
//! `AI/architect_spec_gnome_lock_designs.md` section 2; every locker since #1008): the per-user file
//! `$XDG_CONFIG_HOME/soos/lock-screen.toml`, read and written with the rules of `lock-eyes.toml`.
//!
//! The GNOME Shell extension reads the same file with its own reader. The grammar is one line of
//! TOML on purpose, so that both sides give the same answer (`tests/it/design_cases.txt`).

use std::ffi::OsStr;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use crate::{
    open_checked, read_bounded, setting_path, write_locked, OffReason, ParseError, WriteError,
};

/// Name of the setting file, next to `lock-eyes.toml`.
pub const DESIGN_FILE_NAME: &str = "lock-screen.toml";

/// What soos shows on the lock screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Design {
    /// Bands over the whole screen, behind the clock and the prompt.
    Curtain,
    /// An island with the logo at the top; the choice when there is none.
    #[default]
    Banner,
    /// The animated eyes of `lock-eyes.toml`'s companion.
    Eyes,
    /// Nothing but the notice of a remote camera view.
    Off,
}

impl Design {
    /// Every design, in the order of the settings.
    pub const ALL: [Self; 4] = [Self::Curtain, Self::Banner, Self::Eyes, Self::Off];

    /// Its word in the file.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Curtain => "curtain",
            Self::Banner => "banner",
            Self::Eyes => "eyes",
            Self::Off => "off",
        }
    }

    /// The design of a word of the file.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|design| design.word() == word)
    }
}

/// Parses the file: blank lines, comment lines, and exactly one line `design = "<word>"`.
///
/// # Errors
///
/// [`ParseError`].
pub fn parse_design(bytes: &[u8]) -> Result<Design, ParseError> {
    let text = std::str::from_utf8(bytes).map_err(|_| ParseError::Utf8)?;
    let mut lines = text
        .split('\n')
        .map(|line| trim(line.strip_suffix('\r').unwrap_or(line)))
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let (Some(line), None) = (lines.next(), lines.next()) else {
        return Err(ParseError::Invalid);
    };
    line.strip_prefix("design")
        .and_then(|rest| trim(rest).strip_prefix('='))
        .and_then(|rest| trim(rest).strip_prefix('"'))
        .and_then(|rest| rest.strip_suffix('"'))
        .and_then(Design::from_word)
        .ok_or(ParseError::Invalid)
}

/// Without the spaces and tabs at both ends.
fn trim(text: &str) -> &str {
    text.trim_matches([' ', '\t'])
}

/// The fixed text of the file.
#[must_use]
pub fn encode_design(design: Design) -> String {
    format!(
        "# soos lock screen (Docs/LOCKSCREEN_WIDGET.md section 17): curtain, banner, eyes or \
         off.\ndesign = \"{}\"\n",
        design.word()
    )
}

/// The path of the file, by the rule of [`setting_path`].
#[must_use]
pub fn design_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    setting_path(xdg_config_home, home).map(|path| path.with_file_name(DESIGN_FILE_NAME))
}

/// Bounded owner-checked read; `Ok(None)` when there is no file.
///
/// # Errors
///
/// Why the file is not used. The extension then shows [`Design::default`].
pub fn read_design(path: &Path, uid: u32) -> Result<Option<Design>, OffReason> {
    let bytes = match open_checked(path, uid) {
        Ok((file, _)) => read_bounded(file)?,
        Err(OffReason::NotConfigured) => return Ok(None),
        Err(reason) => return Err(reason),
    };
    parse_design(&bytes)
        .map(Some)
        .map_err(|_| OffReason::Invalid)
}

/// What to show for a user: the choice of the file, [`Design::default`] in any doubt.
#[must_use]
pub fn chosen_design(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>, uid: u32) -> Design {
    design_path(xdg_config_home, home)
        .and_then(|path| read_design(&path, uid).ok().flatten())
        .unwrap_or_default()
}

/// Writes the choice under `<path>.lock`, atomically (0600).
///
/// # Errors
///
/// [`WriteError`].
pub fn set_design<R, E>(path: &Path, uid: u32, design: Design, random: &R) -> Result<(), WriteError>
where
    R: Deref,
    R::Target: Fn(&mut [u8]) -> Result<(), E>,
{
    write_locked(path, uid, random, || encode_design(design))
}
