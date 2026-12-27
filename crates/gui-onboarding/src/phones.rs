//! The linked phones and the devices that receive the alerts, as `soos-remote` lists them, and what
//! takes their access away (GitHub #920; `AI/architect_spec_desktop_interface.md` section 10).
//!
//! `soos-remote` keeps both lists and removes by number. The number is looked up again just before
//! the removal, and the phone must have left the list after it. Nothing here is a secret: a phone is
//! known by the fingerprint that the companion prints, never by its credential id.

use std::fmt;
use std::time::Duration;

use zeroize::Zeroizing;

use crate::feature_control::{FeaturePaths, ProgramRunner};
use crate::phone_link::{Companion, SystemCompanion, MOST_BYTES};
use crate::settings_state::AS_ROOT;

/// How long the companion may take to answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);

const NO_ANSWER: &str = "The phone companion did not answer. Nothing was changed.";
const CHANGED: &str = "The list has changed. Nothing was removed.";
const NOT_KNOWN: &str = "The phone companion did not answer. Look at the list again.";
const NOT_REMOVED: &str = "The phone companion could not remove it. Look at the list again.";
const NOT_SIGNED_OUT: &str = "The phone companion could not sign the phones out.";

/// The first digits of the hash of a passkey, as `soos-remote passkeys list` prints them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Print([u8; 8]);

impl Print {
    fn read(text: &str) -> Option<Self> {
        let digits: [u8; 8] = text.as_bytes().try_into().ok()?;
        let hex = |digit: &u8| matches!(digit, b'0'..=b'9' | b'a'..=b'f');
        digits.iter().all(hex).then_some(Self(digits))
    }
}

impl fmt::Display for Print {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|digit| write!(f, "{}", char::from(*digit)))
    }
}

impl fmt::Debug for Print {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Print({self})")
    }
}

/// Where the passkey of a phone can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// On this phone only.
    OnePhone,
    /// It may be copied to a cloud account; it was not when the phone was linked.
    MaySync,
    /// Copied to a cloud account.
    Synced,
}

/// A linked phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Phone {
    number: usize,
    /// What tells it from the others.
    pub print: Print,
    /// When it was linked, in seconds since 1970.
    pub since: u64,
    /// Where its passkey can be.
    pub place: Place,
}

impl Phone {
    /// One line of `soos-remote passkeys list`.
    fn read(line: &str) -> Option<Self> {
        let mut parts = line.split("  ");
        let number = parts.next()?.parse().ok()?;
        parts.next()?.strip_prefix("kind=")?;
        let since = parts.next()?.strip_prefix("created_unix_s=")?;
        let place = match parts.next()? {
            "device-bound" => Place::OnePhone,
            "sync-capable, not backed up" => Place::MaySync,
            "synced" => Place::Synced,
            _ => return None,
        };
        let print = parts.next()?.strip_prefix("fingerprint=")?;
        parts.next().is_none().then_some(Self {
            number,
            print: Print::read(print)?,
            since: since.parse().ok()?,
            place,
        })
    }
}

/// A device that receives the alerts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    number: usize,
    /// The service that carries the alerts to it.
    pub host: String,
    /// Since when, in seconds since 1970. It also tells it from the others.
    pub since: u64,
}

impl Device {
    /// One line of `soos-remote push list`.
    fn read(line: &str) -> Option<Self> {
        let mut parts = line.split("  ");
        let number = parts.next()?.parse().ok()?;
        let host = parts.next()?;
        let since = parts.next()?.strip_prefix("created ")?.parse().ok()?;
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
        (parts.next().is_none() && !host.is_empty() && host.len() <= 253 && host.chars().all(plain))
            .then(|| Self {
                number,
                host: host.to_owned(),
                since,
            })
    }
}

/// What the person asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneChange {
    /// The passkey of this phone is no longer accepted.
    Unlink(Print),
    /// The device that receives the alerts since this moment receives no more.
    Forget(u64),
    /// Every session over the Internet ends.
    SignOut,
}

