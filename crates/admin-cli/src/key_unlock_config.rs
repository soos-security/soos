//! `soos-admin key-unlock <mode> [--plain-stick on|off]`: the only writer of the `[hwkey] mode`
//! and `[hwkey] plain_stick` keys of `daemon.toml` (GitHub #817 PR 5, ADR 2026-12-18 "Physical
//! Security Key Sandbox Drop-ins and Review Follow-ups", amendment of the second part), used by
//! `scripts/setup.sh --key-unlock`.
//!
//! The command edits only a managed block, delimited by [`KEY_UNLOCK_BLOCK_BEGIN`] and
//! [`KEY_UNLOCK_BLOCK_END`]: right after an existing plain `[hwkey]` header line (keys only), or
//! appended with its own `[hwkey]` header when the file has no `[hwkey]` table. Only the
//! non-default keys are written (`mode` other than `off`, `plain_stick = true`); `off` without
//! the plain stick removes the block (soos-daemon's defaults), which restores the earlier bytes
//! except for a final newline that an earlier write added to a file without one. The mode names
//! and the plain-stick rule are those of `soos-hwkey` ([`soos_hwkey::KeyMode::parse`] and
//! [`soos_hwkey::KeyPolicy::new`], which soos-daemon applies), never a copy. `lock_on_removal`
//! is never written; a value set by hand is kept and reported. Every result must read back as
//! the request with every other key unchanged; otherwise nothing is written. Errors name keys
//! and paths, never a raw value of the file. Setup never handles a PIN or a pad: enrolment stays
//! `soos-admin key enroll` / `enroll-stick`.

use std::path::Path;

use soos_hwkey::{KeyMode, KeyPolicy};

use crate::config_write::{read_original, replace_file, strip_managed_block};
use crate::error::AdminCliError;

/// First line of the managed block.
pub const KEY_UNLOCK_BLOCK_BEGIN: &str = "# BEGIN soos-admin hwkey.mode";
/// Last line of the managed block.
pub const KEY_UNLOCK_BLOCK_END: &str = "# END soos-admin hwkey.mode";
/// The configuration file soos-daemon reads.
pub const DEFAULT_DAEMON_CONFIG: &str = soos_camera_v4l::daemon_config::DEFAULT_DAEMON_CONFIG_PATH;

/// The settings requested on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyUnlockRequest {
    /// `[hwkey] mode`.
    pub mode: KeyMode,
    /// `[hwkey] plain_stick` (only with [`KeyMode::KeyAndFace`]); `None` keeps the value the
    /// file gives soos-daemon now.
    pub plain_stick: Option<bool>,
}

/// How the file was changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyUnlockOutcome {
    /// Already as requested: not rewritten.
    Unchanged,
    /// The managed block was added, replaced or removed.
    Updated,
    /// The file did not exist and was created (mode 0644).
    Created,
}

/// The `[hwkey]` settings a file gives soos-daemon, as far as the sandbox drop-ins go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyUnlockState {
    /// `[hwkey] mode`.
    pub mode: KeyMode,
    /// `[hwkey] plain_stick`.
    pub plain_stick: bool,
    /// `[hwkey] lock_on_removal` (never written by this command).
    pub lock_on_removal: bool,
}

impl KeyUnlockState {
    /// Whether the FIDO2 drop-in (`DeviceAllow=char-hidraw rw`) is needed: a key mode, or the
    /// lock on removal.
    #[must_use]
    pub fn needs_fido2_access(&self) -> bool {
        self.mode != KeyMode::Off || self.lock_on_removal
    }

    /// Whether the plain-stick drop-in (`ReadWritePaths=`) is needed.
    #[must_use]
    pub fn needs_stick_access(&self) -> bool {
        self.plain_stick
    }

    /// The machine-readable line `scripts/setup.sh` reads to install or remove the drop-ins.
    #[must_use]
    pub fn drop_ins_line(&self) -> String {
        let on = |b: bool| if b { "on" } else { "off" };
        format!(
            "drop-ins: fido2={} stick={}",
            on(self.needs_fido2_access()),
            on(self.needs_stick_access())
        )
    }
}

