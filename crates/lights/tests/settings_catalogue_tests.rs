//! The Settings page of the desktop app and the real parser of `lights.toml` (GitHub #920, matrix
//! DUI51).
//!
//! `crates/settings/tests/parsers/lights.txt` holds everything that the page can write.
//! `soos-settings` proves that it is the text of its catalogue; here the owner of the file says
//! whether the catalogue tells the truth.

#![allow(clippy::unwrap_used, reason = "test code")]

use soos_lights::driver::Pattern;
use soos_lights::kbd::resolve_mode;
use soos_lights::overrides::parse_overrides;

/// Texts, each after a line `### <accepted | refused>: <what it is>`.
const TEXTS: &str = include_str!("../../settings/tests/parsers/lights.txt");

/// DUI51: every word that the page offers is accepted, other letters are refused.
#[test]
fn test_dui51_the_lights_answer_as_the_settings_page_says() {
    let mut texts = 0;
    for text in TEXTS.split("### ").skip(1) {
        let (title, lines) = text.split_once('\n').unwrap();
        let answer = match parse_overrides(lines.as_bytes()) {
            Ok(_) => "accepted",
            Err(_) => "refused",
        };
        assert!(title.starts_with(answer), "{title}: {answer}");
        texts += 1;
    }
    assert_eq!(texts, 10);
}

/// DUI51: the defaults of the page are what the lights do without a file.
#[test]
fn test_dui51_the_defaults_of_the_settings_page_are_those_of_the_lights() {
    let (_, rest) = TEXTS.split_once("### accepted: every default\n").unwrap();
    let (defaults, _) = rest.split_once("### ").unwrap();
    let written = parse_overrides(defaults.as_bytes()).unwrap();
    let keyboard = written.keyboard_backlight;
    assert_eq!(keyboard.mode, Some(resolve_mode(None, None)));
    assert_eq!(keyboard.pattern, Some(Pattern::Strobe));
}
