//! A small edit of the text of a settings file: comments, order and unknown keys stay.

use toml::Table;
use toml_edit::{DocumentMut, Item, TableLike};

use crate::catalogue::{Entry, Kind, Store};
use crate::change::Change;
use crate::read::read_keys;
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
