//! Rate limit shared by the proximity tap unlock and the remote unlock (GitHub #684, owner
//! decision of 2026-12-23, option A; ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From
//! the Paired Phone" item (16); spec `AI/architect_spec_tap_unlock_shared_rate_limit.md`; matrix
//! PTS11–PTS12).
//!
//! - the daemon answers `RequestKind::RemoteUnlockGate` before any pipeline step, key mode
//!   first, then the shared board, which exists only with `[proximity] tap_unlock`;
//! - the permit kind `RemoteUnlockPermit` carries the same limit when the board exists;
//! - the tap driver verifies under the board's lock, ends the unlock in flight after its one
//!   `UnlockSession`, and reads one monotonic clock;
//! - the companion asks with the new kind from the one permit check of `unlock_flow`, falls back
//!   to `RemoteUnlockPermit` only on a connection closed before a reply, and answers
//!   both refusals with the existing `429 rate_limited`;
//! - the documents, the ADR, the matrix and the walkthrough describe it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

const ADR_TITLE: &str = "Proximity Tap Unlock: Signed Challenge From the Paired Phone";
const DOC: &str = "Docs/PROXIMITY_TAP_UNLOCK.md";
const SPEC: &str = "AI/architect_spec_tap_unlock_shared_rate_limit.md";
const WALKTHROUGH: &str = "AI/walkthroughs/471_tap_unlock_shared_rate_limit.md";
const DISPATCHER: &str = "crates/daemon/src/dispatcher.rs";
const DRIVER: &str = "crates/daemon/src/proximity/tap_unlock.rs";
const BOARD: &str = "crates/daemon/src/proximity/unlock_arbiter.rs";
const ARBITER: &str = "crates/proximity/src/arbiter.rs";
const PERMIT: &str = "crates/remote/src/unlock_permit.rs";
const SERVER: &str = "crates/remote/src/server.rs";

fn workspace_root() -> PathBuf {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set");
    Path::new(&manifest_dir)
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn code(rel: &str) -> String {
    read(rel)
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The body of the item that starts at `header`, up to its closing brace at `indent`.
fn body<'a>(text: &'a str, header: &str, indent: &str) -> &'a str {
    let start = text
        .find(header)
        .unwrap_or_else(|| panic!("`{header}` not found"));
    let rest = &text[start..];
    let end = rest
        .find(&format!("\n{indent}}}\n"))
        .unwrap_or_else(|| panic!("end of `{header}`"));
    &rest[..end]
}

fn at(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("`{needle}` not found"))
}

