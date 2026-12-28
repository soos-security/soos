//! The small edit of a settings file (DUI140): only the asked keys move.

use soos_settings::{
    edit, entries, read_lights, read_remote, Change, EditError, Entry, Kind, Store, Value, Values,
};

const REMOTE: &str = "# Written by scripts/setup.sh.\n\
    allowed_logins = [\"alice@example.com\"]\n\
    rp_id = \"pc.example.ts.net\"   # the name of this PC\n\
    \n\
    # mine\n\
    allow_unlock = true  # since June\n\
    poll_interval_ms = 500\n\
    \n\
    # the app\n\
    [android]\n\
    package_name = \"org.soos.remote\"\n\
    allow_unlock = true\n";

fn to(name: &'static str, to: Value) -> Change {
    Change { name, to }
}

fn written_rows() -> impl Iterator<Item = &'static Entry> {
    entries()
        .filter(|row| row.kind == Kind::Own && [Store::Remote, Store::Lights].contains(&row.store))
}

/// Every value that the page offers for a row.
fn offered(row: &Entry) -> Vec<Value> {
    let mut values: Vec<Value> = row.choices().iter().map(|c| c.value.clone()).collect();
    if let Some(range) = row.range() {
        values.extend((range.least..=range.most).map(Value::Number));
    }
    values.extend([Value::Switch(true), Value::Switch(false)]);
    values.retain(|value| row.accepts(value));
    assert!(!values.is_empty(), "{}", row.name);
    values
}

fn read(row: &Entry, text: &str) -> Values {
    match row.store {
        Store::Remote => read_remote(text),
        _ => read_lights(text),
    }
}

/// DUI140: every offered value of every row can be written, in an empty file and in a full one,
/// and nothing else is read differently afterwards.
#[test]
fn test_dui140_every_offered_value_is_written_and_nothing_else_moves() {
    let mut rows = 0;
    for row in written_rows() {
        rows += 1;
        for value in offered(row) {
            for before in ["", REMOTE] {
                let after = edit(before, &[to(row.name, value.clone())]).unwrap();
                let mut wanted = read(row, before);
                wanted.insert(row.name, value.clone());
                assert_eq!(read(row, &after), wanted, "{} {value:?}", row.name);
            }
        }
    }
    assert!(rows > 20, "{rows}");
}

/// DUI140: comments, order, spaces and the `[android]` table keep every byte; a key that is
/// there changes in its place, and a new one goes above the first table.
#[test]
fn test_dui140_the_rest_of_the_file_keeps_every_byte() {
    let after = edit(REMOTE, &[to("remote.allow_unlock", Value::Switch(false))]).unwrap();
    let line = "allow_unlock = true  # since June";
    let new = "allow_unlock = false  # since June";
    assert_eq!(after, REMOTE.replace(line, new));

    let after = edit(REMOTE, &[to("remote.ring", Value::Switch(true))]).unwrap();
    let line = "poll_interval_ms = 500\n";
    assert_eq!(after, REMOTE.replace(line, &format!("{line}ring = true\n")));
}

/// DUI140: several changes are one new text, in the exact spelling that the setup knows.
#[test]
fn test_dui140_several_changes_at_once() {
    let asked = [
        to("remote.locate", Value::Switch(true)),
        to("remote.device_bound_actions", Value::Word("both")),
        to("remote.camera_quality", Value::Number(80)),
        to("remote.push_previews", Value::Word("generic")),
    ];
    let after = edit("rp_id = \"a.b\"\n", &asked).unwrap();
    assert_eq!(
        after,
        "rp_id = \"a.b\"\nlocate = \"on_request\"\ndevice_bound_actions = [\"unlock\", \"camera\"]\n\
         camera_quality = 80\npush_previews = \"generic\"\n"
    );
}

