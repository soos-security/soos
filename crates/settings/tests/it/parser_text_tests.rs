//! The texts that the owners of the three files read with their real parser (DUI51).
//!
//! Nothing here may depend on `soos-daemon` or `soos-remote`. So this suite writes, for each file,
//! what the page can write in it and one step more, with the answer that its owner has to give;
//! `settings_catalogue_tests.rs` of `soos-daemon`, `soos-remote` and `soos-lights` give every
//! text to the real parser.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use soos_settings::{
    entries, entry, read_daemon, read_lights, read_remote, Account, Change, Condition, Entry, Form,
    Known, Reads, Store, Unit, Value,
};

/// Lines of a file: the path of a key, and what is written after the equals sign.
type Lines = BTreeMap<String, String>;

/// These keys and values as lines.
fn lines(pairs: &[(&str, &str)]) -> Lines {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

/// The texts of one file, one after the other.
struct Texts {
    store: Store,
    /// What the file must hold besides the rows.
    base: Lines,
    all: String,
}

/// Rows whose owner accepts less than the page offers from below, and more from above. The page
/// is narrower there on purpose.
const LESS_IS_ACCEPTED: [&str; 3] = [
    "pipeline.idle_timeout_secs",
    "pipeline.evidence.daily_cap_per_uid",
    "pipeline.rate_limit.max_attempts",
];
const MORE_IS_ACCEPTED: [&str; 7] = [
    "pipeline.idle_timeout_secs",
    "pipeline.evidence.retention_days",
    "pipeline.evidence.daily_cap_per_uid",
    "pipeline.rate_limit.max_attempts",
    "pipeline.face_backoff.free_vetoes",
    "pipeline.face_backoff.password_required_vetoes",
    "dispatcher.max_concurrent_connections",
];

/// The TOML text of these lines.
fn toml_of(lines: &Lines) -> String {
    let mut tables: BTreeMap<&str, String> = BTreeMap::new();
    for (path, value) in lines {
        let (table, key) = path.rsplit_once('.').unwrap_or(("", path));
        writeln!(tables.entry(table).or_default(), "{key} = {value}").unwrap();
    }
    let mut text = String::new();
    for (table, keys) in tables {
        if !table.is_empty() {
            writeln!(text, "[{table}]").unwrap();
        }
        text.push_str(&keys);
    }
    text
}

/// What the page reads from these lines.
fn known(store: Store, lines: &Lines) -> Known {
    let text = toml_of(lines);
    let me = Account {
        uid: 1000,
        name: "alice",
    };
    Known {
        values: match store {
            Store::Daemon => read_daemon(&text, &me),
            Store::Remote => read_remote(&text),
            _ => read_lights(&text),
        },
        ..Known::default()
    }
}

/// The value of a row that lets what depends on it be on.
fn on(row: &Entry) -> Value {
    row.stays_with.map_or(Value::Switch(true), Value::Word)
}

impl Texts {
    fn add(&mut self, answer: &str, what: &str, lines: &Lines) {
        let mut all = self.base.clone();
        all.extend(lines.clone());
        write!(self.all, "### {answer}: {what}\n{}\n", toml_of(&all)).unwrap();
    }

    /// Sets `row` to `value` as the page does: what it needs in this file first, then the value
    /// with what follows from it.
    fn set(&self, lines: &mut Lines, row: &'static Entry, value: &Value) {
        if row.is_on(value) != Some(false) {
            for need in row.needs {
                let (name, value) = match need.on {
                    Condition::On(name) => (name, Value::Switch(true)),
                    Condition::OneOf(name, words) => (name, Value::Word(words[0])),
                    _ => continue,
                };
                let other = entry(name).unwrap();
                if other.store == self.store && other.written(&value).is_some() {
                    self.set(lines, other, &value);
                }
            }
        }
        let known = known(self.store, lines);
        lines.insert(row.key().to_owned(), row.written(value).unwrap());
        for change in known.follows(row, value) {
            self.put(lines, &change);
        }
    }

    /// Writes a change into the lines, when it is one of this file.
    fn put(&self, lines: &mut Lines, change: &Change) {
        let row = entry(change.name).unwrap();
        if row.store == self.store {
            lines.insert(row.key().to_owned(), row.written(&change.to).unwrap());
        }
    }

    /// Everything about one row: each value offered, and one step outside.
    fn add_row(&mut self, row: &'static Entry) {
        let ends = row.range().map(|r| [r.least, r.most]).into_iter().flatten();
        let values: Vec<Value> = [Value::Switch(true), Value::Switch(false)]
            .into_iter()
            .chain(row.choices().iter().map(|choice| choice.value.clone()))
            .chain(ends.map(Value::Number))
            .collect();
        for value in values.iter().filter(|value| row.written(value).is_some()) {
            let mut lines = Lines::new();
            self.set(&mut lines, row, value);
            let what = format!("{} = {}", row.key(), row.written(value).unwrap());
            let offers = known(self.store, &lines).offers(row, value);
            let answer = if offers.is_empty() {
                "accepted"
            } else {
                "warned"
            };
            self.add(answer, &what, &lines);
            for change in offers.into_iter().filter_map(|offer| offer.change) {
                self.put(&mut lines, &change);
                self.add("accepted", &format!("{what}, with what is offered"), &lines);
            }
        }
        if let Some(range) = row.range() {
            for (number, accepted) in [
                (
                    range.least - range.step,
                    LESS_IS_ACCEPTED.contains(&row.name),
                ),
                (
                    range.most + range.step,
                    MORE_IS_ACCEPTED.contains(&row.name),
                ),
            ] {
                if accepted {
                    continue;
                }
                let written = match row.form {
                    Form::Number(Unit::Hundredths) => {
                        format!("{}.{:02}", number / 100, number % 100)
                    }
                    _ => number.to_string(),
                };
                let what = format!("{} = {written}, not offered", row.key());
                let lines = Lines::from([(row.key().to_owned(), written)]);
                self.add("refused", &what, &lines);
            }
        }
        self.add_other_letters(row);
    }

    /// The same word in capital letters, as its owner reads it.
    fn add_other_letters(&mut self, row: &'static Entry) {
        let (word, read) = match row.form {
            Form::Words { on, read, .. } => (on, read),
            Form::Word(read) => match row.choices().last().unwrap().value {
                Value::Word(word) => (word, read),
                _ => return,
            },
            _ => return,
        };
        let value = match row.form {
            Form::Words { .. } => Value::Switch(true),
            _ => Value::Word(word),
        };
        let mut lines = Lines::new();
        self.set(&mut lines, row, &value);
        let written = match read {
            Reads::Trimmed => format!("\" {} \"", word.to_uppercase()),
            _ => format!("\"{}\"", word.to_uppercase()),
        };
        let what = format!("{} = {written}", row.key());
        lines.insert(row.key().to_owned(), written);
        let seen = known(self.store, &lines).values[row.name].clone();
        match read {
            Reads::Exactly => assert!(matches!(seen, Value::Other(_)), "{what}"),
            _ => assert_eq!(seen, value, "{what}"),
        }
        let refused = read == Reads::Exactly;
        self.add(if refused { "refused" } else { "accepted" }, &what, &lines);
    }

    /// A row that is turned off with what cannot stay on without it, and without that.
    fn add_children(&mut self, row: &'static Entry) {
        let children: Vec<_> = row
            .also_off
            .iter()
            .filter_map(|name| entry(name))
            .filter(|child| child.store == self.store)
            .collect();
        if children.is_empty() {
            return;
        }
        // What may go off with it stands on all the rows that take it along.
        let mut all_on = Lines::new();
        for child in children {
            let parents = entries().filter(|parent| parent.also_off.contains(&child.name));
            for parent in parents.filter(|parent| parent.store == self.store) {
                self.set(&mut all_on, parent, &on(parent));
            }
            self.set(&mut all_on, child, &Value::Switch(true));
        }
        self.add(
            "accepted",
            &format!("{} and what goes off with it", row.key()),
            &all_on,
        );
        let offs: Vec<Value> = match row.stays_with {
            Some(stays) => row
                .choices()
                .iter()
                .map(|choice| choice.value.clone())
                .filter(|value| *value != Value::Word(stays))
                .collect(),
            None => vec![row.off().unwrap()],
        };
        for off in offs {
            let written = row.written(&off).unwrap();
            let what = format!("{} = {written}", row.key());
            let mut alone = all_on.clone();
            alone.insert(row.key().to_owned(), written);
            self.add("refused", &format!("{what} alone"), &alone);
            let mut together = all_on.clone();
            self.set(&mut together, row, &off);
            self.add("accepted", &format!("{what} with what goes off"), &together);
        }
    }
}

/// Every text of one file: the defaults of the page, then each row, then what goes off together.
fn texts(store: Store, base: &[(&str, &str)], other_defaults: &[(&str, &str)]) -> Texts {
    let mut texts = Texts {
        store,
        base: lines(base),
        all: String::new(),
    };
    let rows: Vec<&'static Entry> = entries().filter(|row| row.store == store).collect();
    let mut defaults = lines(other_defaults);
    for row in &rows {
        if let Some(written) = row.default.and_then(|value| row.written(value)) {
            defaults.insert(row.key().to_owned(), written);
        }
    }
    texts.add("accepted", "nothing but what must be there", &Lines::new());
    texts.add("accepted", "every default", &defaults);
    for row in &rows {
        texts.add_row(row);
    }
    for row in &rows {
        texts.add_children(row);
    }
    texts
}

fn compare(name: &str, texts: &str, kept: &str) {
    if texts != kept {
        let written = format!("{}/{name}", env!("CARGO_TARGET_TMPDIR"));
        std::fs::write(&written, texts).unwrap();
        panic!("the page writes other texts than tests/parsers/{name}: compare with {written}");
    }
}

/// DUI51: `daemon.toml`. The default of a key without a row, and of the two rows of one account,
/// is written here, because no row writes it.
#[test]
fn test_dui51_the_texts_of_the_service() {
    let mut texts = texts(
        Store::Daemon,
        &[],
        &[
            ("presence.enabled", "true"),
            ("preview.enabled", "false"),
            ("preview.allowed_uids", "[]"),
            ("preview.remote_view", "false"),
            ("proximity.tap_unlock", "false"),
            ("pipeline.rate_limit.window_duration_secs", "60"),
            ("pipeline.face_backoff.max_cooldown_secs", "900"),
            ("peer_limits.reserved_root_connections", "2"),
        ],
    );
    texts.add(
        "accepted",
        "the two rows of one account",
        &lines(&[
            ("preview.enabled", "true"),
            ("preview.allowed_uids", "[1000]"),
            ("preview.remote_view", "true"),
            ("proximity.tap_unlock", "true"),
            ("proximity.tap_unlock_user", "\"alice\""),
        ]),
    );
    // The rules about two values, at their edge.
    for (answer, checks) in [("warned", "64"), ("accepted", "65")] {
        texts.add(
            answer,
            &format!("{checks} face checks per minute with a look every second"),
            &lines(&[
                ("presence.scan_interval_ms", "1000"),
                ("pipeline.rate_limit.max_attempts", checks),
            ]),
        );
    }
    for (answer, ms) in [("warned", "4500"), ("accepted", "5000")] {
        texts.add(
            answer,
            &format!("{ms} ms with a mode of the key"),
            &lines(&[
                ("hwkey.mode", "\"fallback\""),
                ("dispatcher.connection_timeout_ms", ms),
            ]),
        );
    }
    texts.add(
        "refused",
        "the lock by the camera without unlocking on arrival in the service",
        &lines(&[
            ("presence.enabled", "false"),
            ("presence.absence_lock", "\"on\""),
        ]),
    );
    compare(
        "daemon.txt",
        &texts.all,
        include_str!("../parsers/daemon.txt"),
    );
}

/// DUI51: `remote.toml`, with the two keys that the setup writes.
#[test]
fn test_dui51_the_texts_of_the_phone_companion() {
    let mut texts = texts(
        Store::Remote,
        &[
            ("allowed_logins", "[\"alice@example.com\"]"),
            ("rp_id", "\"pc.tail1234.ts.net\""),
        ],
        &[
            ("intruder_alarm", "false"),
            ("intruder_alarm_threshold", "3"),
        ],
    );
    // What a row says to need the phone page for, and what works without it.
    texts.base.remove("rp_id");
    for row in entries().filter(|row| row.store == Store::Remote) {
        if !row.accepts(&Value::Switch(true)) {
            continue;
        }
        let needs_it = row
            .needs
            .iter()
            .any(|need| need.on == Condition::On("remote.rp_id"));
        // The owner says nothing of these two: without the page no passkey can answer.
        let silent = ["remote.allow_unlock", "remote.allow_lock_funnel"].contains(&row.name);
        let mut lines = Lines::new();
        texts.set(&mut lines, row, &on(row));
        if silent {
            lines.retain(|key, _| key == row.key());
        }
        texts.add(
            if needs_it && !silent {
                "refused"
            } else {
                "accepted"
            },
            &format!("{} without rp_id", row.key()),
            &lines,
        );
    }
    compare(
        "remote.txt",
        &texts.all,
        include_str!("../parsers/remote.txt"),
    );
}

/// DUI51: `lights.toml`.
#[test]
fn test_dui51_the_texts_of_the_alarm_lights() {
    let texts = texts(Store::Lights, &[], &[]);
    compare(
        "lights.txt",
        &texts.all,
        include_str!("../parsers/lights.txt"),
    );
}