/// PTS11: static shape of the daemon and the companion.
#[test]
fn test_pts11_static_shape() {
    // Dispatcher: one step for the kind, after the permit step, before the notice step, the
    // local-session policy, the preview and the Auth pipeline.
    let dispatcher = code(DISPATCHER);
    let step = at(
        &dispatcher,
        "if req.kind == RequestKind::RemoteUnlockGate {",
    );
    assert!(
        at(
            &dispatcher,
            "if req.kind == RequestKind::RemoteUnlockPermit {"
        ) < step
    );
    assert!(step < at(&dispatcher, "if req.kind == RequestKind::TapUnlockNotice {"));
    assert!(step < at(&dispatcher, ".authorize_auth(&cred_struct, req.uid_hint)"));
    assert!(step < at(&dispatcher, "if req.kind == RequestKind::PreviewFrame {"));
    assert_eq!(
        dispatcher.matches("RequestKind::RemoteUnlockGate").count(),
        1
    );
    let handler = body(&dispatcher, "fn handle_remote_unlock_gate(", "    ");
    let key = at(handler, "if !self.key_mode.allows_remote_unlock() {");
    let limit = at(handler, ".shared_unlock_limit(peer_uid, uid_hint)");
    assert!(key < limit, "{handler}");
    // The permit kind carries the same limit, after its key mode decision (HWK45 unchanged).
    let permit = body(&dispatcher, "fn handle_remote_unlock_permit(", "    ");
    assert!(
        at(permit, "if self.key_mode.allows_remote_unlock() {")
            < at(permit, ".shared_unlock_limit(peer_uid, uid_hint)"),
        "{permit}"
    );
    let helper = body(&dispatcher, "fn shared_unlock_limit(", "    ");
    let board = at(helper, "let board = self.unlock_arbiter.as_ref()?;");
    let clock = at(helper, "self.now_nanos()");
    let gate = at(helper, "board.remote_permit(uid_hint, now_ms)");
    assert!(board < clock && clock < gate, "{helper}");
    for answer in [
        "Some(RemoteGate::Open) => return None,",
        "Some(RemoteGate::RateLimited) => (Verdict::Deny, ReasonClass::RateLimited),",
        "Some(RemoteGate::LockedOut) => (Verdict::Unavailable, ReasonClass::RateLimited),",
        "None => (Verdict::Unavailable, ReasonClass::InternalError),",
    ] {
        assert!(flat(helper).contains(answer), "{answer}");
    }
    for text in [handler, helper] {
        for forbidden in ["info!(", "warn!(", "error!("] {
            assert!(!text.contains(forbidden), "debug only: {forbidden}");
        }
    }

    // Board and pure arbiter: no await, no logging, std only.
    let board_src = code(BOARD);
    for forbidden in [
        ".await", "tokio", "info!(", "warn!(", "debug!(", "unwrap()", "expect(",
    ] {
        assert!(!board_src.contains(forbidden), "{BOARD}: `{forbidden}`");
    }
    let arbiter = code(ARBITER);
    assert!(arbiter.contains("pub const MAX_ARBITER_UIDS: usize = 16;"));
    assert!(arbiter.contains("pub const MAX_TAP_UNLOCK_IN_FLIGHT_MS: u64 = 15_000;"));
    for forbidden in ["std::time", "std::sync", "std::fs", "unwrap()", "expect("] {
        assert!(!arbiter.contains(forbidden), "{ARBITER}: `{forbidden}`");
    }

    // Driver: with a board, the answer is verified by the arbiter under the board's lock; the
    // unlock in flight ends after the one UnlockSession call; one monotonic clock shared with
    // the dispatcher.
    let driver = code(DRIVER);
    let shared = at(&driver, ".with_arbiter(|arbiter| {");
    let verify = at(&driver, "arbiter.verify_tap(");
    let unlock = at(
        &driver,
        "self.unlock(&session, grant.device(), now_unix_ms).await",
    );
    let end = at(&driver, "board.end_tap_unlock(session.uid,");
    assert!(shared < verify && verify < unlock && unlock < end);
    assert!(
        driver.contains(".unwrap_or(Err(TapRefusal::RateLimited))"),
        "poisoned: refused"
    );
    let run = body(&driver, "pub async fn run(", "    ");
    assert!(run.contains("current_monotonic_nanos()"), "{run}");
    assert!(!run.contains("start.elapsed()"), "{run}");
    let pure = code(ARBITER);
    let verify_tap = body(&pure, "pub fn verify_tap(", "    ");
    let feed = at(verify_tap, "tap.note_external_attempt(at);");
    let check = at(
        verify_tap,
        "tap.verify(answer, context, now_unix_ms, now_mono_ms, verifier)",
    );
    let mirror = at(
        verify_tap,
        "self.note_tap(uid, tap.last_attempt_at(), tap.locked_until());",
    );
    assert!(feed < check && check < mirror, "{verify_tap}");

    // main.rs: the board exists only with tap unlock on, and both sides share it.
    let main = code("crates/daemon/src/main.rs");
    assert!(main.contains("proximity_settings.tap_unlock.then(UnlockArbiterBoard::new)"));
    assert!(main.contains(".with_unlock_arbiter(board.clone())"));
    assert!(main.contains("dispatcher_builder.with_unlock_arbiter("));

    // Companion: the new kind from the permit client, fallback only on a closed connection
    // before a served answer, the binary opts in, both refusals answer 429 rate_limited.
    let permit_src = code(PERMIT);
    assert!(permit_src.contains(".send(RequestKind::RemoteUnlockGate)"));
    assert!(permit_src.contains("Err(ExchangeError::Closed) => self.exchange().await,"));
    assert!(permit_src.contains("Err(ExchangeError::Io) => Err(UnlockPermitError::Io),"));
    let remote_main = code("crates/remote/src/main.rs");
    assert!(remote_main.contains(".with_tap_gate()"));
    let server = code(SERVER);
    let flow = body(&server, "async fn unlock_flow<", "");
    let check = at(flow, "match permit.check().await {");
    let unlock = at(flow, ".unlock_session(");
    let arms = &flow[check..unlock];
    for arm in [
        "Ok(UnlockPermit::RateLimited) => {",
        "Ok(UnlockPermit::LockedOut) => {",
    ] {
        let start = at(arms, arm);
        let rest = &arms[start..];
        let end = rest.find("\n                }").expect("end of the arm");
        assert!(
            rest[..end].contains("return Response::json(429, \"rate_limited\");"),
            "{arm}"
        );
        assert!(
            !rest[..end].contains("fail_unlock"),
            "never a caller failure"
        );
        assert!(
            !rest[..end].contains("*gate ="),
            "never the companion's own interval"
        );
    }
}

/// PTS12: docs, ADR, matrix, spec and walkthrough.
#[test]
fn test_pts12_docs_adr_matrix_walkthrough() {
    let doc = flat(&read(DOC));
    for needle in [
        "### Rate limit",
        "`RequestKind::RemoteUnlockGate`",
        "option A",
        "never count against the tap path",
        "`429 rate_limited`",
        "older daemon",
        "`tap_unlock = false`",
    ] {
        assert!(doc.contains(needle), "{DOC} must cover `{needle}`");
    }
    let not_built = &doc[doc.find("## 6. Not built yet").expect("section 6")..];
    let section6 = &not_built[..not_built.find("## 7.").unwrap_or(not_built.len())];
    assert!(
        !section6.contains("**A rate limit shared with the remote unlock**"),
        "section 6 no longer lists the shared rate limit as missing"
    );

    let ipc = read("Docs/IPC_PROTOCOL.md");
    assert!(ipc.contains("| `RequestKind::RemoteUnlockGate` | 8 |"));
    assert!(read("Docs/DAEMON.md").contains("| `RequestKind::RemoteUnlockGate` (GitHub #684"));
    assert!(flat(&read("Docs/REMOTE_COMPANION.md")).contains("`RequestKind::RemoteUnlockGate`"));
    assert!(read("Docs/PROXIMITY_CRATE.md").contains("| `arbiter` | `UnlockArbiter`"));

    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the tap unlock ADR");
    let item = adr
        .split("(16) **Amendment 2026-12-23: the rate limit shared with the remote unlock")
        .nth(1)
        .map(flat)
        .expect("item (16) of the tap unlock ADR");
    for needle in [
        "option A",
        "`RequestKind::RemoteUnlockGate`",
        "(11)(e)",
        "never count against the tap path",
        "`tap_unlock = false`",
        "Residuals",
    ] {
        assert!(item.contains(needle), "ADR item (16) must cover `{needle}`");
    }

    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=12 {
        assert_eq!(
            matrix.matches(&format!("| PTS{row} |")).count(),
            1,
            "AI/VERIFICATION_MATRIX.md has row PTS{row} once"
        );
    }
    assert!(workspace_root().join(SPEC).is_file());
    assert!(workspace_root().join(WALKTHROUGH).is_file());
}
