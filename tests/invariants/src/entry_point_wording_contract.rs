//! Wording sweep of the two user-facing entry points (GitHub #832 PR 4, ADR 2026-12-18 "Two
//! User-Facing Entry Points: `soos` and `soos-cli`", PR 4 amendment; matrix EPW1–EPW3).
//!
//! The user-facing entry texts name the desktop app by its command `soos` and the terminal
//! entry point `soos-cli`, and no longer tell anyone to run `soos-gui`, which stays only as a
//! deprecated alias. The scope is deliberately narrow so that it stays robust: the messages of
//! `scripts/setup.sh` (every line that is not a full-line comment) and the Quick Start section of
//! `README.md`. Package, crate, thread and audit names are out of scope.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

const SETUP: &str = "scripts/setup.sh";
const README: &str = "README.md";
const DECISIONS: &str = "AI/DECISIONS.md";
const ADR_TITLE: &str = "Two User-Facing Entry Points: `soos` and `soos-cli`";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Whitespace collapsed to single spaces.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The body of the shell function `name` (from `name() {` to the first line that is `}`).
fn shell_function<'a>(script: &'a str, name: &str) -> &'a str {
    let start = script
        .find(&format!("\n{name}() {{\n"))
        .unwrap_or_else(|| panic!("{SETUP} defines {name}()"));
    let rest = &script[start + 1..];
    let end = rest.find("\n}\n").expect("end of the function");
    &rest[..end]
}

/// Whether a line of `setup.sh` names the deprecated alias as a program to run or as the app,
/// rather than checking the alias link itself (`${PREFIX}/bin/soos-gui`).
fn names_alias_as_app(line: &str) -> bool {
    let trimmed = line.trim_start();
    !trimmed.starts_with('#') && line.contains("soos-gui") && !line.contains("/bin/soos-gui")
}

/// EPW1: no message of `setup.sh` names the app `soos-gui`; the only remaining code mention is
/// the alias link check; the closing summary names `soos` and `soos-cli`.
#[test]
fn test_epw1_setup_messages_name_soos_and_soos_cli() {
    let setup = read(SETUP);
    let offending: Vec<&str> = setup.lines().filter(|l| names_alias_as_app(l)).collect();
    assert!(
        offending.is_empty(),
        "{SETUP} must name the desktop app `soos` (or the soos desktop app), not `soos-gui`: {offending:#?}"
    );
    assert!(
        setup.lines().any(|l| l.contains("/bin/soos-gui")),
        "the premise: {SETUP} still checks the alias link"
    );
    let summary = shell_function(&setup, "print_summary");
    let uses: Vec<&str> = summary
        .lines()
        .filter(|l| l.contains("info ") && l.contains("Use: soos,"))
        .collect();
    assert_eq!(uses.len(), 1, "one `Use:` line in print_summary: {uses:?}");
    for needle in [
        "the desktop app",
        "soos-cli",
        "soos-cli admin",
        "soos-cli enroll",
    ] {
        assert!(
            uses[0].contains(needle),
            "the setup summary names `{needle}`: {}",
            uses[0]
        );
    }
    assert!(!uses[0].contains("soos-gui"), "{}", uses[0]);
}

/// EPW2: the README Quick Start runs the app as `soos`, gives the `soos-cli` form of the
/// commands, and mentions `soos-gui` only as the deprecated alias.
#[test]
fn test_epw2_readme_quick_start_names_soos_and_soos_cli() {
    let readme = read(README);
    let start = readme
        .find("\n## Quick Start")
        .expect("README.md has a Quick Start section");
    let rest = &readme[start + 1..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |e| e + 3);
    let section = collapse(&rest[..end]);
    for needle in [
        "run `soos`",
        "`soos-cli admin ...`",
        "`soos-cli enroll ...`",
    ] {
        assert!(
            section.contains(needle),
            "the README Quick Start names `{needle}`"
        );
    }
    for sentence in section.split(". ").filter(|s| s.contains("soos-gui")) {
        assert!(
            sentence.contains("deprecated alias"),
            "the README Quick Start mentions `soos-gui` only as the deprecated alias: {sentence}"
        );
    }
    for forbidden in [
        "run `soos-gui`",
        "run soos-gui",
        "start `soos-gui`",
        "launch `soos-gui`",
    ] {
        assert!(
            !section.contains(forbidden),
            "the README Quick Start must not say `{forbidden}`"
        );
    }
}

/// EPW3: the ADR amendment records the sweep, its scope and that the #832 code is complete.
#[test]
fn test_epw3_adr_amendment() {
    let decisions = read(DECISIONS);
    let adr = decisions
        .lines()
        .find(|l| l.contains("PR 4 of ADR 2026-12-18") && l.contains(ADR_TITLE))
        .unwrap_or_else(|| panic!("{DECISIONS}: the PR 4 amendment of `{ADR_TITLE}`"));
    for needle in [
        "#832",
        "the soos desktop app",
        "deprecated alias",
        "EPW1",
        "AEP10",
        "SCL15",
        "SCF9",
        "walkthrough 446",
    ] {
        assert!(adr.contains(needle), "the PR 4 amendment mentions {needle}");
    }
}

/// The EPW1 detector on synthetic input.
#[test]
fn test_epw_detector() {
    assert!(names_alias_as_app(
        "    info \"  Turning Funnel off in soos-gui makes\""
    ));
    assert!(!names_alias_as_app(
        "    [[ -L \"${PREFIX}/bin/soos-gui\" ]] || return 1"
    ));
    assert!(!names_alias_as_app(
        "    # A unit the owner disabled later (soos-gui companion switch)"
    ));
    assert!(!names_alias_as_app(
        "    info \"  Turning Funnel off in the soos desktop app makes\""
    ));
}
