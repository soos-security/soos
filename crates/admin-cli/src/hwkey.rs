//! `soos-admin key enroll | enroll-stick | list | revoke | purge` (GitHub #817; ADR 2026-12-12
//! "Physical Security Key Unlock (FIDO2) and Lock on Removal", ADR 2026-12-12 "Physical
//! Security Key Transport and Enrolment" and ADR 2026-12-18 "Physical Security Key Plain-Stick
//! I/O").
//!
//! Root only: the store is root-owned `0600` under `/var/lib/soos/hwkey/`. `list` prints the
//! key id, user, label, kind, status and whether a plain stick was found copied, never a
//! credential id, public key, pad or counter. `revoke` marks the key revoked for ever (atomic
//! write under the store lock); a revoked key stays listed for the audit trail until `purge`
//! removes every revoked record. `enroll` runs on a terminal: the PIN is read without echo,
//! the CTAP2 PIN/UV auth protocol runs in this root process, the key is touched, and the
//! credential is stored; nothing is stored on any failure, and the credential id, the public
//! key and the PIN are never printed. A key that cannot unlock (no PIN protocol 2) is enrolled for
//! lock on removal only, after [`LOCK_ONLY_WARNING`]. `enroll-stick` writes the first pad of a plain USB stick
//! found by its filesystem UUID and stores its record, only after the owner acknowledged that
//! a plain stick can be copied ([`STICK_COPY_WARNING`]); the pad is never printed.

use std::path::Path;
use std::time::Instant;

use serde::Serialize;
use soos_hwkey::{KeyId, KeyListing, Label, PadSecret, StoreError, UserName, VolumeId};
use soos_hwkey_adapter::hidraw::{discover, FidoDevice};
use soos_hwkey_adapter::{
    CredentialMaker, CredentialStoreFile, EnrollError, EnrollRequest, KeyUse, Pin,
    StickEnrollError, StickEnrollRequest, StickLocator, StoreFileError,
};

/// What `enroll` prints before the touch for a key that can never unlock (GitHub #931).
pub const LOCK_ONLY_WARNING: &str = "WARNING: this key cannot unlock with soos: it does not \
offer PIN protocol 2, which every unlock needs. It can only be used for lock on removal \
([hwkey] lock_on_removal = true): the session is locked when the key is unplugged. To stop \
here, do not touch the key, or press Ctrl-C: nothing is stored.";

