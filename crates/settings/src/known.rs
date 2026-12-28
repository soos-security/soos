//! Everything the page knows about this PC, and what follows from all of it together.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::catalogue::{
    Blocks, Command, Condition, Entry, Fact, Need, Range, Section, Store, Unit, Value,
};
use crate::sections::{entry, ARRIVAL_FLAG};

/// The values that were read, by the name of their row or key. A name that is missing is unknown.
pub type Values = BTreeMap<&'static str, Value>;

/// Everything the page knows about this PC. What is missing is unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    /// The values of the rows and of the keys without a row. A flag file that is there is
    /// `Switch(false)`: it turns its row off.
    pub values: Values,
    /// What was found about this PC.
    pub facts: BTreeMap<Fact, bool>,
}

/// What a row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Not read, or it could not be read.
    Unknown,
    /// This value, and nothing keeps it from working.
    Is(Value),
    /// On, but it cannot work now.
    Paused {
        /// The value that was read.
        value: Value,
        /// Why, in words.
        why: &'static str,
        /// What to run to change that.
        command: Option<&'static Command>,
    },
    /// It cannot be turned on yet. The value is kept.
    Closed {
        /// The value that was read, when it is known.
        value: Option<Value>,
        /// What is missing, in words.
        why: &'static str,
        /// What to run to get it.
        command: Option<&'static Command>,
    },
    /// The row holds no value.
    Plain,
}

/// The least time for a request with any mode of the security key
/// (`soos_hwkey::KEY_MODE_MIN_TIMEOUT_MS`).
pub(crate) const KEY_LEAST_TIMEOUT_MS: i64 = 5000;

impl Known {
    /// The value of the row or key `name`, when it is known.
    ///
    /// "Unlock when I arrive" is on only when the flag file, the settings of the service and the
    /// choice of this account agree.
    #[must_use]
    pub fn value(&self, name: &str) -> Option<Value> {
        if name != "arrival" {
            return self.values.get(name).cloned();
        }
        let parts = [ARRIVAL_FLAG, "presence.enabled", "account.arrival"].map(|part| self.on(part));
        if parts.contains(&Some(false)) {
            Some(Value::Switch(false))
        } else if parts.contains(&None) {
            None
        } else {
            Some(Value::Switch(true))
        }
    }

    /// Puts `to` on top of what was read, as if it were saved. "Unlock when I arrive" turned on is
    /// its three parts; turned off, its flag file is enough.
    pub fn put(&mut self, name: &'static str, to: Value) {
        if name != "arrival" {
            self.values.insert(name, to);
            return;
        }
        if to == Value::Switch(true) {
            for part in ["presence.enabled", "account.arrival"] {
                self.values.insert(part, to.clone());
            }
        }
        self.values.insert(ARRIVAL_FLAG, to);
    }

    /// The value of `name` when it is a number.
    pub(crate) fn number(&self, name: &str) -> Option<i64> {
        match self.values.get(name) {
            Some(Value::Number(number)) => Some(*number),
            _ => None,
        }
    }

    /// Whether the row or key `name` is on; `None` when that is not known.
    #[must_use]
    pub fn on(&self, name: &str) -> Option<bool> {
        entry(name)?.is_on(&self.value(name)?)
    }

    /// Whether a need is met; `None` when that is not known.
    #[must_use]
    pub fn met(&self, need: &Need) -> Option<bool> {
        let fact = |fact| self.facts.get(&fact).copied();
        match need.on {
            Condition::On(name) => self.on(name),
            Condition::Off(name) => self.on(name).map(|on| !on),
            Condition::OneOf(name, words) => match self.value(name)? {
                Value::Word(word) => Some(words.contains(&word)),
                Value::Text(_) => Some(false),
                _ => None,
            },
            Condition::OffOr(name, other) => match self.on(name) {
                Some(false) => Some(true),
                _ => fact(other),
            },
            Condition::Fact(name) => fact(name),
        }
    }

    /// What the row shows, from everything that is known. A need that is not known is not said to
    /// be missing.
    #[must_use]
    pub fn state(&self, entry: &Entry) -> State {
        let value = self.value(entry.name);
        let on = value.as_ref().and_then(|v| entry.is_on(v)) == Some(true);
        let missing = entry
            .needs
            .iter()
            .find(|need| (on || need.blocks == Blocks::Row) && self.met(need) == Some(false));
        match (value, missing) {
            (Some(value), Some(need)) if on => State::Paused {
                value,
                why: need.paused,
                command: need.command,
            },
            (value, Some(need)) => State::Closed {
                value,
                why: need.missing,
                command: need.command,
            },
            (Some(value), None) => State::Is(value),
            (None, None) if entry.store == Store::Nothing => State::Plain,
            (None, None) => State::Unknown,
        }
    }

