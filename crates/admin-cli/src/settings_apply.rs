//! `soos-admin settings apply [--lower-protection]` (GitHub #920.6): the changes that the person made on
//! the Settings page of the desktop app, all of them or none, with one administrator password and one
//! restart of `soos-daemon`.
//!
//! Rules T1 to T12 and the audit: `AI/architect_spec_desktop_interface.md` section 12. In short: the
//! list comes on standard input and names nothing but rows of the page; the account is the one that asked
//! for the password; what the page showed is compared with this PC under a lock; what protects less is
//! worked out here; `soos-daemon --check-config` reads the new file before it is live; and when the
//! service does not come back, everything goes back and it starts again.

use std::io::{Read as _, Write as _};
use std::os::fd::AsFd as _;
use std::os::unix::fs::{
    DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _,
};
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nix::fcntl::{Flock, FlockArg};
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use soos_hwkey::KeyMode;
use soos_settings::{
    decode, entry, read_daemon, Account, Answer, Asked, Change, Known, Store, Value, ARRIVAL_FLAG,
    DAEMON_FILE, MOST_BYTES,
};

use crate::config_write::{read_original, replace_file, with_candidate, Original};
use crate::error::AdminCliError;
use crate::hwkey::KeyRow;
use crate::key_unlock_config::{parse_key_unlock, KeyUnlockState};
use crate::network_lock::{
    install_network_lock, uninstall_network_lock, InstallOptions, NETWORK_LOCK_RFKILL_DIR,
    NETWORK_LOCK_RFKILL_FILE, NETWORK_LOCK_RULES_DIR, NETWORK_LOCK_RULES_FILE,
};
use crate::programs::{SOOS_DAEMON_PROGRAM, SOOS_ENROLL_PROGRAM, SYSTEMCTL_PROGRAM};
use crate::settings_text::new_text;

const UNIT: &str = "soos-daemon.service";
const LOCK: &str = "run/soos-settings.lock";
const DROP_INS: &str = "etc/systemd/system/soos-daemon.service.d";
/// The first words of a drop-in of soos: one of the administrator is never touched.
const DROP_IN_OF_SOOS: &str = "# soos-daemon drop-in: ";
const FIDO2: (&str, &str) = (
    "50-soos-hwkey-fido2.conf",
    include_str!("../../../packaging/hwkey/hwkey-fido2.conf"),
);
const STICK: (&str, &str) = (
    "50-soos-hwkey-stick.conf",
    include_str!("../../../packaging/hwkey/hwkey-stick.conf"),
);
const KEYS: &str = "var/lib/soos/hwkey";
const JOURNAL: &str = "/run/systemd/journal/socket";

/// How long the list may take to arrive.
const LIST_LIMIT: Duration = Duration::from_secs(10);
/// A question to systemd or to a program of soos.
const SHORT: Duration = Duration::from_secs(10);
/// A restart: the unit allows 60 s to start, and a stop waits for the requests that run.
const RESTART: Duration = Duration::from_secs(90);
const MOST_OUTPUT: u64 = 4096;

const DID_NOT_START: &str = "soos did not start with them";

/// What a program answered.
#[derive(Debug, Clone, Default)]
pub struct Ran {
    /// It ended with exit code 0.
    pub ok: bool,
    /// The beginning of its standard output.
    pub out: String,
    /// The beginning of its standard error.
    pub err: String,
}

/// The programs of this PC and its journal; another one in the tests.
pub trait System {
    /// Runs `program` with nothing but `env` around it. `None` when it did not start or did not end in
    /// time.
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
        limit: Duration,
    ) -> Option<Ran>;
    /// Writes one line in the journal, best effort.
    fn journal(&self, line: &str);
}

/// Where the files are, and who must own them: `/` and 0, or a folder of a test.
#[derive(Debug, Clone)]
pub struct Place {
    /// The root of the file system.
    pub root: PathBuf,
    /// The owner of every file that is read or written.
    pub owner: u32,
}

