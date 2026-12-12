//! Static contracts of `soos-remote sessions revoke-all` (GitHub #749, follow-up of #614,
//! review finding RWAN-01; spec `AI/architect_spec_remote_sessions_revoke.md`; ADR 2026-12-12
//! "Local Revocation of Every `soos-remote` Web Session"; matrix RSR6, RSR7):
//!
//! - the command is local only: a subcommand of the binary, never an HTTP route or a web-app
//!   call, and the service takes the request before every Funnel session validation and every
//!   keep-alive re-validation;
//! - the documentation, the ADR, the matrix rows and walkthrough 368 record the remedy.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{exists, production_part, read, strip_comments};

const MAIN_RS: &str = "crates/remote/src/main.rs";
const SERVER_RS: &str = "crates/remote/src/server.rs";
const ROUTES_RS: &str = "crates/remote/src/routes.rs";
const APP_JS: &str = "crates/remote/assets/app.js";
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const DECISIONS: &str = "AI/DECISIONS.md";
const MATRIX: &str = "AI/VERIFICATION_MATRIX.md";
const WALKTHROUGH: &str = "AI/walkthroughs/368_remote_sessions_revoke_all.md";
const ADR_TITLE: &str = "Local Revocation of Every `soos-remote` Web Session";
const COMMAND: &str = "soos-remote sessions revoke-all";

/// Production code (comments stripped, trailing test module removed) of `rel`.
fn code_of(rel: &str) -> String {
    assert!(exists(rel), "{rel} must exist");
    strip_comments(production_part(&read(rel)))
}

/// The body of the first function of `code` whose signature contains `signature` (up to the
/// first line that closes it at four spaces of indentation).
fn body_of<'a>(code: &'a str, signature: &str) -> &'a str {
    let start = code
        .find(signature)
        .unwrap_or_else(|| panic!("`{signature}` exists"));
    let rest = &code[start..];
    let end = rest.find("\n    }\n").expect("the function ends");
    &rest[..end]
}

/// The text of the `##` section of `doc` whose heading starts with `heading`.
fn section<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = doc
        .find(&format!("\n## {heading}"))
        .unwrap_or_else(|| panic!("section `## {heading}` exists"));
    let rest = &doc[start + 1..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |i| i + 3);
    &rest[..end]
}

/// RSR6: `sessions revoke-all` is a local subcommand that writes the request through
/// `request_revoke_all`; no route and no web-app call can revoke sessions; the service takes
/// the request in the Funnel session validation, the keep-alive re-validation and at start.
#[test]
fn test_rsr_revoke_all_is_local_only_and_checked_on_every_validation() {
    let main = code_of(MAIN_RS);
    assert!(
        main.contains("RevokeAll"),
        "main.rs has the revoke-all action"
    );
    assert!(
        main.contains("request_revoke_all("),
        "main.rs writes the request through request_revoke_all"
    );
    let routes = code_of(ROUTES_RS).to_ascii_lowercase();
    assert!(!routes.contains("revoke"), "no HTTP route revokes sessions");
    let app = read(APP_JS).to_ascii_lowercase();
    assert!(
        !app.contains("revoke-all") && !app.contains("revoke_all"),
        "the web app never calls a revocation"
    );
    let server = code_of(SERVER_RS);
    assert!(server.contains("take_revoke_request("));
    for signature in [
        "async fn validate_session(",
        "async fn session_still_valid(",
    ] {
        assert!(
            body_of(&server, signature).contains("take_owner_revocation("),
            "{signature} takes the revocation request first"
        );
    }
    assert!(
        server.matches("take_owner_revocation(").count() >= 4,
        "definition, two validations and the start"
    );
}

/// RSR7: the remedy is documented (incident-response levers and residual limitations), the ADR,
/// the matrix rows RSR1-RSR7 and walkthrough 368 exist.
#[test]
fn test_rsr_docs_record_the_revocation() {
    let doc = read(REMOTE_DOC);
    assert!(
        section(&doc, "2l.").contains(COMMAND),
        "section 2l lists the lever"
    );
    assert!(
        section(&doc, "8.").contains(COMMAND),
        "section 8 names the stolen-cookie remedy"
    );
    assert!(read(DECISIONS).contains(ADR_TITLE), "the ADR exists");
    let matrix = read(MATRIX);
    for row in 1..=7 {
        assert!(
            matrix.contains(&format!("| RSR{row} |")),
            "matrix row RSR{row} exists"
        );
    }
    assert!(exists(WALKTHROUGH), "walkthrough 368 exists");
    assert!(read(WALKTHROUGH).contains(COMMAND));
}
