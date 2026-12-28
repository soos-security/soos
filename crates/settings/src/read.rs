//! Reading the text of a settings file. The caller read the file, with its own bounds and checks.

use toml::{Table, Value as Found};

use crate::catalogue::{Entry, Form, Reads, Store, Unit, Value};
use crate::known::Values;
use crate::sections::{entries, KEYS};

/// The account that the page is shown to.
#[derive(Debug, Clone, Copy)]
pub struct Account<'a> {
    /// Its number, for `[preview] allowed_uids`.
    pub uid: u32,
    /// Its login name, for `[proximity] tap_unlock_user`.
    pub name: &'a str,
}

/// Every value of `daemon.toml` for `account`. A key that is not in the text has the default of
/// the service, so the text of a missing file is the empty text. A text that is not TOML gives
/// nothing: every value is then unknown.
#[must_use]
pub fn read_daemon(text: &str, account: &Account<'_>) -> Values {
    let Ok(file) = text.parse::<Table>() else {
        return Values::new();
    };
    let mut values = read_keys(&file, Store::Daemon);
    let mut put = |name: &'static str, value: Option<Value>| match value {
        Some(value) => values.insert(name, value),
        None => values.remove(name),
    };
    put("preview.allowed_uids", camera_view_of(&file, account.uid));
    put("proximity.tap_unlock", tap_of(&file, account.name));
    // The row shows a sum: without the other number it would show a wrong one.
    if !values.contains_key("pipeline.face_backoff.free_vetoes") {
        values.remove("pipeline.face_backoff.password_required_vetoes");
    }
    values
}

/// Every value of `remote.toml`. A text that is not TOML gives nothing. A PC without the file has
/// no phone companion: the caller then reads nothing.
#[must_use]
pub fn read_remote(text: &str) -> Values {
    let Ok(file) = text.parse::<Table>() else {
        return Values::new();
    };
    let mut values = read_keys(&file, Store::Remote);
    values.insert("remote.rp_id", Value::Switch(file.contains_key("rp_id")));
    values
}

/// Every value of `lights.toml`, whose missing file is the empty text. A text that is not TOML
/// gives nothing.
#[must_use]
pub fn read_lights(text: &str) -> Values {
    match text.parse::<Table>() {
        Ok(file) => read_keys(&file, Store::Lights),
        Err(_) => Values::new(),
    }
}

/// The rows and keys of one file.
pub(crate) fn read_keys(file: &Table, store: Store) -> Values {
    entries()
        .chain(&KEYS)
        .filter(|entry| entry.store == store)
        .filter_map(|entry| {
            let value = match find(file, entry.key()) {
                Ok(Some(found)) => value_of(entry, found)?,
                Ok(None) => entry.default?.clone(),
                Err(NotATable) => return None,
            };
            Some((entry.name, value))
        })
        .collect()
}

/// A key on the way to the one looked for holds something else than a table.
struct NotATable;

/// The value of the dotted `path`, or `None` when the key is not there.
fn find<'t>(file: &'t Table, path: &str) -> Result<Option<&'t Found>, NotATable> {
    let mut table = file;
    let mut keys = path.split('.').peekable();
    while let Some(key) = keys.next() {
        match table.get(key) {
            None => return Ok(None),
            Some(found) if keys.peek().is_none() => return Ok(Some(found)),
            Some(Found::Table(inner)) => table = inner,
            Some(_) => return Err(NotATable),
        }
    }
    Ok(None)
}

/// The value of a row from what its key holds; `None` when it is of another type, which the
/// owner of the file refuses.
fn value_of(entry: &Entry, found: &Found) -> Option<Value> {
    Some(match (entry.form, found) {
        (Form::Bool, Found::Boolean(on)) => Value::Switch(*on),
        (Form::Words { on, off, read }, Found::String(word)) => {
            if read.same(word, on) || read.same(word, off) {
                Value::Switch(read.same(word, on))
            } else {
                Value::Other(word.clone())
            }
        }
        (Form::Number(Unit::Hundredths), Found::Integer(number)) => number
            .checked_mul(100)
            .map_or_else(|| Value::Other(number.to_string()), Value::Number),
        (Form::Number(Unit::Hundredths), Found::Float(number)) => hundredths(&number.to_string()),
        (Form::Number(_), Found::Integer(number)) => Value::Number(*number),
        (Form::Word(read), Found::String(word)) => {
            choice_of(entry, word, read).unwrap_or_else(|| Value::Other(word.clone()))
        }
        (Form::Camera, Found::String(path)) => {
            choice_of(entry, path, Reads::Trimmed).unwrap_or_else(|| Value::Text(path.clone()))
        }
        (Form::Text, Found::String(text)) => Value::Text(text.clone()),
        (Form::Actions, Found::Array(list)) => actions(list, found),
        _ => return None,
    })
}

/// The choice that a word of the file means.
fn choice_of(entry: &Entry, word: &str, read: Reads) -> Option<Value> {
    entry
        .choices()
        .iter()
        .find(|choice| {
            matches!(choice.value, Value::Word(own) if read.same(word, own))
                || choice.also.iter().any(|other| read.same(word, other))
        })
        .map(|choice| choice.value.clone())
}

/// A decimal number as whole hundredths, or as it is when it is finer than that.
fn hundredths(text: &str) -> Value {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = format!("{whole}{part:0<2}");
    match digits.parse() {
        Ok(number) if part.len() <= 2 => Value::Number(number),
        _ => Value::Other(text.to_owned()),
    }
}

/// `device_bound_actions` as one of the four choices, or as it is.
fn actions(list: &[Found], found: &Found) -> Value {
    let words: Vec<&str> = list.iter().filter_map(Found::as_str).collect();
    let word = match words.as_slice() {
        _ if words.len() != list.len() => None,
        [] => Some("none"),
        ["unlock"] => Some("unlock"),
        ["camera"] => Some("camera"),
        ["unlock", "camera"] | ["camera", "unlock"] => Some("both"),
        _ => None,
    };
    word.map_or_else(|| Value::Other(found.to_string()), Value::Word)
}

/// "Camera view for this account": `[preview] enabled`, and the account in `allowed_uids`.
fn camera_view_of(file: &Table, uid: u32) -> Option<Value> {
    let enabled = match find(file, "preview.enabled").ok()? {
        None => false,
        Some(found) => found.as_bool()?,
    };
    let allowed = match find(file, "preview.allowed_uids").ok()? {
        None => Vec::new(),
        Some(found) => found
            .as_array()?
            .iter()
            .map(Found::as_integer)
            .collect::<Option<_>>()?,
    };
    Some(Value::Switch(enabled && allowed.contains(&i64::from(uid))))
}

/// "Unlock with a tap on my phone": `tap_unlock` opens the session of `tap_unlock_user` only.
fn tap_of(file: &Table, name: &str) -> Option<Value> {
    let on = match find(file, "proximity.tap_unlock").ok()? {
        None => false,
        Some(found) => found.as_bool()?,
    };
    let user = match find(file, "proximity.tap_unlock_user").ok()? {
        None => None,
        Some(found) => Some(found.as_str()?),
    };
    Some(match user {
        Some(user) if on && user != name => Value::Other(format!("On for {user}")),
        user => Value::Switch(on && user == Some(name)),
    })
}
