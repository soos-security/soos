//! The settings of the PC that the person changed and did not save yet, and their one Save (GitHub
//! #920.6; `AI/architect_spec_desktop_interface.md` section 12).
//!
//! [`Draft`] holds the wanted values in memory: nothing is written, and nothing asks for a password.
//! Save gives the changes to `soos-admin settings apply` through
//! [`FeatureAction::SaveSystem`](crate::feature_control::FeatureAction::SaveSystem), which
//! does all of them or none.

use std::borrow::Cow;
use std::collections::BTreeMap;

use soos_settings::{encode, entries, entry, savable, Answer, Asked, Change, Entry, Known, Value};

use crate::feature_control::SystemFeatureExecutor;
use crate::own_settings::CHANGED;
use crate::privileged::{refusal, PKEXEC_PROGRAM, SOOS_ADMIN_PROGRAM};
use crate::settings_state::Reading;

/// What a row says while its value waits for Save.
pub const NOT_SAVED: &str = "Not saved yet";

/// The numbers that `daemon.toml` holds only while their switch is on: `soos-admin` refuses them
/// without it.
const KEPT_WITH: [(&str, &str); 2] = [
    ("presence.absence_lock_delay_s", "presence.absence_lock"),
    ("presence.sonar_max_unconfirmed_s", "presence.sonar_enabled"),
];

const MOST_ANSWER: usize = 4096;
const NO_KEY: &str =
    "Nothing was saved: your account has no registered security key that this choice accepts. Add \
     one first, then choose when to ask for it.";
const BUSY: &str = "Nothing was saved: another window is saving. Try again in a moment.";
const NO_ANSWER: &str =
    "The administrator command did not say what it did. Update soos, then look at the settings again.";

/// The values that wait for Save, by the name of their row or key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    wanted: BTreeMap<&'static str, Value>,
}

impl Draft {
    /// Wants `to` for `row`, and what cannot stay on with it.
    pub fn want(&mut self, known: &Known, row: &Entry, to: Value) {
        let follows = self.planned(known).follows(row, &to);
        self.wanted.insert(row.name, to);
        for change in follows {
            if entry(change.name).is_some_and(|row| savable(row, &change.to)) {
                self.wanted.insert(change.name, change.to);
            }
        }
        for (number, switch) in KEPT_WITH {
            if self.planned(known).on(switch) == Some(false) {
                self.wanted.remove(number);
            }
        }
        self.settle(known);
    }

    /// Forgets what this PC has by now.
    pub fn settle(&mut self, known: &Known) {
        self.wanted
            .retain(|name, to| known.value(name).as_ref() != Some(to));
    }

    /// Forgets a change that was saved, also where this PC cannot be read again.
    pub fn forget(&mut self, change: &Asked) {
        self.wanted
            .retain(|name, to| *name != change.name || *to != change.to);
    }

    /// Whether nothing waits.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.wanted.is_empty()
    }

    /// Whether the row `name` waits for Save.
    #[must_use]
    pub fn holds(&self, name: &str) -> bool {
        self.wanted.contains_key(name)
    }

    /// What is known, as if everything were saved.
    #[must_use]
    pub fn planned<'a>(&self, known: &'a Known) -> Cow<'a, Known> {
        let mut planned = Cow::Borrowed(known);
        for (name, to) in &self.wanted {
            planned.to_mut().put(name, to.clone());
        }
        planned
    }

    /// The changes from what was read: what protects less first, then in the order of the page.
    #[must_use]
    pub fn changes(&self, known: &Known) -> Vec<Asked> {
        let place = |name: &str| entries().position(|row| row.name == name);
        let mut all: Vec<Asked> = self
            .wanted
            .iter()
            .map(|(name, to)| Asked {
                name,
                from: known.value(name),
                to: to.clone(),
            })
            .collect();
        all.sort_by_key(|change| (!lowers(change), place(change.name).unwrap_or(usize::MAX)));
        all
    }
}

/// Whether a change protects less. `soos-admin` works it out again from what it reads itself.
#[must_use]
pub fn lowers(change: &Asked) -> bool {
    entry(change.name).is_none_or(|row| row.lowers(change.from.as_ref(), &change.to))
}

