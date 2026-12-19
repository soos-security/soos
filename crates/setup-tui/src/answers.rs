//! Strict, bounded answers file of the non-interactive mode (TOML, unknown keys refused).

use std::fs;
use std::io::Read;
use std::path::Path;

use serde::Deserialize;

use crate::WizardError;

/// Largest accepted answers file, in bytes.
pub const MAX_ANSWERS_BYTES: usize = 16 * 1024;

/// Question set of the interactive front end (owner decision of 2026-12-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// The minimum questions; every other decision keeps its recommended default.
    #[default]
    Normal,
    /// Every decision is asked.
    Advanced,
}

/// Answers of a non-interactive run. An absent key is not answered: `setup.sh` then keeps its
/// own rule for it (current state, or its default).
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answers {
    /// Question set of the interactive front end.
    pub mode: Option<Mode>,
    /// Account to give socket access and to enroll (`--user`).
    pub user: Option<String>,
    /// Face enrollment (`false` emits `--no-enroll`).
    pub enroll: Option<bool>,
    /// Presence auto-unlock (`--presence`).
    pub presence: Option<bool>,
    /// Presence absence lock, the maximum security mode (`--absence-lock`, GitHub #811).
    pub absence_lock: Option<bool>,
    /// Delay of the absence lock in seconds (`--absence-lock-delay`); needs
    /// `absence_lock = true`; soos-daemon's default when absent, its range checked by
    /// `soos-admin absence-lock`.
    pub absence_lock_delay_s: Option<u32>,
    /// Experimental ultrasonic sonar of the absence lock (`--sonar`, GitHub #819 PR 4); off by
    /// default, asked in the Advanced mode only and only with `absence_lock = true`.
    pub sonar: Option<bool>,
    /// Opt-in eye-state model of the double blink (`--eye-model`, GitHub #881): downloaded,
    /// verified and attested by `setup.sh`; asked in the Advanced mode only, and only when
    /// `daemon.toml` already asks for the double blink.
    pub eye_model: Option<bool>,
    /// Physical security key unlock, `[hwkey] mode` (`--key-unlock`, GitHub #817): one of
    /// [`crate::decisions::KEY_UNLOCK_MODES`]; absent keeps the current mode.
    pub key_unlock: Option<String>,
    /// Plain USB stick with the face (`--key-plain-stick`); needs `key_unlock`; absent keeps
    /// the current value.
    pub key_plain_stick: Option<bool>,
    /// Lock-screen face-scan widget (`--lock-widget`).
    pub lock_widget: Option<bool>,
    /// Phone companion (`false` emits `--no-remote`).
    pub companion: Option<bool>,
    /// Tailscale login (`--tailscale-login`).
    pub tailscale_login: Option<String>,
    /// Tailscale node name `<pc>.<tailnet>.ts.net` (`--rp-id`).
    pub rp_id: Option<String>,
    /// Internet access through Tailscale Funnel (`--funnel`).
    pub funnel: Option<bool>,
    /// Unlock from the phone with a passkey (`--remote-unlock`).
    pub remote_unlock: Option<bool>,
    /// Failed-password alerts (`--password-alerts`).
    pub password_alerts: Option<bool>,
    /// Push notifications (`--push`).
    pub push: Option<bool>,
    /// Back-online notification (`--offline-alerts`).
    pub offline_alerts: Option<bool>,
    /// Live camera view (`--camera-view`).
    pub camera_view: Option<bool>,
    /// Camera view over Funnel (`--camera-view-funnel`).
    pub camera_view_funnel: Option<bool>,
    /// Ring this PC from the phone (`--ring`).
    pub ring: Option<bool>,
}

/// Parses an answers file; refuses an oversized text, broken TOML, a wrong type or an unknown
/// key with a fixed error that never echoes the text.
pub fn parse_answers(text: &str) -> Result<Answers, WizardError> {
    if text.len() > MAX_ANSWERS_BYTES {
        return Err(WizardError::AnswersTooLarge {
            max: MAX_ANSWERS_BYTES,
        });
    }
    toml::from_str(text).map_err(|_| WizardError::AnswersInvalid)
}

/// Loads an answers file: a regular file only (never through a symbolic link, never a FIFO),
/// at most [`MAX_ANSWERS_BYTES`] bytes, UTF-8.
pub fn load_answers(path: &Path) -> Result<Answers, WizardError> {
    let meta = fs::symlink_metadata(path).map_err(|_| WizardError::AnswersUnreadable)?;
    if !meta.file_type().is_file() {
        return Err(WizardError::AnswersNotRegularFile);
    }
    let file = fs::File::open(path).map_err(|_| WizardError::AnswersUnreadable)?;
    // Re-check the opened file: the path may have been swapped after the first check.
    let opened = file
        .metadata()
        .map_err(|_| WizardError::AnswersUnreadable)?;
    if !opened.file_type().is_file() {
        return Err(WizardError::AnswersNotRegularFile);
    }
    let mut bytes = Vec::new();
    let limit = u64::try_from(MAX_ANSWERS_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    file.take(limit)
        .read_to_end(&mut bytes)
        .map_err(|_| WizardError::AnswersUnreadable)?;
    if bytes.len() > MAX_ANSWERS_BYTES {
        return Err(WizardError::AnswersTooLarge {
            max: MAX_ANSWERS_BYTES,
        });
    }
    let text = String::from_utf8(bytes).map_err(|_| WizardError::AnswersUnreadable)?;
    parse_answers(&text)
}
