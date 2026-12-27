//! The closed list: every row, in its order, with its words (DUI50).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use soos_settings::{
    entries, entry, Blocks, Condition, Control, Entry, Form, Kind, Known, Store, Value, Weaker,
    SECTIONS,
};

/// The whole page in words: what a person reads, then what the row is made of.
fn page() -> String {
    let mut page = String::new();
    for section in &SECTIONS {
        writeln!(page, "== {}\n{}", section.title, section.sentence).unwrap();
        for group in section.groups {
            writeln!(page, "\n-- {}", group.title).unwrap();
            for row in group.rows {
                write_row(&mut page, row);
            }
        }
        page.push('\n');
    }
    page
}

fn write_row(page: &mut String, row: &Entry) {
    let mark = row.mark.map(|m| format!(" ({m})")).unwrap_or_default();
    writeln!(page, "\n{}{mark}. {}", row.title, row.sentence).unwrap();
    let mut line = |what: &str, words: &str| {
        if !words.is_empty() {
            writeln!(page, "  {what}: {words}").unwrap();
        }
    };
    line("name", row.name);
    line("control", &control(row));
    line("buttons", &row.buttons.join(", "));
    line("stored", &stored(row));
    line("kind", kind(row.kind));
    line(
        "only with",
        &row.only_with.map(|f| format!("{f:?}")).unwrap_or_default(),
    );
    for need in row.needs {
        let on = match need.on {
            Condition::On(name) => format!("{name} on"),
            Condition::Off(name) => format!("{name} off"),
            Condition::OneOf(name, words) => format!("{name} is {}", words.join(" or ")),
            Condition::OffOr(name, fact) => format!("{name} off, or {fact:?}"),
            Condition::Fact(fact) => format!("{fact:?}"),
        };
        let blocks = match need.blocks {
            Blocks::Row => String::new(),
            Blocks::Choices(words) => format!(" (for {})", words.join(", ")),
            Blocks::Nothing => " (can be turned on before)".to_owned(),
        };
        line("needs", &format!("{on}{blocks}"));
    }
    line("also off", &row.also_off.join(", "));
    line("stays with", row.stays_with.unwrap_or_default());
    line(
        "protects less",
        &match row.weaker {
            Weaker::Neither => String::new(),
            Weaker::Order(lines) => {
                let lines: Vec<String> = lines.iter().map(|words| words.join(" or ")).collect();
                format!("in this order: {}", lines.join(", "))
            }
            other => format!("{other:?}"),
        },
    );
    for question in row.questions {
        line(
            &format!("asks, {:?}", question.when),
            &format!("{} {}", question.title, question.text),
        );
    }
    for (when, words) in row.notes {
        line("says", &format!("[{when}] {words}"));
    }
    for paragraph in row.more {
        line("more", paragraph);
    }
    for command in row.commands {
        line("command", command.say);
        for text in command.lines {
            line("  ", text);
        }
    }
    line("found with", row.words);
}

fn control(row: &Entry) -> String {
    let known = Known::default();
    let default = match row.default {
        Some(value) => format!(", {}", known.shown(row, value)),
        None => String::new(),
    };
    let numbers = |least: i64, most: i64, step: i64| {
        let text = |n| known.shown(row, &Value::Number(n));
        format!("{} to {}, step {}", text(least), text(most), text(step))
    };
    let choices = || {
        let choices: Vec<String> = row
            .choices()
            .iter()
            .map(|c| format!("{} {}", c.title, c.sentence).trim_end().to_owned())
            .collect();
        choices.join(" / ")
    };
    match row.control {
        Control::Switch => format!("switch{default}"),
        Control::Stepper(r) => format!("stepper, {}{default}", numbers(r.least, r.most, r.step)),
        Control::Slider(r) => format!("slider, {}{default}", numbers(r.least, r.most, r.step)),
        Control::Shown(r) => format!("shown, {}{default}", numbers(r.least, r.most, r.step)),
        Control::Segments(_) => format!("segments, {}{default}", choices()),
        Control::Menu(_) => format!("menu, {}{default}", choices()),
        Control::Cards(_) => format!("cards, {}{default}", choices()),
        Control::Field { most, hint } => format!("field, {most} characters, \"{hint}\""),
        Control::None => String::new(),
    }
}