/// DUI140: a key in a table of `lights.toml`, however the person wrote the table.
#[test]
fn test_dui140_a_key_in_a_table() {
    let asked = [to("lights.keyboard_backlight.mode", Value::Word("off"))];
    for (before, after) in [
        ("", "[keyboard_backlight]\nmode = \"off\"\n"),
        (
            "[openrgb]\nport = 6742\n",
            "[openrgb]\nport = 6742\n\n[keyboard_backlight]\nmode = \"off\"\n",
        ),
        (
            "[keyboard_backlight]\npattern = \"pulse\"\n",
            "[keyboard_backlight]\npattern = \"pulse\"\nmode = \"off\"\n",
        ),
        (
            "keyboard_backlight = { mode = \"on\" }\n",
            "keyboard_backlight = { mode = \"off\" }\n",
        ),
        (
            "keyboard_backlight.mode = \"on\"\n",
            "keyboard_backlight.mode = \"off\"\n",
        ),
    ] {
        assert_eq!(edit(before, &asked).unwrap(), after);
    }
}

/// DUI140: a key without a row goes off with the row that it needs, and is never turned on.
#[test]
fn test_dui140_a_key_without_a_row_only_goes_off() {
    let alarm = |on| to("remote.intruder_alarm", Value::Switch(on));
    let ring = to("remote.ring", Value::Switch(false));
    assert_eq!(
        edit(
            "ring = true\nintruder_alarm = true\n",
            &[ring.clone(), alarm(false)]
        )
        .unwrap(),
        "ring = false\nintruder_alarm = false\n"
    );
    for refused in [
        alarm(true),
        to("remote.intruder_alarm_threshold", Value::Number(4)),
    ] {
        let asked = [ring.clone(), refused];
        assert_eq!(edit("ring = true\n", &asked), Err(EditError::NotOffered));
    }
}

/// DUI140: what is refused, and that a refusal says no value.
#[test]
fn test_dui140_what_is_refused() {
    let on = || to("remote.ring", Value::Switch(true));
    for (text, changes, why) in [
        ("ring = ", vec![on()], EditError::NotReadable),
        (
            "ring = true\nring = false\n",
            vec![on()],
            EditError::NotReadable,
        ),
        // Another type than the row has: the companion refuses this file already.
        ("ring = \"yes\"\n", vec![on()], EditError::NotReadable),
        ("[ring]\na = 1\n", vec![on()], EditError::NotReadable),
        ("", vec![], EditError::NotOffered),
        ("", vec![on(), on()], EditError::NotOffered),
        (
            "",
            vec![to("remote.camera_fps", Value::Number(11))],
            EditError::NotOffered,
        ),
        (
            "",
            vec![to("remote.camera_fps", Value::Other("5".to_owned()))],
            EditError::NotOffered,
        ),
        // One file at a time, and never a file of the administrator.
        (
            "",
            vec![
                on(),
                to("lights.keyboard_backlight.mode", Value::Word("on")),
            ],
            EditError::NotOffered,
        ),
        (
            "",
            vec![to("preview.remote_view", Value::Switch(true))],
            EditError::NotOffered,
        ),
        (
            "",
            vec![to("nothing", Value::Switch(true))],
            EditError::NotOffered,
        ),
        // Written by hand only.
        (
            "",
            vec![to("remote.rp_id", Value::Switch(true))],
            EditError::NotOffered,
        ),
    ] {
        assert_eq!(edit(text, &changes), Err(why), "{text:?} {changes:?}");
    }
    let table = "keyboard_backlight = 3\n";
    let asked = [to("lights.keyboard_backlight.mode", Value::Word("on"))];
    assert_eq!(edit(table, &asked), Err(EditError::NotReadable));
}

/// DUI149: what the app writes outlives a new run of the setup, which writes `remote.toml` again
/// from the keys that it knows.
#[test]
fn test_dui149_the_setup_keeps_every_key_that_the_app_writes() {
    let setup = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/setup.sh");
    let setup = std::fs::read_to_string(setup).unwrap();
    let known: Vec<&str> = setup
        .lines()
        .filter(|line| line.starts_with("readonly C") && line.contains("_KEYS=("))
        .flat_map(|line| line.split(['(', ')', ' ']))
        .collect();
    let rows = written_rows().filter(|row| row.store == Store::Remote);
    let keys: Vec<&str> = rows.map(Entry::key).collect();
    assert!(keys.len() > 15, "{keys:?}");
    for key in keys {
        assert!(known.contains(&key), "{key} is lost by the setup");
    }
}