/// The account that asked.
#[derive(Debug, Clone)]
pub struct Caller {
    /// Its number, never 0.
    pub uid: u32,
    /// Its login name.
    pub name: String,
}

/// The whole command: reads the list, applies it, and says what happened.
#[must_use]
pub fn run(lower_protection: bool) -> Answer {
    if !nix::unistd::geteuid().is_root() {
        return Answer::Failed("this needs root".to_owned());
    }
    // `pkexec` keeps the one of the program that calls it: nothing made here is open to others.
    nix::sys::stat::umask(nix::sys::stat::Mode::from_bits_truncate(0o022));
    let caller = match caller(|name| std::env::var(name).ok()) {
        Some(caller) => caller,
        None => return Answer::Failed("the account that asked is not known".to_owned()),
    };
    let Some(asked) = read_list().as_deref().and_then(decode) else {
        return Answer::Failed("the list of changes is not valid".to_owned());
    };
    // Closing the terminal or the app must not stop this half way.
    let _ = nix::unistd::setsid();
    let place = Place {
        root: PathBuf::from("/"),
        owner: 0,
    };
    apply(&place, &ThisPc, &caller, &asked, lower_protection)
}

/// The account behind `pkexec` or `sudo`. The first variable that is there decides.
#[must_use]
pub fn caller(variable: impl Fn(&str) -> Option<String>) -> Option<Caller> {
    let text = variable("PKEXEC_UID").or_else(|| variable("SUDO_UID"))?;
    let digits = (1..=10).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    let uid: u32 = text.parse().ok().filter(|uid| digits && *uid != 0)?;
    let user = nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid));
    user.ok().flatten().map(|user| Caller {
        uid,
        name: user.name,
    })
}

/// Standard input to its end, within a limit of size and of time.
fn read_list() -> Option<String> {
    let deadline = Instant::now().checked_add(LIST_LIMIT)?;
    let mut input = std::io::stdin().lock();
    let mut bytes = Vec::new();
    let mut part = [0_u8; 4096];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let wait = PollTimeout::try_from(left).ok()?;
        let ready = poll(&mut [PollFd::new(input.as_fd(), PollFlags::POLLIN)], wait);
        if ready.ok()? == 0 {
            return None;
        }
        let read = input.read(&mut part).ok()?;
        if read == 0 {
            return String::from_utf8(bytes).ok();
        }
        bytes.extend_from_slice(part.get(..read)?);
        if bytes.len() > MOST_BYTES {
            return None;
        }
    }
}

/// Applies `asked` to `place` for `caller`, all of it or nothing.
#[must_use]
pub fn apply(
    place: &Place,
    system: &dyn System,
    caller: &Caller,
    asked: &[Asked],
    lower_protection: bool,
) -> Answer {
    let _lock = match lock(place) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Answer::Busy,
        Err(why) => return Answer::Failed(why),
    };
    let mut job = match Job::new(place, system, caller, asked) {
        Ok(job) => job,
        Err(why) => return Answer::Failed(why),
    };
    let shown = |change: &&Asked| change.from.is_none() || change.from == job.now(change.name);
    if !asked.iter().all(|change| shown(&change)) {
        return Answer::Changed;
    }
    let changes: Vec<&Asked> = asked
        .iter()
        .filter(|change| job.now(change.name).as_ref() != Some(&change.to))
        .collect();
    let lowers = changes.iter().any(|change| {
        let now = job.now(change.name);
        entry(change.name).is_none_or(|row| row.lowers(now.as_ref(), &change.to))
    });
    if lowers && !lower_protection {
        return Answer::Lowers;
    }
    let text = match job.text(&changes) {
        Ok(text) => text,
        Err(why) => return Answer::Failed(why),
    };
    if changes.iter().any(|change| needs_a_key(change, &text)) && !job.has_key(&text) {
        return Answer::NoKey;
    }
    if text != job.old_text() {
        if let Err(answer) = job.check(&text) {
            return answer;
        }
    }
    let runs = match job.state().as_deref() {
        Some("inactive" | "failed" | "deactivating") => false,
        Some(_) => true,
        None => return Answer::Failed("the state of the service could not be read".to_owned()),
    };
    let lines: Vec<String> = changes.iter().map(|change| job.trace(change)).collect();
    match job.carry_out(&changes, &text, runs) {
        Ok(()) => {
            for line in lines {
                system.journal(&line);
            }
            if runs {
                Answer::Saved
            } else {
                Answer::SavedPaused
            }
        }
        Err(why) => {
            let back = job.put_back();
            let uid = caller.uid;
            if back {
                system.journal(&format!(
                    "Settings not saved, asked by UID {uid}: everything is as before"
                ));
            } else {
                system.journal(&format!(
                    "Settings not saved, asked by UID {uid}, and not everything could be put back"
                ));
                for line in lines {
                    system.journal(&format!("Perhaps so now: {line}"));
                }
            }
            if back {
                Answer::PutBack(why)
            } else {
                Answer::NotPutBack(why)
            }
        }
    }
}

