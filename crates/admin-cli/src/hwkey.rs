//! `soos-admin key enroll | list | revoke | purge` (GitHub #817; ADR 2026-12-12 "Physical
//! Security Key Unlock (FIDO2) and Lock on Removal" and ADR 2026-12-12 "Physical Security Key
//! Transport and Enrolment").
//!
//! Root only: the store is root-owned `0600` under `/var/lib/soos/hwkey/`. `list` prints the
//! key id, user, label, kind, status and whether a plain stick was found copied, never a
//! credential id, public key, pad or counter. `revoke` marks the key revoked for ever (atomic
//! write under the store lock); a revoked key stays listed for the audit trail until `purge`
//! removes every revoked record. `enroll` runs on a terminal: the PIN is read without echo,
//! the CTAP2 PIN/UV auth protocol runs in this root process, the key is touched, and the
//! credential is stored; nothing is stored on any failure, and the credential id, the public
//! key and the PIN are never printed.

use std::path::Path;
use std::time::Instant;

use serde::Serialize;
use soos_hwkey::{KeyId, KeyListing, Label, StoreError, UserName};
use soos_hwkey_adapter::hidraw::{discover, FidoDevice};
use soos_hwkey_adapter::{
    CredentialMaker, CredentialStoreFile, EnrollError, EnrollRequest, Pin, StoreFileError,
};

/// The production store directory.
pub const DEFAULT_HWKEY_DIR: &str = soos_hwkey_adapter::HWKEY_DIR;

/// A refused `key` command; carries no credential material.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyCommandError {
    /// Not run as root.
    #[error("managing physical keys needs root (use sudo)")]
    NotRoot,
    /// The key id is not 32 lowercase hex digits.
    #[error("invalid key id (expected the 32 hex digits shown by `soos-admin key list`)")]
    InvalidKeyId,
    /// The store refused the operation.
    #[error("{0}")]
    Store(StoreFileError),
    /// `enroll` needs an interactive terminal (the PIN prompt and the touch).
    #[error("enrolling a key needs an interactive terminal")]
    NotATerminal,
    /// The user name is not a valid account name.
    #[error("invalid user name")]
    InvalidUser,
    /// The label is not `[A-Za-z0-9._-]{1,32}`.
    #[error("invalid label (1 to 32 characters: letters, digits, '.', '_' or '-')")]
    InvalidLabel,
    /// No FIDO2 key is plugged in.
    #[error("no FIDO2 security key found: plug one in")]
    NoKey,
    /// Several FIDO2 keys are plugged in and none was chosen.
    #[error("several FIDO2 keys are plugged in: keep one, or choose one with --device hidrawN")]
    SeveralKeys,
    /// `--device` names no FIDO2 key.
    #[error("--device does not name a plugged-in FIDO2 key")]
    NoSuchDevice,
    /// The hidraw devices could not be listed.
    #[error("FIDO2 keys could not be listed")]
    Discovery,
    /// The PIN could not be read, or is not a valid key PIN.
    #[error("the PIN could not be read, or is shorter than 4 or longer than 63 characters")]
    Pin,
    /// The enrolment was refused; nothing was stored.
    #[error("{0}; nothing was stored")]
    Enroll(EnrollError),
}

/// Refuses an enrolment without an interactive terminal.
///
/// # Errors
/// [`KeyCommandError::NotATerminal`].
pub fn require_terminal(stdin_is_terminal: bool) -> Result<(), KeyCommandError> {
    if stdin_is_terminal {
        Ok(())
    } else {
        Err(KeyCommandError::NotATerminal)
    }
}

/// Refuses anyone but root.
///
/// # Errors
/// [`KeyCommandError::NotRoot`].
pub fn require_root(euid: u32) -> Result<(), KeyCommandError> {
    if euid == 0 {
        Ok(())
    } else {
        Err(KeyCommandError::NotRoot)
    }
}

/// One listed key, as printed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyRow {
    /// The key id.
    pub key_id: String,
    /// The user.
    pub user: String,
    /// The label.
    pub label: String,
    /// `fido2` or `stick`.
    pub kind: &'static str,
    /// `active` or `revoked`.
    pub status: &'static str,
    /// A plain stick whose copy was detected; shown together with the status (review MINOR-7
    /// of #817: a revoked and compromised key shows both).
    pub compromised: bool,
}

impl KeyRow {
    /// The STATUS column: `active`, `revoked`, `active, compromised` or
    /// `revoked, compromised`.
    #[must_use]
    pub fn status_text(&self) -> String {
        if self.compromised {
            format!("{}, compromised", self.status)
        } else {
            self.status.to_owned()
        }
    }
}

impl From<&KeyListing> for KeyRow {
    fn from(listing: &KeyListing) -> Self {
        Self {
            key_id: listing.key_id.to_hex(),
            user: listing.user.as_str().to_owned(),
            label: listing.label.as_str().to_owned(),
            kind: listing.kind.as_str(),
            status: listing.status.as_str(),
            compromised: listing.compromised,
        }
    }
}