fn key_error(message: impl Into<String>) -> AdminCliError {
    AdminCliError::KeyUnlock(message.into())
}

/// Parses a mode name with soos-daemon's own list.
///
/// # Errors
/// [`AdminCliError::KeyUnlock`] naming the accepted modes.
pub fn parse_mode(name: &str) -> Result<KeyMode, AdminCliError> {
    KeyMode::parse(name).ok_or_else(|| {
        let names: Vec<&str> = KeyMode::ALL.iter().map(|m| m.as_str()).collect();
        key_error(format!("the mode must be one of {}", names.join(", ")))
    })
}

/// The `[hwkey]` settings of a `daemon.toml` text as soos-daemon reads them; `None` when the
/// text does not parse, a key has the wrong type or names an unknown mode, or the plain stick
/// is set outside `key_and_face` (soos-daemon would refuse to start).
#[must_use]
pub fn parse_key_unlock(text: &str) -> Option<KeyUnlockState> {
    let root: toml::Table = text.parse().ok()?;
    let Some(hwkey) = root.get("hwkey") else {
        return Some(KeyUnlockState::default());
    };
    let hwkey = hwkey.as_table()?;
    let mode = match hwkey.get("mode") {
        None => KeyMode::Off,
        Some(value) => KeyMode::parse(value.as_str()?)?,
    };
    let flag = |key: &str| -> Option<bool> {
        match hwkey.get(key) {
            None => Some(false),
            Some(value) => value.as_bool(),
        }
    };
    let plain_stick = flag("plain_stick")?;
    let lock_on_removal = flag("lock_on_removal")?;
    KeyPolicy::new(mode, plain_stick, lock_on_removal).ok()?;
    Some(KeyUnlockState {
        mode,
        plain_stick,
        lock_on_removal,
    })
}

/// Whether `line` is a plain `[hwkey]` table header, optionally followed by a comment.
fn is_hwkey_header(line: &str) -> bool {
    line.trim()
        .strip_prefix("[hwkey]")
        .is_some_and(|rest| rest.trim().is_empty() || rest.trim_start().starts_with('#'))
}

/// Every key of `root` except the two written ones (an emptied `[hwkey]` dropped).
fn without_written_keys(mut root: toml::Table) -> toml::Table {
    if let Some(toml::Value::Table(hwkey)) = root.get_mut("hwkey") {
        hwkey.remove("mode");
        hwkey.remove("plain_stick");
        if hwkey.is_empty() {
            root.remove("hwkey");
        }
    }
    root
}

