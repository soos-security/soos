//! Static contracts of security review batch 13 (GitHub #490; ADR 2026-12-02 "Journal
//! Follower Scope, Lag Status, Bounded Clock Comparisons and Canonical Lock-Screen Paths in
//! `soos-remote`"; spec `AI/architect_spec_remote_journal_alerts.md`; matrix RJA11):
//!
//! - the production journal source spawns the scoped follower argv (#588), never the bare
//!   `follow_args`;
//! - the companion documentation and the setup hint say that nothing is monitored or pushed
//!   while the owner is logged out without linger (#587), and the page names the catching-up
//!   state;
//! - the ADR and walkthrough 267 record the batch.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{exists, read};

const JOURNAL_RS: &str = "crates/remote/src/journal.rs";
const APP_JS: &str = "crates/remote/assets/app.js";
const SETUP_SH: &str = "scripts/setup.sh";
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const DECISIONS: &str = "AI/DECISIONS.md";
const WALKTHROUGH: &str = "AI/walkthroughs/267_remote_journal_alerts.md";

/// RJA11 (#588): the production source spawns `scoped_follow_args` with the process uid.
#[test]
fn test_rja11_production_follower_uses_the_scoped_argv() {
    let code = read(JOURNAL_RS);
    let at = code
        .find("impl JournalSource for JournalctlSource")
        .expect("production source");
    let body = &code[at..];
    let follow = &body[body.find("fn follow(").expect("follow")..];
    let end = follow.find("\n    }\n").expect("end of follow");
    let follow = &follow[..end];
    assert!(
        follow.contains("scoped_follow_args(&start, ") && follow.contains("getuid()"),
        "{follow}"
    );
    assert!(
        !follow.contains("spawn_journalctl(follow_args("),
        "{follow}"
    );
}

/// RJA11 (#587, #588): documentation, setup hint and page text.
///
/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12): the state
/// `starting` still has a sentence of its own. Before: "Password alerts catching up with the system
/// journal". Now: "The PC is still reading its journal".
#[test]
fn test_rja11_documentation_setup_hint_and_page_text() {
    let doc = read(REMOTE_DOC);
    for needle in [
        "_UID=0 + SYSLOG_FACILITY=10 _UID=<your uid> + SYSLOG_FACILITY=10 _EXE=/usr/bin/su",
        "nothing is monitored or pushed while you are logged out",
        "catching up with the system journal",
    ] {
        assert!(doc.contains(needle), "{REMOTE_DOC} needs {needle}");
    }
    assert!(
        !doc.contains("comes back at the next login; nothing else changes"),
        "the logged-out gap is stated"
    );
    let setup = read(SETUP_SH);
    assert!(
        setup.contains("without it nothing is monitored or pushed while you are logged out"),
        "{SETUP_SH} linger hint"
    );
    let js = read(APP_JS);
    assert!(js.contains(
        "return [\"The PC is still reading its journal\", \"The attempts come when it is done\"];"
    ));
    assert!(!js.contains("\"Password alerts starting\""));
}

/// RJA11: the ADR and walkthrough 267 record the batch.
#[test]
fn test_rja11_adr_and_walkthrough() {
    let decisions = read(DECISIONS);
    assert!(decisions.contains(
        "Journal Follower Scope, Lag Status, Bounded Clock Comparisons and Canonical Lock-Screen Paths in `soos-remote`"
    ));
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH} must exist");
    let walkthrough = read(WALKTHROUGH);
    for issue in ["#490", "#564", "#587", "#588", "#589", "#590"] {
        assert!(walkthrough.contains(issue), "walkthrough names {issue}");
    }
}
