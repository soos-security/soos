//! Writing the settings of the person: `remote.toml` and `lights.toml` (GitHub #920;
//! `AI/architect_spec_desktop_interface.md` section 11, rules O1 to O7).
//!
//! [`Waiting`] holds what the person asked until it is written, so that changes made close together
//! are one write. The write itself is [`FeatureAction::SaveOwn`](crate::feature_control::FeatureAction),
//! on the thread of the features. Nothing here runs as root, and no message or log repeats what a
//! file holds.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use soos_companion_state::{check_parent_dir, try_lock_file, StateFileError, StoreLock};
use soos_settings::{edit, entry, read_lights, read_remote, Change, Store, Value, Values};

use crate::feature_control::{
    companion_restart_command, companion_start_again_command, lights_restart_command, After,
    CompanionState, SystemFeatureExecutor, MAX_REMOTE_CONFIG_BYTES, USER_SYSTEMCTL_TIMEOUT,
};
use crate::onboarding::{read_user_file_bounded_if, write_atomically, UserFileError};
use crate::phone_link::SystemCompanion;

/// How long a change waits for the next one: a stepper is pressed several times.
pub const REST: Duration = Duration::from_millis(700);
/// The least time between the end of a write and the next one. systemd starts a unit at most five
/// times in ten seconds, and a change that is put back takes two of them.
pub const BETWEEN: Duration = Duration::from_secs(3);

/// The file does not hold what the page showed.
pub const CHANGED: &str =
    "The settings changed in the meantime. Nothing was saved: look at them again.";
/// `soos-remote` would not start with the new file.
pub const NOT_ACCEPTED: &str = "The phone companion does not accept this. Nothing was changed.";
/// `soos-remote` did not say yes or no.
pub const NOT_CHECKED: &str =
    "The phone companion could not check this. Nothing was changed. Update soos, then try again.";
const NOT_HERE: &str = "This cannot be changed here. Nothing was changed.";
const NOT_SAFE: &str =
    "Nothing was changed: the settings file or its folder belongs to someone else, or others can \
     write it.";
const NOT_OPENED: &str =
    "Nothing was changed: the settings file could not be opened, or it is too large.";
const NOT_WRITTEN: &str = "The settings file could not be written. Nothing was changed.";
const NO_FILE: &str = "There is no remote.toml yet. Nothing was changed.";
const BUSY: &str = "Another window of soos is saving. Nothing was changed: try again.";
/// The file is not TOML, or a key of the change holds something else than its row.
pub const NOT_READABLE: &str = "Nothing was changed: the settings file is not valid.";
const PUT_BACK: &str =
    "The phone companion stopped with this change, so it was put back. Nothing has changed.";
const STILL_STOPPED: &str =
    "This change was put back, but the phone companion does not run: see journalctl --user -u \
     soos-remote";

/// The answers of `soos-remote check-config`.
const ACCEPTED: &str = "soos-remote-config: accepted";
const REFUSED: &str = "soos-remote-config: refused";
/// The new file while it is checked. The uninstaller removes `remote.toml.bak-*`.
const CANDIDATE: &str = "bak-app";

/// A change that the person asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The row or key.
    pub name: &'static str,
    /// The value that the page showed; `None` when it was not known.
    pub from: Option<Value>,
    /// The value to write.
    pub to: Value,
}

// ---------------------------------------------------------------------------------------------
// Waiting
// ---------------------------------------------------------------------------------------------

/// The changes that are not in the file yet, or that the page has not read again.
#[derive(Debug, Default)]
pub struct Waiting {
    asked: Vec<Asked>,
    /// Taken by the writer, until the page has read the file again.
    writing: Vec<Asked>,
    last_asked: Option<Instant>,
    last_write: Option<Instant>,
}

impl Waiting {
    /// Adds changes. A row that waits already takes the new value; one that is back where it was
    /// waits no more.
    pub fn ask(&mut self, changes: impl IntoIterator<Item = Asked>, now: Instant) {
        for mut change in changes {
            if let Some(before) = self.writing.iter().find(|other| other.name == change.name) {
                change.from = Some(before.to.clone());
            }
            match self
                .asked
                .iter_mut()
                .find(|other| other.name == change.name)
            {
                Some(other) => other.to = change.to,
                None => self.asked.push(change),
            }
        }
        self.asked
            .retain(|change| change.from.as_ref() != Some(&change.to));
        self.last_asked = Some(now);
    }

    /// The value of the row `name` that is on its way.
    #[must_use]
    pub fn on_its_way(&self, name: &str) -> Option<&Value> {
        let mut all = self.asked.iter().chain(&self.writing);
        all.find(|change| change.name == name)
            .map(|change| &change.to)
    }

    /// The changes that the writer has taken: the file will hold them, or already does.
    #[must_use]
    pub fn being_written(&self) -> &[Asked] {
        &self.writing
    }

