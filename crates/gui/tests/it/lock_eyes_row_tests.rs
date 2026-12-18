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

use soos_gui::lock_eyes_switch::{quickshell_on_path, NO_QUICKSHELL_NOTE};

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

#[test]
fn test_review6_note_is_fixed_text() {
    assert_eq!(
        NO_QUICKSHELL_NOTE,
        "quickshell was not found: the eyes only show on a quickshell lock screen."
    );
    assert!(NO_QUICKSHELL_NOTE.is_ascii() && !NO_QUICKSHELL_NOTE.contains('/'));
}