/// The plain-stick warning `enroll-stick` prints (GitHub #817: the owner must be told plainly).
pub const STICK_COPY_WARNING: &str = "WARNING: a plain USB stick is not a security key. Anyone \
who holds it for a moment can copy it (for example with dd), and soos detects the copy only \
after the genuine stick was used again. soos therefore accepts the stick only together with \
the face ([hwkey] mode = \"key_and_face\" and plain_stick = true), never on its own. A \
plugged stick needs no touch and no PIN: against programs running in your own session (for \
example malware calling sudo while you face the camera) it adds nothing to the face, and on a \
FAT stick mounted for your user those programs can read and copy it. Prefer a FIDO2 security \
key.";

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
    /// `enroll-stick` without `--accept-copy-risk`.
    #[error("a plain USB stick can be copied and is accepted only with the face: read the warning and add --accept-copy-risk")]
    CopyRiskNotAccepted,
    /// The filesystem UUID is invalid.
    #[error(
        "invalid filesystem UUID (letters, digits and '-', as `lsblk -o NAME,UUID` prints it)"
    )]
    InvalidVolume,
    /// The random source failed.
    #[error("the random source failed; nothing was stored")]
    Random,
    /// The stick enrolment was refused; nothing was stored.
    #[error("{0}; nothing was stored")]
    EnrollStick(StickEnrollError),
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
/// many were removed. The rotation lock files of plain sticks no longer in the store are then
/// removed too (GitHub #817 PR 5; best effort: a lock file left behind is an empty file, never
/// a credential).
///
/// # Errors
/// [`KeyCommandError::Store`].
pub fn purge(dir: &Path) -> Result<usize, KeyCommandError> {
    let store = CredentialStoreFile::new(dir);
    let removed = store
        .update(|store| Ok(store.purge_revoked()))
        .map_err(KeyCommandError::Store)?;
    let _ = store.prune_stick_locks();
    Ok(removed)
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

/// The validated names of a stick enrolment, once the copy risk is acknowledged.
///
/// # Errors
/// [`KeyCommandError::CopyRiskNotAccepted`], [`KeyCommandError::InvalidUser`],
/// [`KeyCommandError::InvalidLabel`] or [`KeyCommandError::InvalidVolume`].
pub fn parse_stick_enroll(
    user: &str,
    label: &str,
    uuid: &str,
    accept_copy_risk: bool,
) -> Result<(UserName, Label, VolumeId), KeyCommandError> {
    if !accept_copy_risk {
        return Err(KeyCommandError::CopyRiskNotAccepted);
    }
    let (user, label) = parse_enroll_names(user, label)?;
    let volume = VolumeId::parse(uuid).map_err(|_| KeyCommandError::InvalidVolume)?;
    Ok((user, label, volume))
}

/// Enrols the mounted plain stick `volume` (found through `locator`) for `user` with `label`
/// into the store in `dir`, as `key_id` with the first pad `first`; returns the new row.
///
/// # Errors
/// [`KeyCommandError::EnrollStick`] or [`KeyCommandError::Store`]; nothing is stored.
pub fn enroll_stick_with(
    dir: &Path,
    locator: &StickLocator,
    names: (&UserName, &Label, &VolumeId),
    key_id: KeyId,
    first: PadSecret,
) -> Result<KeyRow, KeyCommandError> {
    let (user, label, volume) = names;
    let store = CredentialStoreFile::new(dir);
    let key_id = soos_hwkey_adapter::enroll_stick(
        &store,
        locator,
        &StickEnrollRequest {
            user,
            label,
            volume,
        },
        key_id,
        first,
    )
    .map_err(KeyCommandError::EnrollStick)?;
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

/// `enroll-stick` with a random key id and first pad.
///
/// # Errors
/// [`KeyCommandError::Random`] or those of [`enroll_stick_with`].
pub fn enroll_stick(
    dir: &Path,
    locator: &StickLocator,
    names: (&UserName, &Label, &VolumeId),
) -> Result<KeyRow, KeyCommandError> {
    let key_id = soos_hwkey_adapter::random::key_id().map_err(|_| KeyCommandError::Random)?;
    let first = soos_hwkey_adapter::random::pad_secret().map_err(|_| KeyCommandError::Random)?;
    enroll_stick_with(dir, locator, names, key_id, first)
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

/// Runs [`enroll_with`] and writes to `out` what the owner must read: [`LOCK_ONLY_WARNING`]
/// before the touch when the key cannot unlock, the touch prompt, then what was enrolled.
///
/// # Errors
/// [`KeyCommandError::Enroll`] or [`KeyCommandError::Store`]; nothing is stored.
pub fn enroll_and_report(
    dir: &Path,
    user: &UserName,
    label: &Label,
    maker: &mut impl CredentialMaker,
    pin: &Pin,
    deadline: Instant,
    out: &mut impl std::io::Write,
) -> Result<(), KeyCommandError> {
    let info = maker
        .info(deadline)
        .map_err(|e| KeyCommandError::Enroll(EnrollError::Authenticator(e)))?;
    let key_use = KeyUse::of(&info);
    let row = enroll_with(dir, user, label, maker, pin, deadline, || {
        if key_use == KeyUse::LockOnRemovalOnly {
            let _ = writeln!(out, "{LOCK_ONLY_WARNING}");
        }
        let _ = writeln!(out, "Touch the security key now.");
    })?;
    let key = format!("Key {} ({} of {})", row.key_id, row.label, row.user);
    let _ = match key_use {
        KeyUse::Unlock => writeln!(out, "[OK] {key} enrolled."),
        KeyUse::LockOnRemovalOnly => writeln!(
            out,
            "[WARN] {key} stored for lock on removal only. It cannot unlock with soos."
        ),
    };
    Ok(())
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

/// The security key unlock line of `soos-admin status` (GitHub #817 PR 3, review MINOR-5):
/// `[hwkey] mode` of the daemon configuration at `path`, flagged when
/// `[dispatcher] connection_timeout_ms` is below [`soos_hwkey::KEY_MODE_MIN_TIMEOUT_MS`] (the
/// key search and the touch may not fit, so key unlocks fail closed). Only the mode and fixed
/// text are shown, never a raw value of the file.
#[must_use]
pub fn key_unlock_summary(path: &Path) -> String {
    use soos_camera_v4l::daemon_config::{read_daemon_config_text, DaemonConfigError};
    match read_daemon_config_text(path) {
        Ok(text) => key_unlock_summary_of(&text),
        Err(DaemonConfigError::NotFound) => "off".to_string(),
        Err(DaemonConfigError::Unreadable(std::io::ErrorKind::PermissionDenied)) => {
            "unknown (permission denied; run as root)".to_string()
        }
        Err(_) => "unknown (daemon.toml unreadable)".to_string(),
    }
}

/// [`key_unlock_summary`] of a `daemon.toml` text.
#[must_use]
pub fn key_unlock_summary_of(text: &str) -> String {
    const UNKNOWN: &str = "unknown (invalid [hwkey] mode or [dispatcher] connection_timeout_ms: \
                           soos-daemon refuses to start)";
    let Ok(root) = text.parse::<toml::Table>() else {
        return UNKNOWN.to_string();
    };
    let mode = match root.get("hwkey").and_then(|t| t.get("mode")) {
        None => soos_hwkey::KeyMode::Off,
        Some(toml::Value::String(name)) => match soos_hwkey::KeyMode::parse(name) {
            Some(mode) => mode,
            None => return UNKNOWN.to_string(),
        },
        Some(_) => return UNKNOWN.to_string(),
    };
    let timeout_ms = match root
        .get("dispatcher")
        .and_then(|t| t.get("connection_timeout_ms"))
    {
        // The daemon's default and bounds (`DEFAULT_CONNECTION_TIMEOUT_MS`,
        // `MIN_CONNECTION_TIMEOUT_MS..=MAX_CONNECTION_TIMEOUT_MS` of `soos-daemon`).
        None => 2_500,
        Some(toml::Value::Integer(ms)) => match u64::try_from(*ms) {
            Ok(ms) if (100..=10_000).contains(&ms) => ms,
            _ => return UNKNOWN.to_string(),
        },
        Some(_) => return UNKNOWN.to_string(),
    };
    if mode == soos_hwkey::KeyMode::Off {
        return "off".to_string();
    }
    if timeout_ms < soos_hwkey::KEY_MODE_MIN_TIMEOUT_MS {
        format!(
            "{} (connection_timeout_ms too short for the key touch: raise it and the PAM \
             timeout_ms to {} ms, or key unlocks fail closed)",
            mode.as_str(),
            soos_hwkey::KEY_MODE_MIN_TIMEOUT_MS
        )
    } else {
        mode.as_str().to_string()
    }
}

/// The lock-on-removal status file of the daemon, next to its socket (equals
/// `soos_daemon::hwkey::HWKEY_STATUS_FILE`).
pub const HWKEY_STATUS_FILE: &str = "hwkey-status";
/// Largest status file read.
const MAX_HWKEY_STATUS_LEN: usize = 64;

/// The `Key Removal Lock:` line of `soos-admin status` (GitHub #817 PR 5; owner decision of
/// 2026-12-12: an unreadable sysfs never locks and shows as `unknown`): the daemon's
/// `<runtime_dir>/hwkey-status`, read bounded, without following a link or blocking on a FIFO.
/// Enums only: the file names no key, device or user.
#[must_use]
pub fn removal_summary(runtime_dir: &Path) -> String {
    use std::io::{ErrorKind, Read};
    use std::os::unix::fs::OpenOptionsExt;
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(runtime_dir.join(HWKEY_STATUS_FILE))
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return removal_summary_of(None),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            return "unknown (permission denied; run as root or as a member of the soos group)"
                .to_string()
        }
        Err(_) => return removal_summary_of(Some(b"")),
    };
    if !file.metadata().is_ok_and(|m| m.file_type().is_file()) {
        return removal_summary_of(Some(b""));
    }
    let limit = u64::try_from(MAX_HWKEY_STATUS_LEN).unwrap_or(u64::MAX);
    let mut bytes = Vec::with_capacity(MAX_HWKEY_STATUS_LEN);
    if file
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > MAX_HWKEY_STATUS_LEN
    {
        return removal_summary_of(Some(b""));
    }
    removal_summary_of(Some(&bytes))
}

/// [`removal_summary`] of the status file content (`None`: no file).
#[must_use]
pub fn removal_summary_of(content: Option<&[u8]>) -> String {
    let Some(content) = content else {
        return "off (or soos-daemon is stopped)".to_string();
    };
    let state = std::str::from_utf8(content)
        .ok()
        .and_then(|text| text.strip_prefix("lock_on_removal="))
        .and_then(|rest| rest.strip_suffix('\n'));
    match state {
        Some("disarmed") => "on, disarmed (no enrolled key verified since the start)",
        Some("present") => "on, armed (key present)",
        Some("absent") => "on, armed (key removed; the session locks on confirmation)",
        Some("unknown") => "on, key state unknown (sysfs unreadable; never locks)",
        _ => "unknown (invalid status file)",
    }
    .to_string()
}