    /// The need that keeps this one value of the row from being chosen now.
    #[must_use]
    pub fn blocked(&self, entry: &Entry, to: &Value) -> Option<&'static Need> {
        entry.needs.iter().find(|need| match need.blocks {
            Blocks::Row => entry.is_on(to) != Some(false) && self.met(need) == Some(false),
            Blocks::Choices(words) => {
                matches!(to, Value::Word(word) if words.contains(word))
                    && self.met(need) != Some(true)
            }
            Blocks::Nothing => false,
        })
    }

    /// Whether the row is on the page of this PC.
    #[must_use]
    pub fn has_row(&self, entry: &Entry) -> bool {
        entry
            .only_with
            .is_none_or(|fact| self.facts.get(&fact) == Some(&true))
    }

    /// The numbers that the row offers on this PC, narrowed by the keys that it must agree with.
    #[must_use]
    pub fn range(&self, entry: &Entry) -> Option<Range> {
        let mut range = entry.range()?;
        match entry.name {
            "pipeline.face_backoff.base_cooldown_secs" => {
                if let Some(longest) = self.number(LONGEST_PAUSE) {
                    range.most = range.most.min(longest);
                }
            }
            "dispatcher.max_concurrent_connections" => {
                if let Some(kept) = self.number("peer_limits.reserved_root_connections") {
                    range.least = range.least.max(kept.saturating_add(1));
                }
            }
            "dispatcher.connection_timeout_ms" if self.on("hwkey.mode") == Some(true) => {
                range.least = KEY_LEAST_TIMEOUT_MS;
            }
            _ => {}
        }
        Some(range)
    }

    /// The title of the row, with the time over which this PC counts face checks.
    #[must_use]
    pub fn title(&self, entry: &Entry) -> Cow<'static, str> {
        match (entry.name, self.window_s()) {
            ("pipeline.rate_limit.max_attempts", Some(seconds)) if seconds != 60 => {
                format!("Face checks in {seconds} seconds").into()
            }
            _ => entry.title.into(),
        }
    }

    /// The sentence of the row, with the longest pause of this PC.
    #[must_use]
    pub fn sentence(&self, entry: &Entry) -> Cow<'static, str> {
        match (entry.name, self.number(LONGEST_PAUSE)) {
            ("pipeline.face_backoff.base_cooldown_secs", Some(seconds)) if seconds != 900 => {
                let longest = if seconds >= 120 && seconds % 60 == 0 {
                    format!("{} minutes", seconds / 60)
                } else {
                    Unit::Seconds.shown(seconds)
                };
                format!("Then longer each time, up to {longest}.").into()
            }
            _ => entry.sentence.into(),
        }
    }

    /// `value` of the row in words, with its unit.
    #[must_use]
    pub fn shown(&self, entry: &Entry, value: &Value) -> String {
        match (entry.name, value) {
            // The row says how many refused photos there are in all; the file holds how many
            // more than those before a pause.
            ("pipeline.face_backoff.password_required_vetoes", Value::Number(more)) => {
                let before = self
                    .number("pipeline.face_backoff.free_vetoes")
                    .unwrap_or(0);
                more.saturating_add(before).to_string()
            }
            ("pipeline.idle_timeout_secs", Value::Number(0)) => {
                entry.note("never").unwrap_or_default().to_owned()
            }
            _ => entry.plainly(value),
        }
    }

    /// The word beside a section in the list; `None` when there is none or it is not known.
    #[must_use]
    pub fn section_state(&self, section: &Section) -> Option<&'static str> {
        let on_off = |on: Option<bool>| on.map(|on| if on { "On" } else { "Off" });
        match section.title {
            "Unlocking" if self.on("latch.lost-mode") == Some(true) => Some("Lost mode is on"),
            "Unlocking" => on_off(self.any_works(&["flag.disabled"])),
            "Auto-lock" => on_off(self.any_works(&[
                "presence.absence_lock",
                "proximity.walk_away_lock",
                "hwkey.lock_on_removal",
            ])),
            "Phone" => match (
                self.on("unit.soos-remote"),
                self.facts.get(&Fact::PhoneLinked),
            ) {
                (Some(false), _) => Some("Off"),
                (Some(true), Some(true)) => Some("Linked"),
                (Some(true), Some(false)) => Some("Not linked"),
                _ => None,
            },
            "Alerts and view" => on_off(self.any_works(&[
                "remote.password_alerts",
                "remote.push_notifications",
                "remote.camera_view",
                "remote.ring",
                "remote.locate",
            ])),
            "Security key" => match self.value("hwkey.mode")? {
                Value::Word("off") => Some("Off"),
                Value::Word("fallback") => Some("Backup"),
                Value::Word("key_and_face") => Some("Key and face"),
                Value::Word("key_only") => Some("Key only"),
                _ => None,
            },
            "Protection" => match self.state(entry("alarm.armed")?) {
                State::Is(Value::Switch(true)) => Some("Armed"),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether one of these rows is on and works; `None` when that is not known.
    fn any_works(&self, names: &[&str]) -> Option<bool> {
        let states: Vec<State> = names
            .iter()
            .filter_map(|name| entry(name))
            .map(|row| self.state(row))
            .collect();
        if states
            .iter()
            .any(|state| matches!(state, State::Is(Value::Switch(true))))
        {
            Some(true)
        } else if states.contains(&State::Unknown) {
            None
        } else {
            Some(false)
        }
    }

    /// The least face checks per minute that leave enough for signing in while the camera looks
    /// every `interval_ms` (`DaemonConfig::presence_rate_limit_warnings`), or `None` when the
    /// length of the "minute" of this PC is not known.
    #[must_use]
    pub fn least_face_checks(&self, interval_ms: i64) -> Option<i64> {
        let window_ms = self.window_s()?.checked_mul(1000)?;
        let looks = window_ms
            .checked_add(interval_ms.checked_sub(1)?)?
            .checked_div(interval_ms)?;
        looks.checked_add(FACE_CHECKS_KEPT)
    }

    /// The seconds over which face checks are counted.
    pub(crate) fn window_s(&self) -> Option<i64> {
        self.number("pipeline.rate_limit.window_duration_secs")
    }
}

const LONGEST_PAUSE: &str = "pipeline.face_backoff.max_cooldown_secs";

/// Face checks that looking for the person never uses, so that signing in always has some
/// (`soos_presence_core::PRESENCE_RESERVED_ATTEMPTS`).
pub(crate) const FACE_CHECKS_KEPT: i64 = 5;
