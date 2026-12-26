//! GitHub #553 (GUI-08), part A: soos-gui never asks for the administrator password by itself. In
//! Polkit mode the enrolled profiles are listed through `pkexec soos-enroll list` only when the
//! person clicks "Show profiles" or "Refresh" (GitHub #920), neither in the constructor nor when
//! the page opens. Until a list is known, a Save in the guided enrollment asks for an explicit
//! confirmation, so the GitHub #547 replacement check is never skipped because the list was not
//! loaded.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions"
)]

use crate::common::sources::{sources, INTERFACE_THREAD};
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
    for _ in 0..100 {
        assert!(
            !gate.take_first_open(false),
            "the open page asks for nothing before a click"
        );
    }
    assert!(gate.take_first_open(true), "the click asks");
    for _ in 0..100 {
        assert!(
            !gate.take_first_open(true) && !gate.take_first_open(false),
            "one password question per click: nothing more is asked while it is open"
        );
    }

    // The person closed the question.
    gate.note_answered();
    assert!(!gate.is_listed(), "a closed question gives no list");
    for _ in 0..100 {
        assert!(
            !gate.take_first_open(false),
            "a question that was closed does not come back by itself"
        );
    }
    assert!(gate.take_first_open(true), "only the next click asks again");
    assert!(!gate.take_first_open(true), "and it asks once too");
}

#[test]
fn test_glp3_an_earlier_request_or_list_cancels_the_automatic_load() {
    let mut requested = ProfilesLoadGate::new();
    assert!(requested.take_first_open(true));
    assert!(
        !requested.take_first_open(true),
        "a load already requested is not repeated by a second click"
    );

    let mut listed = ProfilesLoadGate::new();
    listed.note_listed();
    assert!(listed.is_listed());
    for _ in 0..100 {
        assert!(
            !listed.take_first_open(false),
            "a list already known is not reloaded by itself"
        );
    }
    assert!(
        listed.take_first_open(true),
        "Refresh reads a known list again"
    );
    listed.note_answered();
    assert!(
        listed.is_listed() && !listed.take_first_open(false),
        "a refresh that was closed keeps the list and asks nothing more"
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
    let method = |name: &str| {
        let start = app
            .find(name)
            .unwrap_or_else(|| panic!("{name} is present"));
        let end = app[start..].find("\n    }\n").expect("the method ends");
        &app[start..start + end]
    };
    let refresh = method("    pub fn refresh_profiles(&mut self)");
    let gate = refresh.find("if self.profiles_load.take_first_open(true)");
    let ask = refresh.find("self.submit_privileged(PrivilegedAction::ListProfiles)");
    assert!(
        gate.is_some() && gate < ask,
        "the password question passes the gate first"
    );
    assert_eq!(
        app.matches("PrivilegedAction::ListProfiles").count(),
        1,
        "nothing else asks for the list"
    );
    let asked: usize = sources(&INTERFACE_THREAD)
        .iter()
        .map(|(_, text)| text.matches("PrivilegedAction::ListProfiles").count())
        .sum();
    assert_eq!(asked, 1, "no page either");
    assert!(
        method("    fn carry_out(&mut self")
            .contains("Ask::ListProfiles => self.refresh_profiles()"),
        "the list is read when the person asked for it"
    );
    assert_eq!(
        app.matches("refresh_profiles()").count(),
        1,
        "and at no other moment: not when the page opens, not in a frame, not at start-up"
    );
    assert_eq!(
        app.matches("Ask::ListProfiles").count(),
        method("    fn carry_out(&mut self")
            .matches("Ask::ListProfiles")
            .count(),
        "the app never makes that request itself"
    );
    assert!(
        method("    fn handle_task_outcomes(&mut self)")
            .contains("self.profiles_load.note_answered()"),
        "the end of the question is recorded, whatever the answer"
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
