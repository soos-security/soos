//! The Settings page of the desktop app and the real parser of `remote.toml` (GitHub #920, matrix
//! DUI51).
//!
//! `crates/settings/tests/parsers/remote.txt` holds everything that the page can write, value by
//! value, and one step more. `soos-settings` proves that it is the text of its catalogue; here the
//! companion says whether the catalogue tells the truth. When this fails, a range, a default or a
//! word of the companion moved: change the row in `crates/settings/src/sections/`.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::path::Path;

use soos_remote::config::{parse_config_with_android, ConfigError, LoadedConfig};

/// Texts, each after a line `### <accepted | refused>: <what it is>`.
const TEXTS: &str = include_str!("../../../settings/tests/parsers/remote.txt");

fn parse(text: &str) -> Result<LoadedConfig, ConfigError> {
    parse_config_with_android(text, Some(Path::new("/run/user/1000")))
}

/// DUI51: every value that the page offers is accepted, together with what it needs in the same
/// file; one step outside, and what cannot stay on alone, is refused.
#[test]
fn test_dui51_the_companion_answers_as_the_settings_page_says() {
    let mut texts = 0;
    for text in TEXTS.split("### ").skip(1) {
        let (title, lines) = text.split_once('\n').unwrap();
        let read = parse(lines);
        let answer = if read.is_ok() { "accepted" } else { "refused" };
        assert!(
            title.starts_with(answer),
            "{title}: {answer} by the companion: {:?}",
            read.err()
        );
        texts += 1;
    }
    assert!(texts > 80, "{texts} texts");
}

/// DUI51: the defaults of the page are those of the companion for a file that names only the
/// person and the phone page.
#[test]
fn test_dui51_the_defaults_of_the_settings_page_are_those_of_the_companion() {
    let after = |title: &str| {
        let (_, rest) = TEXTS.split_once(title).unwrap();
        let (text, _) = rest.split_once("### ").unwrap();
        parse(text).unwrap()
    };
    assert!(
        after("### accepted: every default\n")
            == after("### accepted: nothing but what must be there\n"),
        "a default of the companion moved"
    );
}
