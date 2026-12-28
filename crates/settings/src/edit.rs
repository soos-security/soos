//! A small edit of the text of a settings file: comments, order and unknown keys stay.

use toml::Table;
use toml_edit::{Array, DocumentMut, Item, TableLike};

use crate::catalogue::{Entry, Kind, Store, Value};
use crate::change::Change;
use crate::read::{read_daemon, read_keys, Account};
use crate::request::savable;
use crate::sections::{entries, entry};

/// Why a text was not edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// The text is not TOML, or an asked key holds something else than its row does.
    NotReadable,
    /// Not a change that the page makes: no value of the row, twice the same row, two files, or
    /// a file that is not the person's own.
    NotOffered,
}

/// `text` with every one of `changes`, which are all of one file: `remote.toml` or
/// `lights.toml`. The new text is read again: exactly the asked keys have moved.
///
/// # Errors
///
/// [`EditError`]; nothing is then to be written.
pub fn edit(text: &str, changes: &[Change]) -> Result<String, EditError> {
    let asked = asked(changes).ok_or(EditError::NotOffered)?;
    let store = asked.first().ok_or(EditError::NotOffered)?.0.store;
    let mut before: Table = text.parse().map_err(|_| EditError::NotReadable)?;
    let known = read_keys(&before, store);
    if asked.iter().any(|(row, _)| !known.contains_key(row.name)) {
        return Err(EditError::NotReadable);
    }
    let mut file: DocumentMut = text.parse().map_err(|_| EditError::NotReadable)?;
    for (row, written) in &asked {
        let value = written.parse().map_err(|_| EditError::NotOffered)?;
        put(file.as_table_mut(), row.key(), value).ok_or(EditError::NotReadable)?;
    }
    let edited = file.to_string();

    let mut after: Table = edited.parse().map_err(|_| EditError::NotReadable)?;
    let mut wanted = known;
    wanted.extend(
        changes
            .iter()
            .map(|change| (change.name, change.to.clone())),
    );
    let same = read_keys(&after, store) == wanted;
    for (row, _) in &asked {
        take(&mut before, row.key());
        take(&mut after, row.key());
    }
    if same && before == after {
        Ok(edited)
    } else {
        Err(EditError::NotReadable)
    }
}

/// The text of `daemon.toml` with every one of `changes`, for `account`: the camera view and the tap
/// are its own, and what other accounts have stays. The keys that a command writes in its marked
/// block go through that command, not through here.
///
/// # Errors
///
/// [`EditError`]; nothing is then to be written.
pub fn edit_daemon(
    text: &str,
    changes: &[Change],
    account: &Account<'_>,
) -> Result<String, EditError> {
    let mut before: Table = text.parse().map_err(|_| EditError::NotReadable)?;
    let mut wanted = read_daemon(text, account);
    let mut file: DocumentMut = text.parse().map_err(|_| EditError::NotReadable)?;
    let mut moved: Vec<&str> = Vec::new();
    for change in changes {
        let row = entry(change.name).ok_or(EditError::NotOffered)?;
        // Turning the arrival on needs this key, which has no row.
        let arrival = row.name == "presence.enabled" && change.to == Value::Switch(true);
        if row.store != Store::Daemon || !(arrival || savable(row, &change.to)) {
            return Err(EditError::NotOffered);
        }
        if !wanted.contains_key(row.name) {
            return Err(EditError::NotReadable);
        }
        let root = file.as_table_mut();
        let on = change.to == Value::Switch(true);
        moved.push(row.key());
        let done = match (row.name, row.written(&change.to)) {
            ("preview.allowed_uids", _) => {
                moved.push("preview.enabled");
                put_view(root, account.uid, on)
            }
            ("proximity.tap_unlock", _) => {
                moved.push("proximity.tap_unlock_user");
                put(root, row.key(), on.into()).and_then(|()| {
                    let user = "proximity.tap_unlock_user";
                    if on {
                        put(root, user, account.name.into())
                    } else {
                        Some(())
                    }
                })
            }
            (_, Some(written)) => {
                let value = written.parse().map_err(|_| EditError::NotOffered)?;
                put(root, row.key(), value)
            }
            // "Automatic" of the processor threads is a missing key.
            (_, None) => drop_key(root, row.key()),
        };
        done.ok_or(EditError::NotReadable)?;
        wanted.insert(row.name, change.to.clone());
    }
    let edited = file.to_string();

    let mut after: Table = edited.parse().map_err(|_| EditError::NotReadable)?;
    for key in moved {
        take(&mut before, key);
        take(&mut after, key);
    }
    if before == after && read_daemon(&edited, account) == wanted {
        Ok(edited)
    } else {
        Err(EditError::NotReadable)
    }
}