impl Reading {
    /// The page as if the draft were saved.
    #[must_use]
    pub fn planned(&self, draft: &Draft) -> Cow<'_, Self> {
        if draft.is_empty() {
            return Cow::Borrowed(self);
        }
        let mut planned = self.clone();
        planned.known = draft.planned(&self.known).into_owned();
        Cow::Owned(planned)
    }

    /// One change in words, for the question of Save.
    #[must_use]
    pub fn told(&self, draft: &Draft, change: &Asked) -> String {
        let Some(row) = entry(change.name) else {
            return String::new();
        };
        let words = |known: &Known, value: &Value| match value {
            Value::Text(text) if text.is_empty() => "nothing".to_owned(),
            value => known.shown(row, value),
        };
        let title = self.known.title(row);
        let to = words(&draft.planned(&self.known), &change.to);
        let mut said = match &change.from {
            Some(from) => format!("{title}: from {} to {to}.", words(&self.known, from)),
            None => format!("{title}: to {to}. soos does not know what it is now."),
        };
        let questions = self.known.questions(row, &change.to);
        for question in questions {
            said.push_str(&format!(" {}", question.text));
        }
        if lowers(change) {
            said.insert_str(0, "Protects less. ");
        }
        said
    }

    /// What the page offers to change with the draft so that everything works together: the
    /// sentences, and the changes when each has one.
    #[must_use]
    pub fn better(&self, draft: &Draft) -> Vec<(String, Option<Change>)> {
        let planned = draft.planned(&self.known);
        let mut all: Vec<(String, Option<Change>)> = Vec::new();
        for (name, to) in &draft.wanted {
            let offers = entry(name).map(|row| planned.offers(row, to));
            for offer in offers.into_iter().flatten() {
                // Two rows can ask for the same thing.
                if !all.iter().any(|(say, _)| *say == offer.say) {
                    all.push((offer.say, offer.change));
                }
            }
        }
        all
    }
}

/// `pkexec soos-admin settings apply`, with the word that `polkit` and the journal keep when a change
/// protects less.
#[must_use]
pub fn save_command(changes: &[Asked]) -> (&'static str, Vec<String>) {
    let mut args = [SOOS_ADMIN_PROGRAM, "settings", "apply"]
        .map(str::to_owned)
        .to_vec();
    if changes.iter().any(lowers) {
        args.push("--lower-protection".to_owned());
    }
    (PKEXEC_PROGRAM, args)
}

/// `pkexec soos-admin lost-mode arm|clear`.
#[must_use]
pub fn lost_mode_command(on: bool) -> (&'static str, Vec<String>) {
    let verb = if on { "arm" } else { "clear" };
    let args = [SOOS_ADMIN_PROGRAM, "lost-mode", verb];
    (PKEXEC_PROGRAM, args.map(str::to_owned).to_vec())
}

impl SystemFeatureExecutor {
    /// Gives the changes to the administrator command and says what became of them.
    pub(crate) fn save_system(&self, changes: &[Asked]) -> Result<(), String> {
        let (program, args) = save_command(changes);
        let ran = self
            .runner
            .run_with(program, &args, &encode(changes), MOST_ANSWER)?;
        let said = String::from_utf8_lossy(&ran.stdout);
        match said.lines().find_map(Answer::parse) {
            Some(answer) => said_plainly(answer),
            // Nobody gave the password: the command never ran.
            None => Err(refusal(ran.code).unwrap_or(NO_ANSWER).to_owned()),
        }
    }
}

fn said_plainly(answer: Answer) -> Result<(), String> {
    let why = match answer {
        Answer::Saved | Answer::SavedPaused => return Ok(()),
        Answer::Changed | Answer::Lowers => CHANGED.to_owned(),
        Answer::NoKey => NO_KEY.to_owned(),
        Answer::Busy => BUSY.to_owned(),
        Answer::Refused(why) => {
            format!("Nothing was saved: the service does not accept this ({why})")
        }
        Answer::Failed(why) => format!("Nothing was saved: {why}"),
        Answer::PutBack(why) => {
            format!("Nothing was saved: {why}. The settings are as before")
        }
        Answer::NotPutBack(why) => format!(
            "The settings were not saved: {why}, and not everything could be put back. Look at \
             journalctl -u soos-daemon"
        ),
    };
    Err(why)
}

/// What to say once these changes are saved.
#[must_use]
pub(crate) fn saved(changes: &[Asked]) -> String {
    match changes {
        [one] => entry(one.name).map_or_else(String::new, |row| {
            let to = match &one.to {
                Value::Switch(true) => "on".to_owned(),
                Value::Switch(false) => "off".to_owned(),
                Value::Text(text) if text.is_empty() => "empty".to_owned(),
                to => Known::default().shown(row, to),
            };
            format!("{} is {to}", row.title)
        }),
        all => format!("Saved, {} changes", all.len()),
    }
}