/// The lock of this command, held until it ends; `None` while another one holds it.
fn lock(place: &Place) -> Result<Option<Flock<std::fs::File>>, String> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(place.root.join(LOCK))
        .map_err(|e| format!("cannot open /{LOCK}: {e}"))?;
    match Flock::lock(file, FlockArg::LockExclusiveNonblock) {
        Ok(lock) => Ok(Some(lock)),
        Err((_, nix::errno::Errno::EWOULDBLOCK)) => Ok(None),
        Err((_, e)) => Err(format!("cannot lock /{LOCK}: {e}")),
    }
}

/// One thing outside `daemon.toml`, in the state that it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// This flag file is there, or not.
    Flag { path: PathBuf, there: bool },
    /// The arrival choice of the account.
    Account(bool),
    /// The Wi-Fi rule, with its airplane mode part.
    Network { on: bool, airplane: bool },
    /// This file holds this text, or is not there.
    File {
        path: PathBuf,
        text: Option<String>,
        before: Option<String>,
    },
    /// systemd reads its files again.
    Reload,
    /// The service starts again.
    Restart,
}

/// One run of the command.
struct Job<'a> {
    place: &'a Place,
    system: &'a dyn System,
    caller: &'a Caller,
    config: PathBuf,
    original: Option<Original>,
    known: Known,
    airplane: bool,
    /// What was done, or begun, to put back.
    done: Vec<Step>,
}

impl<'a> Job<'a> {
    fn new(
        place: &'a Place,
        system: &'a dyn System,
        caller: &'a Caller,
        asked: &[Asked],
    ) -> Result<Self, String> {
        let config = below(place, DAEMON_FILE);
        let folder = config.parent().ok_or("no folder")?.to_owned();
        safe_folder(&folder, place.owner)?;
        let original = read_original(&config, AdminCliError::SettingsFile).map_err(said)?;
        if original
            .as_ref()
            .is_some_and(|file| !file.is_safe(place.owner))
        {
            return Err(format!(
                "{DAEMON_FILE} does not belong to root, or others can write it"
            ));
        }
        let text = original.as_ref().map_or("", |file| file.text.as_str());
        let mut job = Self {
            place,
            system,
            caller,
            known: Known::default(),
            airplane: there(
                &place
                    .root
                    .join(NETWORK_LOCK_RFKILL_DIR)
                    .join(NETWORK_LOCK_RFKILL_FILE),
            ),
            config,
            done: Vec::new(),
            original: None,
        };
        job.known.values = read_daemon(text, &job.account());
        for name in ["flag.disabled", "flag.gdm.disable", ARRIVAL_FLAG] {
            if let Some(path) = job.flag(name) {
                job.known.values.insert(name, Value::Switch(!there(&path)));
            }
        }
        let on = Value::Switch(there(&job.wifi_rule()));
        job.known.values.insert("rule.network-lock", on);
        if asked.iter().any(|change| change.name == "arrival") {
            let on = Value::Switch(job.account_arrival()?);
            job.known.values.insert("account.arrival", on);
        }
        job.original = original;
        Ok(job)
    }