    /// Whether nothing is on its way.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.asked.is_empty() && self.writing.is_empty()
    }

    /// How long until the next write; `None` when none is to come, or while one runs.
    #[must_use]
    pub fn due(&self, now: Instant) -> Option<Duration> {
        if self.asked.is_empty() || !self.writing.is_empty() {
            return None;
        }
        let left = |since: Option<Instant>, least: Duration| {
            since.map_or(Duration::ZERO, |since| {
                least.saturating_sub(now.saturating_duration_since(since))
            })
        };
        Some(left(self.last_asked, REST).max(left(self.last_write, BETWEEN)))
    }

    /// The changes to write now, all of one file.
    pub fn take(&mut self, now: Instant) -> Option<Vec<Asked>> {
        if self.due(now)? > Duration::ZERO {
            return None;
        }
        let store = |change: &Asked| entry(change.name).map(|row| row.store);
        let first = store(self.asked.first()?);
        let all = std::mem::take(&mut self.asked);
        (self.writing, self.asked) = all.into_iter().partition(|change| store(change) == first);
        Some(self.writing.clone())
    }

    /// The writer has ended.
    pub fn written(&mut self, now: Instant) {
        self.last_write = Some(now);
    }

    /// The writer has changed nothing: the rows show what was read again.
    pub fn not_written(&mut self, now: Instant) {
        self.written(now);
        for before in self.writing.drain(..) {
            for change in &mut self.asked {
                if change.name == before.name {
                    change.from.clone_from(&before.from);
                }
            }
        }
    }

    /// The page has read the file after the write.
    pub fn read_again(&mut self) {
        self.writing.clear();
    }
}

// ---------------------------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------------------------

/// The text of a file of the person, read as `soos-remote` does: never through a link, and only
/// when nobody else can write it.
fn own_text(path: &Path, uid: u32) -> Result<Option<String>, &'static str> {
    use std::os::unix::fs::MetadataExt;
    let own = |file: &std::fs::Metadata| file.uid() == uid && file.mode() & 0o022 == 0;
    read_user_file_bounded_if(path, MAX_REMOTE_CONFIG_BYTES, own)
        .map_err(|e| match e {
            UserFileError::NotARegularFile
            | UserFileError::Unreadable(std::io::ErrorKind::PermissionDenied) => NOT_SAFE,
            UserFileError::TooLarge | UserFileError::Unreadable(_) => NOT_OPENED,
        })?
        .map(|bytes| String::from_utf8(bytes).map_err(|_| NOT_READABLE))
        .transpose()
}

