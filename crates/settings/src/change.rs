//! What a change asks, what goes with it, and whether it lowers a protection.

use crate::catalogue::{
    Entry, Form, Question, Store, Unit, Value, Weaker, When, DAEMON_FILE, LIGHTS_FILE, REMOTE_FILE,
};
use crate::known::{Known, FACE_CHECKS_KEPT, KEY_LEAST_TIMEOUT_MS};
use crate::sections::entry;

/// A new value for a row or key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Stable name of the row or key.
    pub name: &'static str,
    /// The value to write.
    pub to: Value,
}

/// A second change that goes well with the first. The person decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Why, in words.
    pub say: String,
    /// The change offered, when one of the values that the page offers is enough.
    pub change: Option<Change>,
}

/// How to write a value without the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByHand {
    /// What to write, and where.
    pub say: String,
    /// The command that applies it.
    pub run: &'static str,
}

const FREE: &str = "pipeline.face_backoff.free_vetoes";
const MORE: &str = "pipeline.face_backoff.password_required_vetoes";
const CHECKS: &str = "pipeline.rate_limit.max_attempts";
const INTERVAL: &str = "presence.scan_interval_ms";
const TIMEOUT: &str = "dispatcher.connection_timeout_ms";
const LOST_AFTER: &str = "lost_mode.auto_arm_after_hours";

/// Rows that only a command writes, inside its own marked block of `daemon.toml`. It refuses a
/// file with a line written by hand beside the block, so their [`Entry::commands`] say how to
/// change them.
const MARKED: [&str; 6] = [
    "presence.absence_lock",
    "presence.absence_lock_delay_s",
    "presence.sonar_enabled",
    "presence.sonar_max_unconfirmed_s",
    "hwkey.mode",
    "hwkey.plain_stick",
];

impl Entry {
    /// Whether going from `from` to `to` lowers a protection, worked out from the two values.
    /// When the present value is not known, every value but the most protective one does.
    #[must_use]
    pub fn lowers(&self, from: Option<&Value>, to: &Value) -> bool {
        if self.weaker == Weaker::Neither || from == Some(to) {
            return false;
        }
        let Some(after) = self.strength(to) else {
            return true;
        };
        match from.and_then(|value| self.strength(value)) {
            // Two words of one line protect against different things.
            Some(before) if matches!(self.weaker, Weaker::Order(_)) => after <= before,
            Some(before) => after < before,
            None => Some(after) != self.best(),
        }
    }

    /// How much a value protects, more is better; `None` for a value that cannot be compared.
    /// Numbers count double, so that a value between two whole numbers has its place.
    fn strength(&self, value: &Value) -> Option<i64> {
        let number = |value: &Value| match value {
            Value::Number(number) => number.checked_mul(2),
            Value::Other(text) if self.form == Form::Number(Unit::Hundredths) => {
                let (whole, part) = text.split_once('.')?;
                let digits = format!("{whole}{}", part.get(..2)?);
                digits.parse::<i64>().ok()?.checked_mul(2)?.checked_add(1)
            }
            _ => None,
        };
        match (self.weaker, value) {
            (Weaker::On, Value::Switch(on)) => Some(i64::from(!on)),
            (Weaker::Off, Value::Switch(on)) => Some(i64::from(*on)),
            (Weaker::Lower, _) => number(value),
            (Weaker::Later, Value::Number(0)) => Some(i64::MIN),
            (Weaker::Higher | Weaker::Later, _) => number(value)?.checked_neg(),
            (Weaker::Order(lines), Value::Word(word)) => {
                let line = lines.iter().position(|words| words.contains(word))?;
                i64::try_from(line).ok()?.checked_neg()
            }
            _ => None,
        }
    }

    /// The strength of the most protective value that the row offers.
    fn best(&self) -> Option<i64> {
        let ends = self
            .range()
            .map(|range| [Value::Number(range.least), Value::Number(range.most)]);
        self.choices()
            .iter()
            .map(|choice| &choice.value)
            .chain(ends.iter().flatten())
            .chain(&[Value::Switch(true), Value::Switch(false)])
            .filter(|value| self.accepts(value))
            .filter_map(|value| self.strength(value))
            .max()
    }

    /// How to write `to` in the file of the row without the app, and the command that applies it.
    /// `None` when the row is not in one of the three files, the page does not offer `to`, or
    /// only a command writes it: [`Entry::commands`] then has it.
    #[must_use]
    pub fn by_hand(&self, to: &Value) -> Option<ByHand> {
        if MARKED.contains(&self.name) {
            return None;
        }
        let line = |key: &str| Some(format!("`{key} = {}`", self.written(to)?));
        let (say, run) = match self.store {
            Store::Daemon => (
                match self.key().rsplit_once('.') {
                    Some((table, key)) => {
                        format!(
                            "As root, set {} under [{table}] in {DAEMON_FILE}",
                            line(key)?
                        )
                    }
                    None => format!(
                        "As root, set {} at the top of {DAEMON_FILE}",
                        line(self.key())?
                    ),
                },
                "sudo systemctl restart soos-daemon.service",
            ),
            Store::Remote => (
                format!("Set {} in {REMOTE_FILE}", line(self.key())?),
                "systemctl --user restart soos-remote.service",
            ),
            Store::Lights => {
                let (table, key) = self.key().rsplit_once('.')?;
                (
                    format!("Set {} under [{table}] in {LIGHTS_FILE}", line(key)?),
                    "systemctl --user restart soos-lights.service",
                )
            }
            _ => return None,
        };
        Some(ByHand {
            say: format!("{say}, then run:"),
            run,
        })
    }
}