    fn wifi_rule(&self) -> PathBuf {
        let folder = self.place.root.join(NETWORK_LOCK_RULES_DIR);
        folder.join(NETWORK_LOCK_RULES_FILE)
    }

    fn account(&self) -> Account<'a> {
        Account {
            uid: self.caller.uid,
            name: &self.caller.name,
        }
    }

    fn now(&self, name: &str) -> Option<Value> {
        self.known.value(name)
    }

    fn old_text(&self) -> &str {
        self.original.as_ref().map_or("", |file| file.text.as_str())
    }

    /// The flag file of the row or key `name`.
    fn flag(&self, name: &str) -> Option<PathBuf> {
        match entry(name)?.store {
            Store::Flag(path) => Some(below(self.place, path)),
            _ => None,
        }
    }

    /// Whether the account chose to be let in when it arrives.
    fn account_arrival(&self) -> Result<bool, String> {
        let ran = self.enroll("status")?;
        match ran.out.trim_end().rsplit_once(": ").map(|(_, word)| word) {
            Some("on") => Ok(true),
            Some("off") => Ok(false),
            _ => Err("the choice of your account could not be read".to_owned()),
        }
    }

    fn enroll(&self, action: &str) -> Result<Ran, String> {
        let uid = self.caller.uid.to_string();
        let env = [("PKEXEC_UID", uid.as_str())];
        let args = ["presence", action];
        match self.system.run(SOOS_ENROLL_PROGRAM, &args, &env, SHORT) {
            Some(ran) if ran.ok => Ok(ran),
            Some(ran) => Err(last_line(&ran.err)
                .unwrap_or("soos-enroll failed")
                .to_owned()),
            None => Err("soos-enroll did not answer".to_owned()),
        }
    }

    /// Whether the account has a security key that still counts with this `daemon.toml`.
    fn has_key(&self, text: &str) -> bool {
        let stick = parse_key_unlock(text).is_some_and(|key| key.plain_stick);
        crate::hwkey::list(&self.place.root.join(KEYS))
            .is_ok_and(|keys| opens(&keys, &self.caller.name, stick))
    }

    /// The new text of `daemon.toml`.
    fn text(&self, changes: &[&Asked]) -> Result<String, String> {
        let of_the_file = |name: &str| entry(name).map(|row| row.store) == Some(Store::Daemon);
        let mut list: Vec<Change> = Vec::new();
        for change in changes {
            let arrives = change.name == "arrival" && change.to == Value::Switch(true);
            if of_the_file(change.name) {
                list.push(Change {
                    name: change.name,
                    to: change.to.clone(),
                });
            } else if arrives && self.known.on("presence.enabled") != Some(true) {
                list.push(Change {
                    name: "presence.enabled",
                    to: change.to.clone(),
                });
            }
        }
        if list.is_empty() {
            return Ok(self.old_text().to_owned());
        }
        new_text(self.old_text(), &list, &self.account())
    }

    /// Whether the service would start with `text`.
    fn check(&self, text: &str) -> Result<(), Answer> {
        let ran = with_candidate(
            &self.config,
            text,
            AdminCliError::SettingsFile,
            |candidate| {
                let path = candidate.to_string_lossy();
                let args = ["--check-config", "--config", &*path];
                self.system.run(SOOS_DAEMON_PROGRAM, &args, &[], SHORT)
            },
        );
        match ran {
            Ok(Some(ran)) if ran.ok => Ok(()),
            Ok(Some(ran)) => {
                let line = last_line(&ran.err).unwrap_or("it gave no reason");
                let why = line.strip_prefix("soos-daemon: configuration refused: ");
                Err(Answer::Refused(why.unwrap_or(line).to_owned()))
            }
            Ok(None) => Err(Answer::Failed("soos-daemon did not check them".to_owned())),
            Err(why) => Err(Answer::Failed(said(why))),
        }
    }

    /// One line of the journal. The contact is personal: only that it changed.
    fn trace(&self, change: &Asked) -> String {
        let (name, uid) = (change.name, self.caller.uid);
        let row = entry(name).filter(|_| name != "lost_mode.lock_screen_contact");
        let Some(row) = row else {
            return format!("Setting {name} changed, by UID {uid}");
        };
        let from = self.now(name).map(|value| self.known.shown(row, &value));
        let from = from.unwrap_or_else(|| "unknown".to_owned());
        let to = self.known.shown(row, &change.to);
        format!("Setting {name} changed from {from} to {to}, by UID {uid}")
    }

    /// Does everything, in the order of rule T7: what closes, the file and its restart, what opens.
    fn carry_out(&mut self, changes: &[&Asked], text: &str, runs: bool) -> Result<(), String> {
        let (mut first, mut last) = (Vec::new(), Vec::new());
        for change in changes {
            let on = change.to == Value::Switch(true);
            // Only what is not so yet: what was there before must not go with the way back.
            let flag = |name: &str| {
                let path = self.flag(name).filter(|path| there(path) == on);
                path.map(|path| Step::Flag { path, there: !on })
            };
            let chosen = self.known.on("account.arrival") == Some(true);
            let list = if on { &mut last } else { &mut first };
            match change.name {
                "arrival" => {
                    list.extend((on && !chosen).then_some(Step::Account(true)));
                    list.extend(flag(ARRIVAL_FLAG));
                }
                "rule.network-lock" => {
                    let step = Step::Network {
                        on,
                        airplane: self.airplane,
                    };
                    if on {
                        first.push(step);
                    } else {
                        last.push(step);
                    }
                }
                name => list.extend(flag(name)),
            }
        }
        let mut file = Vec::new();
        if changes
            .iter()
            .any(|change| change.name.starts_with("hwkey."))
        {
            file.extend(self.drop_ins(&parse_key_unlock(text).unwrap_or_default())?);
            if !file.is_empty() {
                file.push(Step::Reload);
            }
        }
        if text != self.old_text() {
            file.insert(
                0,
                Step::File {
                    path: self.config.clone(),
                    text: Some(text.to_owned()),
                    before: self.original.as_ref().map(|file| file.text.clone()),
                },
            );
        }
        if runs && !file.is_empty() {
            file.push(Step::Restart);
        }
        for step in first.into_iter().chain(file).chain(last) {
            self.done.push(step.clone());
            self.step(&step)?;
        }
        Ok(())
    }

    /// The drop-ins that the service needs for `key`, and does not have, or the other way round.
    fn drop_ins(&self, key: &KeyUnlockState) -> Result<Vec<Step>, String> {
        let mut steps = Vec::new();
        for ((name, text), wanted) in [
            (FIDO2, key.needs_fido2_access()),
            (STICK, key.needs_stick_access()),
        ] {
            let path = self.place.root.join(DROP_INS).join(name);
            let before = read_original(&path, AdminCliError::SettingsFile).map_err(said)?;
            let before = before.map(|file| file.text);
            let ours = |text: &String| text.starts_with(DROP_IN_OF_SOOS);
            let step = match (&before, wanted) {
                (None, true) => Some(text.to_owned()),
                (Some(old), false) if ours(old) => None,
                _ => continue,
            };
            steps.push(Step::File {
                path,
                text: step,
                before,
            });
        }
        Ok(steps)
    }

    fn step(&self, step: &Step) -> Result<(), String> {
        match step {
            Step::Flag { path, there } => set_flag(path, *there),
            Step::Account(on) => self.enroll(if *on { "on" } else { "off" }).map(|_| ()),
            Step::Network { on, airplane } => {
                let options = InstallOptions { rfkill: *airplane };
                let done = if *on {
                    install_network_lock(&self.place.root, options, self.place.owner == 0)
                } else {
                    uninstall_network_lock(&self.place.root)
                };
                done.map(|_| ()).map_err(said)
            }
            Step::File { path, text, before } => {
                self.write(path, before.as_deref(), text.as_deref())
            }
            Step::Reload => self.systemctl(&["daemon-reload"], SHORT),
            Step::Restart => {
                // The starts of earlier saves must not count against this one.
                let _ = self.systemctl(&["reset-failed", UNIT], SHORT);
                self.systemctl(&["restart", UNIT], RESTART)
                    .map_err(|_| DID_NOT_START.to_owned())?;
                // The exit code says nothing when a condition of the unit is not met.
                match self.state().as_deref() {
                    Some("active") => Ok(()),
                    _ => Err(DID_NOT_START.to_owned()),
                }
            }
        }
    }

    /// Puts everything back, the last first, each only if it still is what this command wrote. Whether
    /// all of it is back, and the service runs again if it was restarted.
    fn put_back(&mut self) -> bool {
        let mut back = true;
        let (mut reload, mut restart) = (false, false);
        for step in std::mem::take(&mut self.done).into_iter().rev() {
            let undone = match step {
                Step::Flag { path, there: now } if there(&path) == now => set_flag(&path, !now),
                Step::Flag { .. } => Ok(()),
                Step::Account(on) => self.step(&Step::Account(!on)),
                // The part for airplane mode was there before: only the other file was added.
                Step::Network {
                    on: true,
                    airplane: true,
                } => set_flag(&self.wifi_rule(), false),
                Step::Network { on, airplane } => self.step(&Step::Network { on: !on, airplane }),
                Step::File { path, text, before } => {
                    let now = read_original(&path, AdminCliError::SettingsFile)
                        .map(|f| f.map(|f| f.text));
                    match now {
                        Ok(now) if now == before => Ok(()),
                        Ok(now) if now == text => {
                            self.write(&path, now.as_deref(), before.as_deref())
                        }
                        _ => Err("another program changed it".to_owned()),
                    }
                }
                Step::Reload => {
                    reload = true;
                    Ok(())
                }
                Step::Restart => {
                    restart = true;
                    Ok(())
                }
            };
            back &= undone.is_ok();
        }
        if reload {
            back &= self.step(&Step::Reload).is_ok();
        }
        if restart {
            back &= self.step(&Step::Restart).is_ok();
        }
        back
    }

    /// Gives `path` this text, or takes the file away, if it still holds `before`.
    fn write(&self, path: &Path, before: Option<&str>, text: Option<&str>) -> Result<(), String> {
        let now = read_original(path, AdminCliError::SettingsFile).map_err(said)?;
        if now.as_ref().map(|file| file.text.as_str()) != before {
            return Err(format!("{} was changed by another program", path.display()));
        }
        match text {
            Some(text) => {
                safe_folder(path.parent().ok_or("no folder")?, self.place.owner)?;
                replace_file(path, text, now.as_ref(), AdminCliError::SettingsFile).map_err(said)
            }
            None => std::fs::remove_file(path)
                .map_err(|e| format!("cannot remove {}: {e}", path.display())),
        }
    }

    fn systemctl(&self, args: &[&str], limit: Duration) -> Result<(), String> {
        match self.system.run(SYSTEMCTL_PROGRAM, args, &[], limit) {
            Some(ran) if ran.ok => Ok(()),
            Some(ran) => Err(last_line(&ran.err).unwrap_or("systemctl failed").to_owned()),
            None => Err("systemctl did not answer".to_owned()),
        }
    }

    /// `ActiveState` of the service.
    fn state(&self) -> Option<String> {
        let args = ["show", "--property=ActiveState", "--value", UNIT];
        let ran = self.system.run(SYSTEMCTL_PROGRAM, &args, &[], SHORT)?;
        ran.ok.then(|| ran.out.trim().to_owned())
    }
}

