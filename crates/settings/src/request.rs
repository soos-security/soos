//! The list of changes that the app gives to `soos-admin settings apply` on its standard input.
//! Both sides use this file: the page offers nothing that the command refuses.

use toml::{Table, Value as Found};

use crate::catalogue::{Entry, Form, Kind, Store, Value};
use crate::sections::{entries, entry};

/// The most bytes of a list.
pub const MOST_BYTES: usize = 16 * 1024;
const MOST_CHANGES: usize = 64;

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

/// Whether "Save" writes `to` for `entry`: the closed list of what the administrator password can
/// change from the page. The rest keeps its commands (`AI/architect_spec_desktop_interface.md`
/// section 12.1).
#[must_use]
pub fn savable(entry: &Entry, to: &Value) -> bool {
    if entry.kind != Kind::Administrator || !entry.accepts(to) {
        return false;
    }
    match entry.name {
        "arrival"
        | "rule.network-lock"
        | "flag.disabled"
        | "flag.gdm.disable"
        | "preview.remote_view" => true,
        // It must be calibrated first, and question E of GitHub #920 is open.
        "presence.sonar_enabled" => *to == Value::Switch(false),
        // A camera chosen by name needs the list of the cameras of this PC.
        "pipeline.camera_device" => matches!(to, Value::Word(_)),
        name => entry.store == Store::Daemon && entries().any(|row| row.name == name),
    }
}

/// `changes` as text.
#[must_use]
pub fn encode(changes: &[Asked]) -> String {
    let list = changes.iter().map(|change| {
        let mut one = Table::new();
        one.insert("name".to_owned(), change.name.into());
        if let Some(from) = &change.from {
            one.insert("from".to_owned(), found(from));
        }
        one.insert("to".to_owned(), found(&change.to));
        Found::Table(one)
    });
    let mut file = Table::new();
    file.insert("change".to_owned(), Found::Array(list.collect()));
    file.to_string()
}

fn found(value: &Value) -> Found {
    match value {
        Value::Switch(on) => (*on).into(),
        Value::Number(number) => (*number).into(),
        Value::Word(word) => (*word).into(),
        Value::Text(text) => text.as_str().into(),
        Value::Other(text) => Found::Table(Table::from_iter([(
            "other".to_owned(),
            text.as_str().into(),
        )])),
    }
}

/// The changes of `text`, or `None` when anything in it is not a list of [`savable`] changes.
#[must_use]
pub fn decode(text: &str) -> Option<Vec<Asked>> {
    if text.len() > MOST_BYTES {
        return None;
    }
    let mut file: Table = text.parse().ok()?;
    let Some(Found::Array(list)) = file.remove("change") else {
        return None;
    };
    if !file.is_empty() || list.is_empty() || list.len() > MOST_CHANGES {
        return None;
    }
    let mut changes: Vec<Asked> = Vec::new();
    for one in list {
        let Found::Table(mut one) = one else {
            return None;
        };
        let row = entry(one.remove("name")?.as_str()?)?;
        let from = match one.remove("from") {
            Some(from) => Some(value(row, &from)?),
            None => None,
        };
        let to = value(row, &one.remove("to")?)?;
        let twice = changes.iter().any(|other| other.name == row.name);
        if !one.is_empty() || twice || !savable(row, &to) {
            return None;
        }
        changes.push(Asked {
            name: row.name,
            from,
            to,
        });
    }
    Some(changes)
}

fn value(row: &Entry, found: &Found) -> Option<Value> {
    Some(match found {
        Found::Boolean(on) => Value::Switch(*on),
        Found::Integer(number) => Value::Number(*number),
        Found::String(text) => {
            let mut words = row.choices().iter().map(|choice| &choice.value);
            let word = words.find(|word| matches!(word, Value::Word(own) if own == text));
            let default = row
                .default
                .filter(|word| matches!(word, Value::Word(own) if own == text));
            match (word.or(default), row.form) {
                (Some(word), _) => word.clone(),
                (None, Form::Text | Form::Camera) => Value::Text(text.clone()),
                _ => return None,
            }
        }
        Found::Table(other) if other.len() == 1 => {
            Value::Other(other.get("other")?.as_str()?.to_owned())
        }
        _ => return None,
    })
}

/// What `soos-admin settings apply` did, as the one line that it prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Saved, and the service runs with it.
    Saved,
    /// Saved. The service did not run and was not started.
    SavedPaused,
    /// This PC no longer has what the page showed.
    Changed,
    /// A change protects less, and the command was not told that the person knows.
    Lowers,
    /// A mode of the security key without a registered key.
    NoKey,
    /// Another change is being saved.
    Busy,
    /// The service refuses the new settings, with its reason.
    Refused(String),
    /// Nothing was written, and why.
    Failed(String),
    /// It did not work, and everything is as before.
    PutBack(String),
    /// It did not work, and not everything could be put back, or the service does not run.
    NotPutBack(String),
}

const ANSWER: &str = "soos-settings: ";
const MOST_WHY: usize = 300;

impl Answer {
    /// The line for the app, without its end.
    #[must_use]
    pub fn line(&self) -> String {
        let (word, why) = match self {
            Self::Saved => ("saved", ""),
            Self::SavedPaused => ("saved-paused", ""),
            Self::Changed => ("changed", ""),
            Self::Lowers => ("lowers", ""),
            Self::NoKey => ("no-key", ""),
            Self::Busy => ("busy", ""),
            Self::Refused(why) => ("refused", why.as_str()),
            Self::Failed(why) => ("failed", why.as_str()),
            Self::PutBack(why) => ("put-back", why.as_str()),
            Self::NotPutBack(why) => ("not-put-back", why.as_str()),
        };
        let why: String = why
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MOST_WHY)
            .collect();
        format!("{ANSWER}{word} {why}").trim_end().to_owned()
    }

    /// The answer of a line; `None` for anything else.
    #[must_use]
    pub fn parse(line: &str) -> Option<Self> {
        let line = line.trim_end().strip_prefix(ANSWER)?;
        let (word, why) = line.split_once(' ').unwrap_or((line, ""));
        let why = why.to_owned();
        Some(match word {
            "saved" => Self::Saved,
            "saved-paused" => Self::SavedPaused,
            "changed" => Self::Changed,
            "lowers" => Self::Lowers,
            "no-key" => Self::NoKey,
            "busy" => Self::Busy,
            "refused" => Self::Refused(why),
            "failed" => Self::Failed(why),
            "put-back" => Self::PutBack(why),
            "not-put-back" => Self::NotPutBack(why),
            _ => return None,
        })
    }

    /// Whether the changes are on this PC now.
    #[must_use]
    pub fn is_saved(&self) -> bool {
        matches!(self, Self::Saved | Self::SavedPaused)
    }
}