/// The enrolled keys of the store in `dir`.
///
/// # Errors
/// [`KeyCommandError::Store`].
pub fn list(dir: &std::path::Path) -> Result<Vec<KeyRow>, KeyCommandError> {
    let store = CredentialStoreFile::new(dir)
        .load()
        .map_err(KeyCommandError::Store)?;
    Ok(store.listing().iter().map(KeyRow::from).collect())
}

/// Revokes `key_id` in the store in `dir`; returns the revoked row.
///
/// # Errors
/// [`KeyCommandError::InvalidKeyId`] or [`KeyCommandError::Store`] (unknown or already revoked
/// key included).
pub fn revoke(dir: &std::path::Path, key_id: &str) -> Result<KeyRow, KeyCommandError> {
    let id = KeyId::parse(key_id).map_err(|_| KeyCommandError::InvalidKeyId)?;
    CredentialStoreFile::new(dir)
        .update(|store| {
            store.revoke(&id)?;
            store
                .listing()
                .iter()
                .find(|l| l.key_id == id)
                .map(KeyRow::from)
                .ok_or(StoreError::NotFound)
        })
        .map_err(KeyCommandError::Store)
}

/// Removes every revoked record from the store in `dir` (review MINOR-5 of #817); returns how
/// many were removed.
///
/// # Errors
/// [`KeyCommandError::Store`].
pub fn purge(dir: &Path) -> Result<usize, KeyCommandError> {
    CredentialStoreFile::new(dir)
        .update(|store| Ok(store.purge_revoked()))
        .map_err(KeyCommandError::Store)
}

/// The validated user and label of an enrolment.
///
/// # Errors
/// [`KeyCommandError::InvalidUser`] or [`KeyCommandError::InvalidLabel`].
pub fn parse_enroll_names(user: &str, label: &str) -> Result<(UserName, Label), KeyCommandError> {
    let user = UserName::parse(user).map_err(|_| KeyCommandError::InvalidUser)?;
    let label = Label::parse(label).map_err(|_| KeyCommandError::InvalidLabel)?;
    Ok((user, label))
}

/// Checks the store rules before the PIN is asked (the enrolment checks again under the
/// store lock).
///
/// # Errors
/// [`KeyCommandError::Store`].
pub fn check_enroll(dir: &Path, user: &UserName, label: &Label) -> Result<(), KeyCommandError> {
    CredentialStoreFile::new(dir)
        .load()
        .map_err(KeyCommandError::Store)?
        .can_enroll(user, label)
        .map_err(|e| KeyCommandError::Store(StoreFileError::Store(e)))
}

/// The FIDO2 key to enrol under `class_dir`: the one plugged in, or the `hidrawN` named by
/// `device`.
///
/// # Errors
/// [`KeyCommandError::NoKey`], [`KeyCommandError::SeveralKeys`],
/// [`KeyCommandError::NoSuchDevice`] or [`KeyCommandError::Discovery`].
pub fn choose_device(
    class_dir: &Path,
    device: Option<&str>,
) -> Result<FidoDevice, KeyCommandError> {
    let devices = discover(class_dir).map_err(|_| KeyCommandError::Discovery)?;
    match device {
        Some(node) => devices
            .into_iter()
            .find(|d| d.node() == node)
            .ok_or(KeyCommandError::NoSuchDevice),
        None => {
            let mut devices = devices.into_iter();
            match (devices.next(), devices.next()) {
                (None, _) => Err(KeyCommandError::NoKey),
                (Some(only), None) => Ok(only),
                (Some(_), Some(_)) => Err(KeyCommandError::SeveralKeys),
            }
        }
    }
}

/// Enrols the key behind `maker` for `user` with `label` into the store in `dir`; returns the
/// row of the new key. `before_touch` runs when the key waits for the touch.
///
/// # Errors
/// [`KeyCommandError::Enroll`]; nothing is stored.
pub fn enroll_with(
    dir: &Path,
    user: &UserName,
    label: &Label,
    maker: &mut impl CredentialMaker,
    pin: &Pin,
    deadline: Instant,
    before_touch: impl FnOnce(),
) -> Result<KeyRow, KeyCommandError> {
    let store = CredentialStoreFile::new(dir);
    let key_id = soos_hwkey_adapter::enroll(
        &store,
        EnrollRequest { user, label },
        maker,
        pin,
        deadline,
        before_touch,
    )
    .map_err(KeyCommandError::Enroll)?;
    store
        .load()
        .map_err(KeyCommandError::Store)?
        .listing()
        .iter()
        .find(|l| l.key_id == key_id)
        .map(KeyRow::from)
        .ok_or(KeyCommandError::Store(StoreFileError::Store(
            StoreError::NotFound,
        )))
}

/// Longest PIN line read from the terminal (bytes, newline included).
pub const MAX_PIN_LINE: usize = 256;