impl Known {
    /// The questions that a change asks, in the order of the row.
    #[must_use]
    pub fn questions(&self, entry: &Entry, to: &Value) -> Vec<&'static Question> {
        let from = self.value(entry.name);
        let was = from.as_ref().and_then(|value| entry.is_on(value));
        let is = entry.is_on(to);
        let (on, off) = (
            is == Some(true) && was != Some(true),
            is == Some(false) && was != Some(false),
        );
        entry
            .questions
            .iter()
            .filter(|question| match question.when {
                When::TurnedOn => on,
                When::TurnedOff => off,
                When::TurnedOffWhile(other) => off && self.on(other) == Some(true),
                When::OnWithout(fact) => is == Some(true) && self.facts.get(&fact) == Some(&false),
            })
            .collect()
    }

    /// The changes written together with a change, in the same write. What cannot stay on without
    /// the row goes off; nothing is ever turned on.
    #[must_use]
    pub fn follows(&self, entry: &Entry, to: &Value) -> Vec<Change> {
        let stays = match entry.stays_with {
            Some(word) => *to == Value::Word(word),
            None => entry.is_on(to) == Some(true),
        };
        let mut changes = Vec::new();
        if !stays {
            for name in entry.also_off {
                let child = crate::entry(name);
                if self.on(name) != Some(false) {
                    if let Some((child, off)) = child.and_then(|child| Some((child, child.off()?)))
                    {
                        changes.push(Change {
                            name: child.name,
                            to: off,
                        });
                    }
                }
            }
        }
        match (entry.name, to) {
            // A mode of the security key needs time for the touch and the PIN.
            ("hwkey.mode", _) if entry.is_on(to) == Some(true) => {
                if self
                    .number(TIMEOUT)
                    .is_some_and(|ms| ms < KEY_LEAST_TIMEOUT_MS)
                {
                    changes.push(Change {
                        name: TIMEOUT,
                        to: Value::Number(KEY_LEAST_TIMEOUT_MS),
                    });
                }
            }
            // The other row keeps its sum: the file holds the difference.
            (FREE, Value::Number(free)) => changes.extend(self.same_sum(*free)),
            _ => {}
        }
        changes
    }

    /// The difference that keeps "Refused photos before the password" where it is.
    fn same_sum(&self, free: i64) -> Option<Change> {
        let row = entry(MORE)?;
        let range = row.range()?;
        let (before, more) = (self.number(FREE)?, self.number(MORE)?);
        // A difference that the page does not offer stays as it is.
        if !range.offers(more) {
            return None;
        }
        let wanted = before
            .checked_add(more)?
            .checked_sub(free)?
            .clamp(range.least, range.most);
        (wanted != more).then_some(Change {
            name: row.name,
            to: Value::Number(wanted),
        })
    }

    /// The other values that the page offers to change with this one. Asked with the present
    /// value, it says what does not fit together now.
    #[must_use]
    pub fn offers(&self, entry: &Entry, to: &Value) -> Vec<Offer> {
        let mut offers = Vec::new();
        if matches!(entry.name, "flag.disabled" | "flag.gdm.disable")
            && *to == Value::Switch(false)
            && self.on(LOST_AFTER) == Some(true)
        {
            offers.push(Offer {
                say: "soos will no longer see your passwords and would turn lost mode on by \
                      itself. Set this to Never?"
                    .to_owned(),
                change: Some(Change {
                    name: LOST_AFTER,
                    to: Value::Number(0),
                }),
            });
        }
        match (entry.name, to) {
            (INTERVAL, Value::Number(interval)) => {
                offers.extend(self.checks_for(*interval, self.number(CHECKS), CHECKS));
            }
            (CHECKS, Value::Number(checks)) => {
                if let Some(interval) = self.number(INTERVAL) {
                    offers.extend(self.checks_for(interval, Some(*checks), INTERVAL));
                }
            }
            _ => {}
        }
        offers
    }

    /// The rule of "Look for me every" and "Face checks per minute": when `checks` are too few
    /// for a look every `interval` milliseconds, says so and offers to change the row `other`.
    fn checks_for(&self, interval: i64, checks: Option<i64>, other: &'static str) -> Option<Offer> {
        let checks = checks?;
        let least = self.least_face_checks(interval)?;
        if checks >= least {
            return None;
        }
        let every = entry(INTERVAL)?.plainly(&Value::Number(interval));
        let per = match self.window_s()? {
            60 => "face checks per minute".to_owned(),
            seconds => format!("face checks in {seconds} seconds"),
        };
        let row = entry(other)?;
        let wanted = if other == CHECKS {
            least
        } else {
            // The longest pause between two looks that these checks allow, rounded up.
            let looks = checks.checked_sub(FACE_CHECKS_KEPT).filter(|n| *n > 0);
            let window = self.window_s()?.checked_mul(1000)?;
            match looks {
                Some(looks) => window
                    .checked_add(looks.checked_sub(1)?)?
                    .checked_div(looks)?,
                None => i64::MAX,
            }
        };
        Some(Offer {
            say: format!("With a check every {every}, allow at least {least} {per}."),
            change: row
                .range()
                .and_then(|range| range.at_least(wanted))
                .map(|number| Change {
                    name: row.name,
                    to: Value::Number(number),
                }),
        })
    }
}