/// Whether this change can leave the account without a way in but the password: a mode of the key, or a
/// stick that is not accepted any more while the key is required.
fn needs_a_key(change: &Asked, text: &str) -> bool {
    match change.name {
        "hwkey.mode" => change.to != Value::Word("off"),
        "hwkey.plain_stick" => parse_key_unlock(text)
            .is_none_or(|key| matches!(key.mode, KeyMode::KeyOnly | KeyMode::KeyAndFace)),
        _ => false,
    }
}

/// Whether one of `keys` opens the session of `user`. A plain stick does only where it is accepted.
#[must_use]
pub fn opens(keys: &[KeyRow], user: &str, stick: bool) -> bool {
    keys.iter().any(|key| {
        let accepted = key.kind == "fido2" || stick;
        accepted && key.user == user && key.status == "active" && !key.compromised
    })
}

/// The absolute `path` of this PC, below the root of `place`.
fn below(place: &Place, path: &str) -> PathBuf {
    place.root.join(path.trim_start_matches('/'))
}

fn said(why: AdminCliError) -> String {
    why.to_string()
}

fn last_line(text: &str) -> Option<&str> {
    text.lines().rev().find(|line| !line.trim().is_empty())
}

/// Whether there is something of that name. The service and the PAM module count what they cannot look
/// at as there.
fn there(path: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Makes `folder` when it is missing (0755: every login program must see into it), and refuses one
/// that is a link, belongs to someone else or can be written by others.
fn safe_folder(folder: &Path, owner: u32) -> Result<(), String> {
    let shown = folder.display();
    if !there(folder) {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(folder)
            .and_then(|()| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)))
            .map_err(|e| format!("cannot make {shown}: {e}"))?;
    }
    let found = std::fs::symlink_metadata(folder).map_err(|e| format!("{shown}: {e}"))?;
    if found.is_dir() && found.uid() == owner && found.mode() & 0o022 == 0 {
        Ok(())
    } else {
        Err(format!(
            "{shown} does not belong to root, or others can write it"
        ))
    }
}

