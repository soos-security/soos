//! The Settings page of the desktop app and the real parser of `daemon.toml` (GitHub #920, matrix
//! DUI51).
//!
//! `crates/settings/tests/parsers/daemon.txt` holds everything that the page can write, value by
//! value, and one step more. `soos-settings` proves that it is the text of its catalogue; here the
//! service says whether the catalogue tells the truth. When this fails, a range, a default or a
//! word of the service moved: change the row in `crates/settings/src/sections/`.

#![allow(clippy::unwrap_used, reason = "test code")]

use soos_daemon::config::DaemonConfig;

/// Texts, each after a line `### <accepted | warned | refused>: <what it is>`.
const TEXTS: &str = include_str!("../../../settings/tests/parsers/daemon.txt");

/// DUI51: every value that the page offers is accepted without a warning, together with what the
/// page writes with it; one step outside, and what cannot stay on alone, is refused.
#[test]
fn test_dui51_the_service_answers_as_the_settings_page_says() {
    let mut texts = 0;
    for text in TEXTS.split("### ").skip(1) {
        let (title, lines) = text.split_once('\n').unwrap();
        let read = DaemonConfig::from_toml_str(lines);
        let answer = match &read {
            // The service writes both in the system journal when it starts.
            Ok(config) if config.warnings.is_empty() && !config.key_mode_timeout_too_short() => {
                "accepted"
            }
            Ok(_) => "warned",
            Err(_) => "refused",
        };
        assert!(
            title.starts_with(answer),
            "{title}: {answer} by the service: {read:?}"
        );
        texts += 1;
    }
    assert!(texts > 120, "{texts} texts");
}

/// DUI51: the defaults of the page are those of the service without a file.
#[test]
fn test_dui51_the_defaults_of_the_settings_page_are_those_of_the_service() {
    let (_, rest) = TEXTS.split_once("### accepted: every default\n").unwrap();
    let (defaults, _) = rest.split_once("### ").unwrap();
    let written = DaemonConfig::from_toml_str(defaults).unwrap();
    let without = DaemonConfig::from_toml_str("").unwrap();
    assert_eq!(format!("{written:#?}"), format!("{without:#?}"));
}