fn stored(row: &Entry) -> String {
    let place = match row.store {
        Store::Daemon => "daemon.toml".to_owned(),
        Store::Remote => "remote.toml".to_owned(),
        Store::Lights => "lights.toml".to_owned(),
        Store::LockEyes => "lock-eyes.toml".to_owned(),
        Store::LockScreen => "lock-screen.toml".to_owned(),
        Store::Preferences => "gui-preferences.json".to_owned(),
        Store::Flag(path) => format!("no file {path}"),
        Store::Unit(name) => name.to_owned(),
        Store::Elsewhere(words) => words.to_owned(),
        Store::Nothing => return String::new(),
    };
    let values: Vec<String> = [Value::Switch(true), Value::Switch(false)]
        .iter()
        .chain(row.choices().iter().map(|c| &c.value))
        .chain(row.default)
        .filter_map(|value| row.written(value))
        .collect();
    match row.form {
        Form::None => place,
        _ => {
            let mut seen = BTreeSet::new();
            let values: Vec<String> = values
                .into_iter()
                .filter(|v| seen.insert(v.clone()))
                .collect();
            let values = match values.join(" | ") {
                none if none.is_empty() => none,
                values => format!(" = {values}"),
            };
            format!("{place}, {}{values}", row.key())
        }
    }
}

fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Administrator => "administrator, with Save",
        Kind::AdministratorNow => "administrator, at once",
        Kind::Own => "own, at once",
        Kind::Command => "a command to copy",
        Kind::Information => "information",
    }
}

/// DUI50: the catalogue is the closed list of the page, row by row and word for word. The file
/// was checked against the rows of the design; a word that changes here must change there.
#[test]
fn test_dui50_the_page_holds_these_rows_in_this_order_with_these_words() {
    let page = page();
    if page != include_str!("../catalogue.txt") {
        let written = concat!(env!("CARGO_TARGET_TMPDIR"), "/catalogue.txt");
        std::fs::write(written, page).unwrap();
        panic!("the page is not the one of tests/catalogue.txt any more: compare with {written}");
    }
}

/// DUI50: every row can be named, read and found.
#[test]
fn test_dui50_every_row_has_a_name_a_title_a_sentence_and_words() {
    let mut names = BTreeSet::new();
    for row in entries() {
        assert!(names.insert(row.name), "{} is there twice", row.name);
        assert!(entry(row.name).is_some_and(|found| std::ptr::eq(found, row)));
        assert!(!row.title.is_empty(), "{} has a title", row.name);
        assert!(!row.sentence.is_empty(), "{} has a sentence", row.name);
        assert!(!row.words.is_empty(), "{} has words", row.name);
        for words in [row.title, row.sentence, row.words] {
            assert_eq!(words, words.trim());
            assert!(!words.contains("  "), "{words}");
        }
    }
    assert_eq!(names.len(), 93);
}

/// DUI50: two rows of one group never share a title. One title comes twice on the page, in two
/// groups of Auto-lock, as in the design; the search tells the two apart (DUI57).
#[test]
fn test_dui50_titles_are_unique_in_their_group() {
    let mut in_group = BTreeSet::new();
    let mut titles = BTreeSet::new();
    let mut twice = Vec::new();
    for section in &SECTIONS {
        for group in section.groups {
            for row in group.rows {
                assert!(in_group.insert((group.title, row.title)), "{}", row.title);
                if !titles.insert(row.title) {
                    twice.push(row.title);
                }
            }
        }
    }
    assert_eq!(twice, ["Wait before locking"]);
}

/// DUI50: a default is a value that the page offers, and it can be written, except "Automatic"
/// of the processor threads, which is a missing key.
#[test]
fn test_dui50_a_default_is_a_value_that_the_page_offers() {
    for row in entries() {
        let Some(default) = row.default else { continue };
        if matches!(row.control, Control::Shown(_)) {
            continue;
        }
        assert!(row.accepts(default), "{}", row.name);
        let written = row.written(default).is_some();
        let has_a_form = row.form != Form::None;
        assert_eq!(
            written,
            has_a_form && row.name != "pipeline.inference_intra_threads",
            "{}",
            row.name
        );
    }
}

/// DUI110: what is copied at once goes to one place: lines for a file, or commands to run. A command
/// pasted in a file can make its reader refuse the whole file.
#[test]
fn test_dui110_no_step_mixes_a_file_and_commands() {
    let programs = ["sudo ", "systemctl ", "soos-", "tailscale ", "./scripts/"];
    let mut steps = 0;
    for row in entries() {
        let needed = row.needs.iter().filter_map(|need| need.command);
        for command in row.commands.iter().chain(needed) {
            let lines = command.lines.iter().filter(|line| !line.starts_with('#'));
            let runs: BTreeSet<bool> = lines
                .map(|line| programs.iter().any(|program| line.starts_with(program)))
                .collect();
            assert_eq!(runs.len(), 1, "{}: {:?}", row.title, command.lines);
            steps += 1;
        }
    }
    assert!(steps > 40, "every step was read: {steps}");
}