/// Makes the empty flag file, or takes it away. Never through a link.
fn set_flag(path: &Path, wanted: bool) -> Result<(), String> {
    let done = if wanted {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(path)
            .and_then(|file| file.set_permissions(std::fs::Permissions::from_mode(0o644)))
    } else {
        std::fs::remove_file(path)
    };
    match done {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && wanted => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !wanted => Ok(()),
        Err(e) => Err(format!("cannot change {}: {e}", path.display())),
        Ok(()) => Ok(()),
    }
}

/// The PC on which the command runs.
struct ThisPc;

impl System for ThisPc {
    fn run(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
        limit: Duration,
    ) -> Option<Ran> {
        let deadline = Instant::now().checked_add(limit)?;
        let mut child = Command::new(program)
            .args(args)
            .env_clear()
            .envs(env.iter().copied())
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .ok()?;
        // These programs write a few lines: far less than a pipe holds, so they never wait for us.
        let ended = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        };
        let mut ran = Ran {
            ok: ended.success(),
            ..Ran::default()
        };
        if let Some(out) = child.stdout.take() {
            ran.out = beginning(out);
        }
        if let Some(err) = child.stderr.take() {
            ran.err = beginning(err);
        }
        Some(ran)
    }

    fn journal(&self, line: &str) {
        let Ok(socket) = UnixDatagram::unbound() else {
            return;
        };
        let line: String = line
            .chars()
            .map(|c| if c.is_control() { '?' } else { c })
            .collect();
        let mut record = Vec::new();
        // 5 is "notice", 10 is "authpriv".
        let _ = write!(
            record,
            "MESSAGE={line}\nPRIORITY=5\nSYSLOG_FACILITY=10\nSYSLOG_IDENTIFIER=soos-admin\n"
        );
        let _ = socket.send_to(&record, JOURNAL);
    }
}

/// What a pipe holds now. A process that the program left behind can keep it open: it is not waited for.
fn beginning(pipe: impl std::io::Read + std::os::fd::AsFd) -> String {
    let ready = poll(
        &mut [PollFd::new(pipe.as_fd(), PollFlags::POLLIN)],
        PollTimeout::ZERO,
    );
    let mut bytes = vec![0_u8; usize::try_from(MOST_OUTPUT).unwrap_or(0)];
    let mut pipe = pipe;
    let read = match ready {
        Ok(1..) => pipe.read(&mut bytes).unwrap_or(0),
        _ => 0,
    };
    bytes.truncate(read);
    String::from_utf8_lossy(&bytes).into_owned()
}