/// Reads one line into the fixed buffer `buf` through `read` (one byte per call, so no reader
/// buffers a copy of the PIN; review MINOR-3 of #817) and returns its length without the line
/// end (`\n` or `\r\n`).
///
/// # Errors
/// [`KeyCommandError::Pin`] for a read error, an end of input before the line end, or a line
/// longer than [`MAX_PIN_LINE`].
pub fn read_pin_line(
    mut read: impl FnMut(&mut [u8]) -> std::io::Result<usize>,
    buf: &mut [u8; MAX_PIN_LINE],
) -> Result<usize, KeyCommandError> {
    let mut len = 0usize;
    loop {
        let Some(slot) = buf.get_mut(len..len.saturating_add(1)) else {
            return Err(KeyCommandError::Pin);
        };
        match read(slot) {
            Ok(1) => {}
            Ok(_) => return Err(KeyCommandError::Pin),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(KeyCommandError::Pin),
        }
        if buf.get(len) == Some(&b'\n') {
            let before = len.checked_sub(1);
            if let Some(before) = before.filter(|&at| buf.get(at) == Some(&b'\r')) {
                return Ok(before);
            }
            return Ok(len);
        }
        len = len.saturating_add(1);
    }
}

/// Reads one PIN line from the terminal on `input` with echo turned off (restored on every
/// path), at most [`MAX_PIN_LINE`] bytes, into a fixed zeroized buffer read straight from the
/// descriptor.
///
/// # Errors
/// [`KeyCommandError::NotATerminal`] when echo cannot be turned off,
/// [`KeyCommandError::Pin`] for an unreadable or invalid PIN.
pub fn read_pin_without_echo(input: &std::io::Stdin) -> Result<Pin, KeyCommandError> {
    use nix::sys::termios::{tcgetattr, tcsetattr, LocalFlags, SetArg};
    use std::os::fd::AsRawFd;
    let original = tcgetattr(input).map_err(|_| KeyCommandError::NotATerminal)?;
    let mut silent = original.clone();
    silent.local_flags.remove(LocalFlags::ECHO);
    silent.local_flags.insert(LocalFlags::ECHONL);
    tcsetattr(input, SetArg::TCSANOW, &silent).map_err(|_| KeyCommandError::NotATerminal)?;
    let fd = input.as_raw_fd();
    let mut buf = zeroize::Zeroizing::new([0u8; MAX_PIN_LINE]);
    let read = read_pin_line(
        |slot| nix::unistd::read(fd, slot).map_err(std::io::Error::from),
        &mut buf,
    );
    let _ = tcsetattr(input, SetArg::TCSANOW, &original);
    let len = read?;
    let line = buf.get(..len).ok_or(KeyCommandError::Pin)?;
    Pin::from_bytes(line).map_err(|_| KeyCommandError::Pin)
}

/// Restores the terminal echo of `input` when the process is interrupted (Ctrl-C, `SIGTERM`,
/// `SIGHUP`, `SIGQUIT`) from now on (the review suggestion on #817 PR 2): the signals are
/// blocked in this thread (and the threads it spawns) and one helper thread waits for them,
/// restores the terminal settings read now and exits with status 130. Best effort: without a
/// terminal or a thread, nothing changes. Call it before the PIN is read, from the main thread,
/// before any other thread is spawned.
pub fn restore_echo_on_interrupt(input: &std::io::Stdin) {
    use nix::sys::signal::{SigSet, Signal};
    use nix::sys::termios::{tcgetattr, tcsetattr, SetArg};
    let Ok(original) = tcgetattr(input) else {
        return;
    };
    let mut set = SigSet::empty();
    for signal in [
        Signal::SIGINT,
        Signal::SIGTERM,
        Signal::SIGHUP,
        Signal::SIGQUIT,
    ] {
        set.add(signal);
    }
    if set.thread_block().is_err() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("soos-admin-echo".into())
        .spawn(move || {
            if set.wait().is_ok() {
                let _ = tcsetattr(std::io::stdin(), SetArg::TCSANOW, &original);
                std::process::exit(130);
            }
        });
    if spawned.is_err() {
        let _ = set.thread_unblock();
    }
}

/// The table form of `key list`.
#[must_use]
pub fn format_table(rows: &[KeyRow]) -> String {
    if rows.is_empty() {
        return "No physical key enrolled.\n".to_owned();
    }
    let mut out = format!(
        "{:<32}  {:<12}  {:<16}  {:<5}  {}\n",
        "KEY ID", "USER", "LABEL", "KIND", "STATUS"
    );
    for row in rows {
        out.push_str(&format!(
            "{:<32}  {:<12}  {:<16}  {:<5}  {}\n",
            row.key_id,
            row.user,
            row.label,
            row.kind,
            row.status_text()
        ));
    }
    out
}

/// The JSON form of `key list`.
#[must_use]
pub fn format_json(rows: &[KeyRow]) -> String {
    serde_json::to_string(rows).unwrap_or_else(|_| "[]".to_owned())
}