/// The lock of the writers of `path`, whose folder must be the person's own.
fn lock(path: &Path, uid: u32) -> Result<StoreLock, &'static str> {
    for _ in 0..20_u8 {
        if let Some(lock) = try_lock_file(path, uid).map_err(|e| match e {
            StateFileError::Insecure => NOT_SAFE,
            _ => NOT_OPENED,
        })? {
            return Ok(lock);
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(BUSY)
}

/// Whether the changes only close things: then the previous file is not put back.
fn only_closes(asked: &[Asked], before: &Values) -> bool {
    let mut closes = false;
    for change in asked {
        let (Some(row), from) = (entry(change.name), before.get(change.name)) else {
            return false;
        };
        if row.lowers(from, &change.to) {
            return false;
        }
        closes |= from.is_some_and(|from| row.lowers(Some(&change.to), from));
    }
    closes
}

impl SystemFeatureExecutor {
    /// Writes `asked`, all of one file, and restarts its service.
    pub(crate) fn save_own(&self, asked: &[Asked]) -> Result<(), String> {
        if self.paths.running_as_root {
            return Err(crate::settings_state::AS_ROOT.to_owned());
        }
        let store = asked.first().and_then(|change| entry(change.name));
        let remote = self.paths.remote_config.as_deref().ok_or(NO_FILE)?;
        match store.map(|row| row.store) {
            Some(Store::Remote) => self.save_remote(remote, asked),
            Some(Store::Lights) => self.save_lights(&remote.with_file_name("lights.toml"), asked),
            _ => Err(NOT_HERE.to_owned()),
        }
    }

    fn save_lights(&self, path: &Path, asked: &[Asked]) -> Result<(), String> {
        let uid = self.paths.uid;
        let _lock = lock(path, uid)?;
        let text = own_text(path, uid)?.unwrap_or_default();
        let new = edited(&text, asked, &read_lights(&text))?;
        if new != text {
            write_atomically(path, new.as_bytes()).map_err(|_| NOT_WRITTEN)?;
        }
        self.run_checked(
            lights_restart_command(),
            Some(USER_SYSTEMCTL_TIMEOUT),
            "restart soos-lights",
        )
        .map_err(|e| format!("Saved, but the lights did not restart: {e}"))
    }

    fn save_remote(&self, path: &Path, asked: &[Asked]) -> Result<(), String> {
        let uid = self.paths.uid;
        let candidate = path.with_extension(format!("toml.{CANDIDATE}"));
        let _lock = lock(&candidate, uid)?;
        let text = own_text(path, uid)?.ok_or(NO_FILE)?;
        let before = read_remote(&text);
        let new = edited(&text, asked, &before)?;
        if new != text {
            self.replace(path, &candidate, &text, &new)?;
            // From here until a confirmed restart, a running process may hold the old file.
            self.wrote_now();
        } else if self.unconfirmed_write().is_none() {
            return Ok(());
        }
        let after = self.restart_after_write(companion_restart_command())?;
        match after {
            After::Runs => {}
            After::NotConfirmed => {
                return Err(
                    "Saved, but soos-remote was not confirmed running after the restart".to_owned(),
                )
            }
            After::Stopped(state) if new == text || only_closes(asked, &before) => {
                return Err(stopped(state))
            }
            After::Stopped(state) => return self.put_back(path, &text, &new, state),
        }
        self.set_unconfirmed_write(None);
        Ok(())
    }

    /// Puts `new` in the place of `text`, once the companion has accepted it.
    fn replace(&self, path: &Path, candidate: &Path, text: &str, new: &str) -> Result<(), String> {
        // Whatever has this name is an old candidate, or not ours: its name goes, never its target.
        let _ = std::fs::remove_file(candidate);
        write_atomically(candidate, new.as_bytes()).map_err(|_| NOT_WRITTEN)?;
        let result = (|| {
            self.check(candidate)?;
            if own_text(path, self.paths.uid)?.as_deref() != Some(text) {
                return Err(CHANGED);
            }
            std::fs::rename(candidate, path).map_err(|_| NOT_WRITTEN)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(candidate);
        }
        result.map_err(str::to_owned)
    }

    /// Whether `soos-remote` would start with `candidate`.
    fn check(&self, candidate: &Path) -> Result<(), &'static str> {
        let mut paths = self.paths.clone();
        paths.remote_config = Some(candidate.to_owned());
        let companion = SystemCompanion::of(paths).ok_or(NOT_CHECKED)?;
        let program = companion.program().to_str().ok_or(NOT_CHECKED)?;
        let args = companion.args(&["check-config"]).ok_or(NOT_CHECKED)?;
        let ran = self
            .runner
            .run(program, &args, Some(USER_SYSTEMCTL_TIMEOUT), 256)
            .map_err(|cause| {
                tracing::warn!("{cause}");
                NOT_CHECKED
            })?;
        match std::str::from_utf8(&ran.stdout).map(str::trim_end) {
            Ok(ACCEPTED) if ran.success => Ok(()),
            Ok(REFUSED) => Err(NOT_ACCEPTED),
            _ => Err(NOT_CHECKED),
        }
    }

    /// Writes `text` again after the companion stopped with `new`, unless another program wrote the
    /// file since.
    fn put_back(
        &self,
        path: &Path,
        text: &str,
        new: &str,
        state: CompanionState,
    ) -> Result<(), String> {
        check_parent_dir(path, self.paths.uid).map_err(|_| stopped(state))?;
        if own_text(path, self.paths.uid).ok().flatten().as_deref() != Some(new)
            || write_atomically(path, text.as_bytes()).is_err()
        {
            return Err(stopped(state));
        }
        self.wrote_now();
        // A unit that failed is not restarted by `try-restart`; this one ran before the change.
        match self.restart_after_write(companion_start_again_command()) {
            Ok(After::Runs) => {
                self.set_unconfirmed_write(None);
                Err(PUT_BACK.to_owned())
            }
            _ => Err(STILL_STOPPED.to_owned()),
        }
    }
}

/// `text` with the changes, when it holds what the page showed. What the file says already, by a
/// key that is not there too, is not written.
///
/// # Errors
///
/// The sentence for the person; nothing is then to be written.
pub fn edited(text: &str, asked: &[Asked], now: &Values) -> Result<String, &'static str> {
    let shown = |change: &Asked| {
        let from = change.from.as_ref();
        from.is_none() || from == now.get(change.name)
    };
    if !asked.iter().all(shown) {
        return Err(CHANGED);
    }
    let changes: Vec<Change> = asked
        .iter()
        .filter(|change| now.get(change.name) != Some(&change.to))
        .map(|change| Change {
            name: change.name,
            to: change.to.clone(),
        })
        .collect();
    if changes.is_empty() {
        return Ok(text.to_owned());
    }
    edit(text, &changes).map_err(|error| match error {
        soos_settings::EditError::NotReadable => NOT_READABLE,
        soos_settings::EditError::NotOffered => NOT_HERE,
    })
}

fn stopped(state: CompanionState) -> String {
    format!(
        "Saved, but soos-remote stopped after the restart ({}): see journalctl --user -u \
         soos-remote",
        state.word()
    )
}