/// Lets `uid` see the camera, or no longer. An account that is in the list of a view that is off
/// does not get it back with this one.
fn put_view(root: &mut dyn TableLike, uid: u32, on: bool) -> Option<()> {
    let uid = i64::from(uid);
    let preview = root.get("preview").and_then(Item::as_table_like);
    let find = |key| preview.and_then(|table| table.get(key));
    let open = find("enabled").and_then(Item::as_bool) == Some(true);
    let old = find("allowed_uids").and_then(Item::as_array).cloned();
    let mut list = match (old, on && !open) {
        (Some(list), false) => list,
        _ => Array::new(),
    };
    list.retain(|one| one.as_integer() != Some(uid));
    if on {
        list.push(uid);
    }
    let anyone = !list.is_empty();
    put(root, "preview.allowed_uids", list.into())?;
    // Nobody is left: the view goes off. Somebody else is: it stays as it is.
    if on || !anyone {
        put(root, "preview.enabled", on.into())?;
    }
    Some(())
}

/// Takes the key at the dotted `path` out of the file.
fn drop_key(table: &mut dyn TableLike, path: &str) -> Option<()> {
    match path.split_once('.') {
        Some((first, rest)) => match table.get_mut(first) {
            Some(inner) => drop_key(inner.as_table_like_mut()?, rest),
            None => Some(()),
        },
        None => {
            table.remove(path);
            Some(())
        }
    }
}

/// The row of each change and the value as it is written, or `None` when the page does not make
/// one of them.
fn asked(changes: &[Change]) -> Option<Vec<(&'static Entry, String)>> {
    let mut asked: Vec<(&'static Entry, String)> = Vec::new();
    for change in changes {
        let row = entry(change.name)?;
        let own = row.kind == Kind::Own && matches!(row.store, Store::Remote | Store::Lights);
        // A key without a row only goes off, with the row that it needs.
        let own =
            own && (entries().any(|e| e.name == row.name) || row.off() == Some(change.to.clone()));
        let fits = asked
            .iter()
            .all(|(other, _)| other.store == row.store && other.name != row.name);
        if !own || !fits {
            return None;
        }
        asked.push((row, row.written(&change.to)?));
    }
    Some(asked)
}

/// Puts `value` at the dotted `path`. A key that is there keeps its place and its comment.
fn put(table: &mut dyn TableLike, path: &str, mut value: toml_edit::Value) -> Option<()> {
    if let Some((first, rest)) = path.split_once('.') {
        if !table.contains_key(first) {
            table.insert(first, toml_edit::table());
        }
        return put(table.get_mut(first)?.as_table_like_mut()?, rest, value);
    }
    if let Some(old) = table.get(path).and_then(Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    match table.get_mut(path) {
        Some(item) => *item = Item::Value(value),
        None => {
            table.insert(path, Item::Value(value));
        }
    }
    Some(())
}

/// Takes the key at the dotted `path` away, and the tables that are empty without it.
fn take(table: &mut Table, path: &str) {
    let Some((first, rest)) = path.split_once('.') else {
        table.remove(path);
        return;
    };
    if let Some(toml::Value::Table(inner)) = table.get_mut(first) {
        take(inner, rest);
        if inner.is_empty() {
            table.remove(first);
        }
    }
}
