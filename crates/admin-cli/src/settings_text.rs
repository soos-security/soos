//! The new text of `daemon.toml` for `soos-admin settings apply` (GitHub #920.6), free keys and marked
//! blocks together. Pure: nothing here opens a file.
//!
//! The six keys that `absence-lock`, `sonar` and `key-unlock` keep in their marked blocks are written
//! by the functions of those commands, so that they and the setup still know their file. The
//! blocks are taken out first: a free key can then neither land inside one, where the next change
//! would delete it, nor behind one that carries its own header, where it would change table.

use soos_hwkey::KeyMode;
use soos_settings::{edit_daemon, entry, read_daemon, Account, Change, Value, Values};

use crate::absence_lock_config::{
    render_absence_lock, AbsenceLockRequest, ABSENCE_LOCK_BLOCK_BEGIN, ABSENCE_LOCK_BLOCK_END,
};
use crate::config_write::strip_managed_block;
use crate::key_unlock_config::{
    render_key_unlock, KeyUnlockRequest, KEY_UNLOCK_BLOCK_BEGIN, KEY_UNLOCK_BLOCK_END,
};
use crate::sonar_config::{render_sonar, SonarRequest, SONAR_BLOCK_BEGIN, SONAR_BLOCK_END};

const ABSENCE: [&str; 2] = ["presence.absence_lock", "presence.absence_lock_delay_s"];
const SONAR: [&str; 2] = ["presence.sonar_enabled", "presence.sonar_max_unconfirmed_s"];
const KEY: [&str; 2] = ["hwkey.mode", "hwkey.plain_stick"];

const NOT_VALID: &str = "daemon.toml is not valid; correct it by hand first";
const MARKERS: &str =
    "the lines that soos keeps in daemon.toml were changed by hand; correct them first";
const IN_A_BLOCK: &str =
    "daemon.toml holds a line of yours inside or right behind the lines that soos keeps; move it \
     under its own table first";

const NOTHING_TO_HOLD: &str = "a wait cannot be changed while what it belongs to is turned off";

/// `text` with every one of `changes`.
///
/// # Errors
///
/// Why it cannot be written, in words. No value of the file is in them.
pub fn new_text(text: &str, changes: &[Change], account: &Account<'_>) -> Result<String, String> {
    let blocks = |change: &Change| {
        ["presence.", "hwkey."]
            .iter()
            .any(|table| change.name.starts_with(table))
    };
    let edit = |text: &str, changes: &[Change]| {
        edit_daemon(text, changes, account).map_err(|_| NOT_VALID.to_owned())
    };
    if !changes.iter().any(blocks) {
        return edit(text, changes);
    }

    let mut bare = text.to_owned();
    for (begin, end) in [
        (SONAR_BLOCK_BEGIN, SONAR_BLOCK_END),
        (ABSENCE_LOCK_BLOCK_BEGIN, ABSENCE_LOCK_BLOCK_END),
        (KEY_UNLOCK_BLOCK_BEGIN, KEY_UNLOCK_BLOCK_END),
    ] {
        bare = strip_managed_block(&bare, begin, end).ok_or(MARKERS)?;
    }
    let left = table(&bare)?;
    if without_marked(table(text)?) != without_marked(left.clone()) {
        return Err(IN_A_BLOCK.to_owned());
    }
    // Keys that a person wrote stay theirs: they change in their place, and no block is added.
    let by_hand = |family: [&str; 2]| family.iter().any(|name| holds(&left, name));
    let hands = [ABSENCE, SONAR, KEY].map(|family| (family, by_hand(family)));
    let in_block = |change: &Change| {
        hands
            .iter()
            .any(|(family, by_hand)| !by_hand && family.contains(&change.name))
    };

    let mut wanted = read_daemon(text, account);
    wanted.extend(changes.iter().map(|c| (c.name, c.to.clone())));
    let free: Vec<Change> = changes.iter().filter(|c| !in_block(c)).cloned().collect();
    let mut new = edit(&bare, &free)?;

    let absence = is_on(&wanted, ABSENCE[0]);
    if !by_hand(ABSENCE) {
        if absence {
            let request = AbsenceLockRequest::On {
                delay_s: unusual(&wanted, ABSENCE[1])?,
            };
            new = kept(render_absence_lock(&new, request), new)?;
        } else {
            usual(&mut wanted, ABSENCE[1]);
        }
    }
    if !by_hand(SONAR) {
        if is_on(&wanted, SONAR[0]) {
            let request = SonarRequest::On {
                max_unconfirmed_s: unusual(&wanted, SONAR[1])?,
            };
            new = kept(render_sonar(&new, request), new)?;
        } else {
            usual(&mut wanted, SONAR[1]);
        }
    }
    if !by_hand(KEY) {
        let mode = match wanted.get(KEY[0]) {
            Some(Value::Word(word)) => KeyMode::parse(word),
            _ => None,
        };
        let request = KeyUnlockRequest {
            mode: mode.ok_or(NOT_VALID)?,
            plain_stick: Some(is_on(&wanted, KEY[1])),
        };
        new = kept(render_key_unlock(&new, request), new)?;
    }
    // A block that was taken out took its number: what was asked for it cannot be kept.
    if changes.iter().any(|c| wanted.get(c.name) != Some(&c.to)) {
        return Err(NOTHING_TO_HOLD.to_owned());
    }
    if read_daemon(&new, account) == wanted {
        Ok(new)
    } else {
        Err(NOT_VALID.to_owned())
    }
}

fn table(text: &str) -> Result<toml::Table, String> {
    text.parse().map_err(|_| NOT_VALID.to_owned())
}

/// The rendered text, or `old` when it already says what was asked.
fn kept(
    rendered: Result<Option<String>, crate::error::AdminCliError>,
    old: String,
) -> Result<String, String> {
    match rendered {
        Ok(new) => Ok(new.unwrap_or(old)),
        Err(why) => Err(why.to_string()),
    }
}

fn is_on(values: &Values, name: &str) -> bool {
    values.get(name) == Some(&Value::Switch(true))
}

/// A number that is not the default of the service, which a block leaves out.
fn unusual(values: &Values, name: &str) -> Result<Option<u64>, String> {
    let value = values.get(name);
    if value == entry(name).and_then(|row| row.default) {
        return Ok(None);
    }
    match value {
        Some(Value::Number(number)) => u64::try_from(*number).map(Some).map_err(|_| NOT_VALID),
        _ => Err(NOT_VALID),
    }
    .map_err(str::to_owned)
}

/// A block that is taken out takes its number with it.
fn usual(values: &mut Values, name: &'static str) {
    if let Some(default) = entry(name).and_then(|row| row.default) {
        values.insert(name, default.clone());
    }
}

fn holds(file: &toml::Table, name: &str) -> bool {
    name.split_once('.').is_some_and(|(table, key)| {
        file.get(table)
            .and_then(toml::Value::as_table)
            .is_some_and(|table| table.contains_key(key))
    })
}

/// `file` without the six keys, and without a table that held nothing else.
fn without_marked(mut file: toml::Table) -> toml::Table {
    for name in [ABSENCE, SONAR, KEY].as_flattened() {
        let Some((table, key)) = name.split_once('.') else {
            continue;
        };
        if let Some(toml::Value::Table(inner)) = file.get_mut(table) {
            inner.remove(key);
            if inner.is_empty() {
                file.remove(table);
            }
        }
    }
    file
}
