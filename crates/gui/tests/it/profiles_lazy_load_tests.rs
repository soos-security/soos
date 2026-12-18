//! GitHub #553 (GUI-08), part A: soos-gui never asks for the administrator password at
//! start-up. In Polkit mode the enrolled profiles are listed through `pkexec soos-enroll list`
//! the first time the Profiles tab is opened, not in the constructor. Until a list is known,
//! a Save in the guided enrollment asks for an explicit confirmation, so the GitHub #547
//! replacement check is never skipped because the list was not loaded.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use soos_gui::profiles_load::{save_needs_confirmation, ProfilesLoadGate};

/// Text of `SoosApp::new`, from its signature to the next method.
fn constructor_body() -> &'static str {
    let app = include_str!("../../src/app.rs");
    let start = app
        .find("    pub fn new(\n        cc: &eframe::CreationContext<'_>,")
        .expect("SoosApp::new present");
    let rest = &app[start..];
    let end = rest
        .find("    pub fn configure_motion(")
        .expect("configure_motion follows the constructor");
    &rest[..end]
}

#[test]
fn test_glp1_gate_requests_nothing_before_the_profiles_tab_opens() {
    let mut gate = ProfilesLoadGate::new();
    for _ in 0..100 {
        assert!(
            !gate.take_first_open(false),
            "no load while another tab is shown"
        );
    }
    assert!(!gate.is_listed(), "nothing is listed at start-up");
}

#[test]
fn test_glp2_gate_loads_exactly_once_on_the_first_open() {
    let mut gate = ProfilesLoadGate::new();
    assert!(
        gate.take_first_open(true),
        "first open of the Profiles tab loads"
    );
    for _ in 0..100 {
        assert!(
            !gate.take_first_open(true),
            "later frames on the tab never re-submit (a dismissed prompt is not repeated)"
        );
    }
    assert!(!gate.take_first_open(false));
    assert!(
        !gate.take_first_open(true),
        "re-opening the tab does not reload"
    );
}

#[test]
fn test_glp3_an_earlier_request_or_list_cancels_the_automatic_load() {
    let mut requested = ProfilesLoadGate::new();
    requested.note_requested();
    assert!(
        !requested.take_first_open(true),
        "a load already requested (Refresh, enrollment) is not repeated on the first open"
    );

    let mut listed = ProfilesLoadGate::new();
    listed.note_listed();
    assert!(listed.is_listed());
    assert!(
        !listed.take_first_open(true),
        "a list already known (local store) is not reloaded"
    );
}

#[test]
fn test_glp4_save_without_a_known_list_needs_a_confirmation() {
    // Unknown list: the first Save always warns, the second (armed for that UID) proceeds.
    assert!(save_needs_confirmation(1001, None, None));
    assert!(save_needs_confirmation(1001, None, Some(1002)));
    assert!(!save_needs_confirmation(1001, None, Some(1001)));
    // Known list: exactly the GitHub #547 rule.
    let enrolled = [1001_u32, 1003];
    assert!(save_needs_confirmation(1001, Some(&enrolled), None));
    assert!(!save_needs_confirmation(1001, Some(&enrolled), Some(1001)));
    assert!(!save_needs_confirmation(1002, Some(&enrolled), None));
}

#[test]
fn test_glp5_constructor_submits_no_privileged_action() {
    let body = constructor_body();
    for forbidden in [
        "refresh_profiles(",
        "ListProfiles",
        "submit_task(",
        "submit_privileged(",
        "PrivilegedAction::",
    ] {
        assert!(
            !body.contains(forbidden),
            "SoosApp::new must not submit a privileged action at start-up: found `{forbidden}`"
        );
    }
}

#[test]
fn test_glp6_app_wires_the_gate_and_the_unknown_list_confirmation() {
    let app = include_str!("../../src/app.rs");
    assert!(
        app.contains("let profiles_shown = self.current_tab == AppTab::Profiles;")
            && app.contains("self.profiles_load.take_first_open(profiles_shown)"),
        "the first open of the Profiles tab triggers the load"
    );
    assert!(
        app.contains("self.profiles_load.note_requested()"),
        "refresh_profiles records the request"
    );
    assert!(
        app.contains("self.profiles_load.note_listed()"),
        "a received list is recorded"
    );
    assert!(
        app.contains("save_needs_confirmation("),
        "the Save path treats an unknown list as possibly enrolled"
    );
    assert!(
        !app.contains("replacement_needs_confirmation(target.uid, &enrolled"),
        "the Save path no longer reads an empty unknown list as 'not enrolled'"
    );
}