/// The new text of a `daemon.toml` whose current text is `original`, for `request`; `None`
/// when the file already says what is requested.
///
/// # Errors
///
/// [`AdminCliError::KeyUnlock`] when the plain stick (asked, or kept) would be on outside
/// `key_and_face`, the current settings are unreadable and the plain stick is kept, the
/// markers are unbalanced or repeated, the text is not TOML, the keys are set by hand outside
/// the block with other values, `[hwkey]` is defined other than by a plain header line, or the
/// result would not read back as the request with every other key unchanged.
pub fn render_key_unlock(
    original: &str,
    request: KeyUnlockRequest,
) -> Result<Option<String>, AdminCliError> {
    let plain_stick = match request.plain_stick {
        Some(on) => on,
        None => {
            parse_key_unlock(original)
                .ok_or_else(|| {
                    key_error(
                        "the current [hwkey] settings do not load in soos-daemon; give \
                         --plain-stick on or off",
                    )
                })?
                .plain_stick
        }
    };
    KeyPolicy::new(request.mode, plain_stick, false).map_err(|e| {
        key_error(format!(
            "{e}; give --plain-stick off with any other mode than key_and_face"
        ))
    })?;
    let stripped = strip_managed_block(original, KEY_UNLOCK_BLOCK_BEGIN, KEY_UNLOCK_BLOCK_END)
        .ok_or_else(|| {
            key_error(
                "the managed [hwkey] mode block markers are unbalanced or repeated; fix the \
                 file by hand",
            )
        })?;
    let root: toml::Table = stripped.parse().map_err(|_| {
        key_error("the configuration does not parse as TOML; fix it before changing the mode")
    })?;
    let hwkey = root.get("hwkey");
    if hwkey.is_some_and(|v| !v.is_table()) {
        return Err(key_error("[hwkey] is not a table; fix the file by hand"));
    }
    let by_hand = hwkey
        .and_then(toml::Value::as_table)
        .is_some_and(|t| t.contains_key("mode") || t.contains_key("plain_stick"));
    let reads_as_requested = |text: &str| {
        parse_key_unlock(text)
            .is_some_and(|s| s.mode == request.mode && s.plain_stick == plain_stick)
    };
    if by_hand {
        if stripped == original && reads_as_requested(original) {
            return Ok(None);
        }
        return Err(key_error(
            "[hwkey] mode or plain_stick is set outside the managed block with other settings; \
             edit them there by hand",
        ));
    }
    let mut keys = String::new();
    if request.mode != KeyMode::Off {
        keys.push_str(&format!("mode = \"{}\"\n", request.mode.as_str()));
    }
    if plain_stick {
        keys.push_str("plain_stick = true\n");
    }
    let text = if keys.is_empty() {
        stripped.clone()
    } else if hwkey.is_some() {
        let block = format!("{KEY_UNLOCK_BLOCK_BEGIN}\n{keys}{KEY_UNLOCK_BLOCK_END}\n");
        insert_after_hwkey_header(&stripped, &block)?
    } else {
        let block = format!("{KEY_UNLOCK_BLOCK_BEGIN}\n[hwkey]\n{keys}{KEY_UNLOCK_BLOCK_END}\n");
        let mut text = stripped.clone();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&block);
        text
    };
    let reread: Option<toml::Table> = text.parse().ok();
    let keeps_the_rest = reread.map(without_written_keys) == Some(without_written_keys(root));
    if !keeps_the_rest || !reads_as_requested(&text) {
        return Err(key_error(
            "the updated configuration would not load as requested in soos-daemon; nothing was \
             written",
        ));
    }
    Ok((text != original).then_some(text))
}

/// `text` with `block` inserted right after its single plain `[hwkey]` header line.
fn insert_after_hwkey_header(text: &str, block: &str) -> Result<String, AdminCliError> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let headers: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| is_hwkey_header(l))
        .map(|(i, _)| i)
        .collect();
    let [at] = headers.as_slice() else {
        return Err(key_error(
            "[hwkey] is not defined by one plain `[hwkey]` header line (inline table or dotted \
             keys); add the keys by hand",
        ));
    };
    let mut out = String::with_capacity(text.len().saturating_add(block.len()).saturating_add(1));
    for (i, line) in lines.iter().enumerate() {
        out.push_str(line);
        if i == *at {
            if !line.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(block);
        }
    }
    Ok(out)
}

/// Sets the mode in `config_path`: reads it without following a symbolic link (bounded),
/// renders the managed block with [`render_key_unlock`] and replaces the file atomically (mode
/// kept, 0644 for a new file). `off` (without the plain stick) on a missing file creates
/// nothing. Returns the outcome and the settings the file now gives soos-daemon.
///
/// # Errors
///
/// [`AdminCliError::KeyUnlock`]; the file is then unchanged.
pub fn write_key_unlock(
    config_path: &Path,
    request: KeyUnlockRequest,
) -> Result<(KeyUnlockOutcome, KeyUnlockState), AdminCliError> {
    let original = read_original(config_path, AdminCliError::KeyUnlock)?;
    let current = original.as_ref().map_or("", |o| o.text.as_str());
    let Some(text) = render_key_unlock(current, request)? else {
        let state = parse_key_unlock(current)
            .ok_or_else(|| key_error("the [hwkey] table does not load in soos-daemon"))?;
        return Ok((KeyUnlockOutcome::Unchanged, state));
    };
    let state = parse_key_unlock(&text)
        .ok_or_else(|| key_error("the [hwkey] table would not load in soos-daemon"))?;
    replace_file(
        config_path,
        &text,
        original.as_ref(),
        AdminCliError::KeyUnlock,
    )?;
    let outcome = if original.is_some() {
        KeyUnlockOutcome::Updated
    } else {
        KeyUnlockOutcome::Created
    };
    Ok((outcome, state))
}
