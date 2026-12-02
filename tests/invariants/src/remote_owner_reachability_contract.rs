//! Static contracts of security review batch 5 (GitHub #482; ADR 2026-11-20 "Owner
//! Reachability of `soos-remote` Under Load"; spec
//! `AI/architect_spec_remote_owner_reachability.md`; matrix ROR11–ROR13):
//!
//! - ROR11 (#615 `RWEB-01`): when the event stream is closed for good (a `503` or `403`
//!   answer), the web app falls back to polling the status every `STATUS_POLL_MS`;
//! - ROR12 (#641 `XDOS-02`): the `too_many_sessions` texts of the web app and the Android app
//!   tell the owner to wait, never to "sign out elsewhere";
//! - ROR13: documentation, ADR and walkthrough.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{exists, read};

const APP_JS: &str = "crates/remote/assets/app.js";
const SOOS_APP: &str = "android/app/src/main/java/org/soos/remote/ui/SoosApp.kt";
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const DECISIONS: &str = "AI/DECISIONS.md";
const WALKTHROUGH: &str = "AI/walkthroughs/261_remote_owner_reachability.md";

/// The brace-balanced body following the first `signature` in `code`.
fn body_of(code: &str, signature: &str) -> String {
    let at = code
        .find(signature)
        .unwrap_or_else(|| panic!("{signature} not found"));
    let open = at + code[at..].find('{').expect("a body");
    let mut depth = 0usize;
    for (i, c) in code[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return code[open + 1..open + i].to_string();
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced body of {signature}");
}

/// The line of `code` that contains `needle`.
fn line_with<'a>(code: &'a str, needle: &str) -> &'a str {
    code.lines()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("no line with {needle}"))
}

/// ROR11 (#615): `source.onerror` arms the `STATUS_POLL_MS` poll once the stream is closed
/// for good (`EventSource.CLOSED`), only when no poll runs yet; `closeStream` still stops it.
#[test]
fn test_ror11_closed_event_stream_falls_back_to_polling() {
    let js = read(APP_JS);
    let onerror = body_of(&js, "source.onerror = function");
    for needle in [
        "EventSource.CLOSED",
        "statusPoll === null",
        "statusPoll = setInterval(",
        "fetchStatus(true)",
        "STATUS_POLL_MS",
    ] {
        assert!(
            onerror.contains(needle),
            "source.onerror needs {needle}: {onerror}"
        );
    }
    let close = body_of(&js, "function closeStream");
    assert!(close.contains("clearInterval(statusPoll)") && close.contains("statusPoll = null"));
}

/// ROR12 (#641): the session-table refusal tells the owner to wait, in both apps.
#[test]
fn test_ror12_too_many_sessions_texts_say_to_wait() {
    let js = read(APP_JS);
    let line = line_with(&js, "too_many_sessions:");
    assert!(!line.contains("sign out elsewhere"), "{line}");
    assert!(line.contains("wait a minute"), "{line}");
    let kotlin = read(SOOS_APP);
    let refusal = body_of(&kotlin, "private fun refusalText(");
    let case = line_with(&refusal, "\"too_many_sessions\" ->");
    assert!(case.contains("Wait a minute"), "{case}");
}

/// ROR13: the companion documentation, the ADR and walkthrough 261 record the batch.
#[test]
fn test_ror13_documentation_adr_and_walkthrough() {
    let doc = read(REMOTE_DOC);
    for needle in [
        "MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT",
        "WEB_SESSION_EVICT_IDLE_MS",
        "MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES",
        "`Sec-Fetch-Site`",
        "`Sec-Fetch-Dest`",
        "MAX_FUNNEL_SSE_STREAMS",
    ] {
        assert!(doc.contains(needle), "{REMOTE_DOC} needs {needle}");
    }
    assert!(!doc.contains("sign out elsewhere first"));
    let decisions = read(DECISIONS);
    assert!(decisions.contains("[2026-11-20] Owner Reachability of `soos-remote` Under Load"));
    assert!(exists(WALKTHROUGH), "{WALKTHROUGH} must exist");
    let walkthrough = read(WALKTHROUGH);
    for issue in ["#482", "#600", "#614", "#615", "#641"] {
        assert!(walkthrough.contains(issue), "walkthrough names {issue}");
    }
}