/// The linked phones; `None` when the list was not read whole.
pub fn linked(companion: &dyn Companion) -> Option<Vec<Phone>> {
    let said = companion.run(&["passkeys", "list"])?;
    let text = std::str::from_utf8(&said).ok()?;
    if !text.starts_with("Configuration: ") {
        return None;
    }
    // The first lines name two files.
    let phones = text.lines().filter(|line| line.contains("fingerprint="));
    phones.map(Phone::read).collect()
}

/// The devices that receive the alerts; `None` when the list was not read whole.
pub fn devices(companion: &dyn Companion) -> Option<Vec<Device>> {
    let said = companion.run(&["push", "list"])?;
    let text = std::str::from_utf8(&said).ok()?;
    if text.trim_end() == "No push subscription." {
        return Some(Vec::new());
    }
    let devices: Vec<Device> = text.lines().map(Device::read).collect::<Option<_>>()?;
    (!devices.is_empty()).then_some(devices)
}

/// Does what the person asked for, and looks whether it is so.
///
/// # Errors
///
/// What the window says when it did not happen, or when that is not known.
pub fn change(companion: &dyn Companion, change: PhoneChange) -> Result<(), &'static str> {
    let number = || match change {
        PhoneChange::Unlink(print) => {
            let phones = linked(companion)?;
            Some(only(
                phones.iter().filter(|p| p.print == print).map(|p| p.number),
            ))
        }
        PhoneChange::Forget(since) => {
            let devices = devices(companion)?;
            Some(only(
                devices
                    .iter()
                    .filter(|d| d.since == since)
                    .map(|d| d.number),
            ))
        }
        PhoneChange::SignOut => None,
    };
    let list = match change {
        PhoneChange::SignOut => {
            let done = companion.run(&["sessions", "revoke-all"]);
            return done.map(drop).ok_or(NOT_SIGNED_OUT);
        }
        PhoneChange::Unlink(_) => "passkeys",
        PhoneChange::Forget(_) => "push",
    };
    match number().ok_or(NO_ANSWER)? {
        // A device that is not found may have another date by now; a phone has gone already.
        Found::None if list == "push" => return Err(CHANGED),
        Found::None => return Ok(()),
        Found::Several => return Err(NOT_REMOVED),
        Found::One(number) => {
            // Whether it worked is read from the list, not from the answer.
            let _ = companion.run(&[list, "remove", &number.to_string()]);
        }
    }
    match number() {
        Some(Found::None) => Ok(()),
        Some(_) => Err(NOT_REMOVED),
        None => Err(NOT_KNOWN),
    }
}

enum Found {
    None,
    One(usize),
    Several,
}

fn only(mut numbers: impl Iterator<Item = usize>) -> Found {
    match (numbers.next(), numbers.next()) {
        (None, _) => Found::None,
        (Some(number), None) => Found::One(number),
        (Some(_), Some(_)) => Found::Several,
    }
}

/// The companion of the account, run by the programs of the caller.
struct Through<'a> {
    companion: SystemCompanion,
    runner: &'a dyn ProgramRunner,
}

impl Companion for Through<'_> {
    fn run(&self, args: &[&str]) -> Option<Zeroizing<Vec<u8>>> {
        let program = self.companion.program().to_str()?;
        let args = self.companion.args(args)?;
        let ran = self
            .runner
            .run(program, &args, Some(ANSWER_WITHIN), MOST_BYTES)
            .map_err(|cause| tracing::warn!("{cause}"))
            .ok()?;
        ran.success.then(|| Zeroizing::new(ran.stdout))
    }
}

/// The phones and the devices of the account of `paths`, each `None` when not known.
pub(crate) fn read(
    paths: &FeaturePaths,
    runner: &dyn ProgramRunner,
) -> (Option<Vec<Phone>>, Option<Vec<Device>>) {
    let Some(companion) = SystemCompanion::of(paths.clone()) else {
        return (None, None);
    };
    let through = Through { companion, runner };
    (linked(&through), devices(&through))
}

/// [`change`] for the account of `paths`.
pub(crate) fn change_for(
    paths: &FeaturePaths,
    runner: &dyn ProgramRunner,
    asked: PhoneChange,
) -> Result<(), &'static str> {
    let companion = SystemCompanion::of(paths.clone()).ok_or(AS_ROOT)?;
    change(&Through { companion, runner }, asked)
}
