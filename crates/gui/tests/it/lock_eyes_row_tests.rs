//! Candid review of PR A (GitHub #840, c6ea62cf, item 6): the lock-screen eyes row says when the
//! setting cannot apply. The eyes exist only on a quickshell lock screen, so the GUI looks for a
//! `quickshell` executable on `PATH` (a bounded directory scan, no program run); without one the
//! row keeps its switch reachable and shows a fixed note.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions and unwrap"
)]

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;

use soos_gui::lock_eyes_switch::quickshell_on_path;
use soos_gui::settings_state::{Acts, Says};
use soos_settings::{Fact, Value};

use crate::common::reading::reading;

fn exe(dir: &std::path::Path, name: &str, mode: u32) {
    let path = dir.join(name);
    fs::write(&path, b"#!/bin/sh\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn test_review6_quickshell_found_on_path() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    exe(b.path(), "quickshell", 0o755);
    let mut path = OsString::from(a.path());
    path.push(":");
    path.push(b.path());
    assert!(quickshell_on_path(Some(&path)));
}

#[test]
fn test_review6_quickshell_missing_or_not_executable() {
    let a = tempfile::tempdir().unwrap();
    assert!(!quickshell_on_path(None));
    assert!(!quickshell_on_path(Some(a.path().as_os_str())));
    exe(a.path(), "quickshell", 0o644);
    assert!(
        !quickshell_on_path(Some(a.path().as_os_str())),
        "not executable"
    );
    fs::remove_file(a.path().join("quickshell")).unwrap();
    fs::create_dir(a.path().join("quickshell")).unwrap();
    assert!(
        !quickshell_on_path(Some(a.path().as_os_str())),
        "a directory"
    );
    // A relative entry is ignored (it would depend on the GUI's working directory).
    let b = tempfile::tempdir().unwrap();
    exe(b.path(), "quickshell", 0o755);
    assert!(!quickshell_on_path(Some(std::ffi::OsStr::new(
        "relative/bin"
    ))));
    assert!(!quickshell_on_path(Some(std::ffi::OsStr::new(""))));
}

/// The row of the page Settings (GitHub #920): without quickshell the switch still turns the eyes
/// on and off, and eyes that are on say why they do not show.
#[test]
fn test_review6_note_is_fixed_text() {
    let note = "quickshell was not found. The eyes show only on a quickshell lock screen.";
    assert!(note.is_ascii() && !note.contains('/'));
    let row = soos_settings::entry("lock-eyes.enabled").unwrap();
    assert!(row.sentence.contains("Only on a quickshell lock screen."));
    let mut pc = reading("", "");
    for (found, on, says) in [
        (false, true, Says::Note(note.to_owned())),
        (false, false, Says::Nothing),
        (true, true, Says::Nothing),
    ] {
        pc.known.facts.insert(Fact::Quickshell, found);
        pc.known.values.insert(row.name, Value::Switch(on));
        let shown = pc.row(row);
        assert_eq!(shown.says, says, "found {found}, on {on}");
        assert_eq!(shown.acts, Acts::Switch { on, open: true });
    }
}
