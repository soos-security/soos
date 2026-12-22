//! Activity notice of a proximity tap unlock (GitHub #684; ADR 2026-12-19 "Proximity Tap Unlock:
//! Signed Challenge From the Paired Phone" item (15); spec
//! `AI/architect_spec_tap_unlock_activity_notice.md`; matrix PTN12–PTN14).
//!
//! - the daemon answers `RequestKind::TapUnlockNotice` from one record, read-only, only behind
//!   `[proximity] tap_unlock`, and writes that record only after its `UnlockSession` call;
//! - the companion polls it from one module without logind access, only with active Web Push;
//! - the new code sits where the existing closed lists allow it (SPL20, RMC-S4, PXY14 unchanged)
//!   and its types carry a count, a time and a short phone fingerprint, nothing else;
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
const NOTICES_ADR_TITLE: &str =
    "Passkey-Set Notices, Funnel Unlock Notices and Attributed Audit Lines";
const DOC: &str = "Docs/PROXIMITY_TAP_UNLOCK.md";
const SPEC: &str = "AI/architect_spec_tap_unlock_activity_notice.md";
const WALKTHROUGH: &str = "AI/walkthroughs/470_tap_unlock_activity_notice.md";
const DISPATCHER: &str = "crates/daemon/src/dispatcher.rs";
const DRIVER: &str = "crates/daemon/src/proximity/tap_unlock.rs";
const DESK: &str = "crates/daemon/src/proximity/tap_notice.rs";
const LEDGER: &str = "crates/proximity/src/notice.rs";
const CORE: &str = "crates/push-core/src/tap_notice.rs";
const COMPANION: &str = "crates/remote/src/tap_notice.rs";
const TYPES: &str = "crates/protocol/src/types.rs";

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

/// `text` with every run of whitespace (line breaks included) collapsed to one space, so a
/// needle matches a sentence wherever the document wraps it.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` without `//` comment lines.
fn without_comment_lines(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Source of `rel` without `//` comment lines.
fn code(rel: &str) -> String {
    without_comment_lines(&read(rel))
}

/// `files` as `(repo-relative path, comment-free code)`.
fn comment_free(files: Vec<(String, String)>) -> Vec<(String, String)> {
    assert!(!files.is_empty(), "the scan found Rust files");
    files
        .into_iter()
        .map(|(rel, content)| (rel, without_comment_lines(&content)))
        .collect()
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

/// The names of the `pub` fields of `pub struct <name>`.
fn struct_fields(text: &str, name: &str) -> Vec<String> {
    body(text, &format!("pub struct {name} {{"), "")
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("pub ") && l.contains(':'))
        .map(|l| {
            l.trim_start_matches("pub ")
                .split(':')
                .next()
                .unwrap()
                .trim()
                .to_string()
        })
        .collect()
}

/// The integer value of `pub const NAME: <ty> = <value>;` in `text`.
fn const_value(text: &str, name: &str) -> u64 {
    let start = text
        .find(&format!("pub const {name}: "))
        .unwrap_or_else(|| panic!("{name} is declared"));
    text[start..]
        .split('=')
        .nth(1)
        .and_then(|v| v.split(';').next())
        .expect("a value")
        .trim()
        .replace('_', "")
        .parse()
        .expect("an integer")
}

const LOG_MACROS: [&str; 8] = [
    "info!(",
    "warn!(",
    "error!(",
    "debug!(",
    "trace!(",
    "println!(",
    "eprintln!(",
    "dbg!(",
];

/// PTN12: the daemon answers the kind read-only, before the pipeline, only behind a desk that
/// exists with tap unlock on, and writes the record at one place, after the unlock call.
#[test]
fn test_ptn12_daemon_static_shape() {
    let dispatcher = code(DISPATCHER);
    let step = dispatcher
        .find("if req.kind == RequestKind::TapUnlockNotice {")
        .expect("the dispatcher answers the notice kind");
    let permit = dispatcher
        .find("if req.kind == RequestKind::RemoteUnlockPermit {")
        .expect("permit step");
    let preview = dispatcher
        .find("if req.kind == RequestKind::PreviewFrame {")
        .expect("preview step");
    let session_policy = dispatcher
        .find(".authorize_auth(&cred_struct, req.uid_hint)")
        .expect("local-session policy step");
    assert!(permit < step, "next to the permit step");
    assert!(
        step < session_policy && step < preview,
        "before the local-session policy, the preview and the Auth pipeline"
    );
    assert_eq!(
        dispatcher.matches("RequestKind::TapUnlockNotice").count(),
        1,
        "one step names the kind"
    );

    let handler = body(&dispatcher, "async fn handle_tap_unlock_notice(", "    ");
    assert!(
        handler.contains("let Some(desk) = self.tap_notice.as_ref() else {"),
        "{handler}"
    );
    assert!(
        handler.contains("return refusal(Verdict::Deny, ReasonClass::PolicyRefused);"),
        "off answers the fixed refusal"
    );
    assert!(handler.contains("desk.read(peer_uid, uid_hint, now_ns)"));
    let refused = handler.find("return refusal(Verdict::Deny").unwrap();
    let read_at = handler.find("desk.read(").unwrap();
    assert!(refused < read_at, "the refusal precedes any read");
    for forbidden in [
        "Verdict::Allow",
        "unlock_session",
        "UnlockSession",
        ".record(",
        "info!(",
        "warn!(",
        "error!(",
        "spawn",
        "session_validator",
    ] {
        assert!(!handler.contains(forbidden), "handler: `{forbidden}`");
    }
    assert_eq!(
        dispatcher.matches("tap_notice: None,").count(),
        2,
        "both constructors build no desk"
    );
    assert_eq!(
        dispatcher.matches("self.tap_notice = Some(").count(),
        1,
        "only with_tap_notice_board builds one"
    );

    // The desk reads; only the board writes, and the driver is its only caller.
    let desk = code(DESK);
    let reader = body(&desk, "pub async fn read(", "    ");
    assert!(reader.contains(".check_and_record(peer_uid, now_ns)"));
    assert!(reader.contains("self.board.view(uid_hint)"));
    assert!(!reader.contains(".record(uid"), "the desk never writes");
    let driver = code(DRIVER);
    let records: Vec<usize> = driver
        .match_indices("board.record(")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(records.len(), 1, "one record call site");
    let unlock_call = driver
        .find("self.sessions.unlock(")
        .expect("the unlock call");
    assert!(
        unlock_call < records[0],
        "the record follows the UnlockSession call"
    );
    let between = &driver[unlock_call..records[0]];
    assert!(
        between.contains(".await;")
            && between.contains("if matches!(outcome, Ok(()) | Err(LockFailure::Timeout)) {"),
        "written only after the call returned, with success or a timeout"
    );
    assert!(
        body(&driver, "pub fn from_settings(", "    ").contains("notice: None,"),
        "from_settings wires no board"
    );
    // The daemon and the crates extracted from it (the family scan of SPL4).
    let family = comment_free(crate::remote_companion_contract::daemon_family_rust_files());
    assert!(family.iter().any(|(rel, _)| rel == DRIVER));
    let mut naming_the_board = Vec::new();
    for (rel, text) in family {
        if rel != DRIVER && rel != DESK {
            assert!(!text.contains("board.record("), "{rel} writes the record");
        }
        if text.contains("TapNoticeBoard") {
            naming_the_board.push(rel);
        }
    }
    naming_the_board.sort();
    assert_eq!(
        naming_the_board,
        [
            DISPATCHER,
            "crates/daemon/src/main.rs",
            "crates/daemon/src/proximity/mod.rs",
            DESK,
            DRIVER,
        ],
        "the board is reachable from its definition, the driver, the dispatcher and the wiring only"
    );

    // Wiring: the board exists only behind `[proximity] tap_unlock`.
    let main = code("crates/daemon/src/main.rs");
    assert!(
        main.contains("let tap_notice = proximity_settings.tap_unlock.then(TapNoticeBoard::new);")
    );
    assert_eq!(main.matches("TapNoticeBoard::new").count(), 1);
    assert_eq!(main.matches(".with_tap_notice_board(").count(), 1);
    assert_eq!(main.matches(".with_notice_board(").count(), 1);
    assert!(read("crates/daemon/src/config.rs").contains("tap_unlock: false,"));
}

/// PTN12: nothing new logs, and the PAM module never names the kind.
#[test]
fn test_ptn12_no_logging_and_never_in_pam() {
    for rel in [DESK, LEDGER, CORE, COMPANION] {
        let text = code(rel);
        for mac in LOG_MACROS {
            assert!(!text.contains(mac), "{rel}: `{mac}`");
        }
        for forbidden in ["unwrap()", "expect(", "panic!(", "unsafe "] {
            assert!(!text.contains(forbidden), "{rel}: `{forbidden}`");
        }
    }
    for (rel, text) in comment_free(crate::remote_companion_contract::rust_files(
        "crates/pam/src",
    )) {
        for name in ["TapUnlockNotice", "tap_notice"] {
            assert!(!text.contains(name), "{rel} names `{name}`");
        }
    }
}

/// PTN12: the companion asks from one module that cannot unlock, and only with active push.
#[test]
fn test_ptn12_companion_static_shape() {
    let companion = code(COMPANION);
    assert!(companion.contains(".exchange(RequestKind::TapUnlockNotice)"));
    assert!(companion.contains("connect_timeout_ms: TAP_NOTICE_CONNECT_TIMEOUT_MS,"));
    assert!(companion.contains("io_timeout_ms: TAP_NOTICE_IO_TIMEOUT_MS,"));
    assert!(
        companion.contains("expected_daemon_uid: 0,"),
        "root daemon only"
    );
    assert!(companion.contains("!answer.is_current() || !answer.matches_request(&request_id)"));
    assert!(
        companion.contains("bound_fresh_reply(&frame, &request_id)"),
        "a refusal must be fresh and bound too"
    );
    for forbidden in [
        "unlock_session",
        "lock_session",
        "SessionSource",
        "logind",
        "zbus",
        "Verdict",
    ] {
        assert!(!companion.contains(forbidden), "{COMPANION}: `{forbidden}`");
    }
    assert_eq!(
        companion.matches("tokio::time::sleep(").count(),
        1,
        "one wait per poll"
    );
    assert!(companion.contains("Duration::from_millis(step.next_poll_ms)"));
    assert!(
        companion.contains("source.poll().await.unwrap_or(TapNoticePoll::Failed)"),
        "an error is a failed poll, never a reading"
    );
    // The companion and the crates extracted from it (the family scan of SPL4).
    let family = comment_free(crate::remote_companion_contract::remote_family_rust_files());
    assert!(family.iter().any(|(rel, _)| rel == COMPANION));
    for (rel, text) in family {
        if rel != COMPANION {
            assert!(
                !text.contains("RequestKind::TapUnlockNotice"),
                "{rel} names the kind"
            );
        }
    }

    let server = code("crates/remote/src/server.rs");
    assert_eq!(server.matches("run_tap_notice(").count(), 1);
    let start = server
        .find("    let tap_notice = state")
        .expect("the poll task wiring");
    let wiring = &server[start..start + server[start..].find(";\n").expect("statement end")];
    assert!(
        wiring.contains(".tap_notice") && wiring.contains(".zip(dispatcher.clone())"),
        "the poll task needs a source and active push: {wiring}"
    );
    assert!(server.contains("            tap_notice: None,"));
    let main = code("crates/remote/src/main.rs");
    assert!(main.contains(".with_tap_notice(Arc::new(DaemonTapNoticeClient::new("));

    let push = code("crates/remote/src/push.rs");
    let note = body(&push, "pub(crate) fn note_tap_unlock(", "    ");
    assert!(note.contains("if !self.is_active() || tap.is_empty() {"));
    assert!(!note.contains(".await"), "queuing never waits");
}

/// PTN13: the new code respects the closed lists without changing them, and its types hold a
/// count, a time and a short fingerprint only.
#[test]
fn test_ptn13_placement_and_wire() {
    // soos-push-core: a private module re-exported from the crate root, a crate-private hook.
    let lib = read("crates/push-core/src/lib.rs");
    assert!(lib.lines().any(|l| l == "mod tap_notice;"));
    assert!(!lib.contains("pub mod tap_notice"));
    assert!(lib.contains("pub use tap_notice::{"));
    let push = read("crates/push-core/src/push.rs");
    assert!(push.contains("\npub(crate) fn render_activity("));
    assert!(push.contains("\npub(crate) struct ActivityTapPart {"));
    for name in ["TapUnlockNotice", "TapNoticeWatch", "tap_activity_payload"] {
        assert!(!push.contains(name), "push.rs defines or names `{name}`");
    }
    let core_manifest = read("crates/push-core/Cargo.toml");
    for forbidden in ["soos-proximity", "soos-protocol ", "soos-daemon", "tokio"] {
        assert!(!core_manifest.contains(forbidden), "push-core: {forbidden}");
    }
    let remote_manifest = read("crates/remote/Cargo.toml");
    assert!(!remote_manifest.contains("soos-proximity"));

    // Wire: index 7 and exactly five fields.
    let types = read(TYPES);
    assert!(types.contains("    TapUnlockNotice = 7,\n"));
    assert_eq!(
        struct_fields(&types, "TapUnlockNoticeResponse"),
        ["version", "request_id", "sequence", "last_unix_ms", "phone"]
    );
    assert_eq!(
        const_value(&types, "TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD"),
        58
    );
    assert_eq!(
        struct_fields(&read(LEDGER), "TapNoticeRecord"),
        ["sequence", "last_unix_ms", "phone"]
    );
    let core = read(CORE);
    assert_eq!(
        struct_fields(&core, "TapNoticeReading"),
        ["sequence", "last_unix_ms", "phone"]
    );
    assert_eq!(
        struct_fields(&core, "TapUnlockNotice"),
        ["unlocks", "last_unix_ms", "phone"]
    );
    for (rel, name) in [
        (TYPES, "TapUnlockNoticeResponse"),
        (LEDGER, "TapNoticeRecord"),
        (CORE, "TapNoticeReading"),
        (CORE, "TapUnlockNotice"),
    ] {
        for field in struct_fields(&read(rel), name) {
            for word in [
                "key",
                "signature",
                "nonce",
                "challenge",
                "address",
                "rssi",
                "session",
            ] {
                assert!(!field.contains(word), "{name}.{field} names `{word}`");
            }
        }
    }

    // Bounds and cadence, each defined once.
    assert_eq!(const_value(&lib, "TAP_NOTICE_POLL_INTERVAL_MS"), 5_000);
    assert_eq!(
        const_value(&lib, "TAP_NOTICE_IDLE_POLL_INTERVAL_MS"),
        60_000
    );
    assert_eq!(const_value(&lib, "TAP_NOTICE_FAST_RETRIES"), 12);
    let remote_lib = read("crates/remote/src/lib.rs");
    assert!(!remote_lib.contains("pub const TAP_NOTICE_POLL_INTERVAL_MS"));
    assert!(!remote_lib.contains("pub const TAP_NOTICE_IDLE_POLL_INTERVAL_MS"));
    assert_eq!(
        const_value(&remote_lib, "TAP_NOTICE_CONNECT_TIMEOUT_MS"),
        250
    );
    assert_eq!(const_value(&remote_lib, "TAP_NOTICE_IO_TIMEOUT_MS"), 500);
    let desk = read(DESK);
    assert_eq!(const_value(&desk, "TAP_NOTICE_MAX_REQUESTS_PER_SEC"), 2);
    assert_eq!(
        const_value(&desk, "TAP_NOTICE_RATE_WINDOW_NS"),
        1_000_000_000
    );
    assert!(const_value(&desk, "TAP_NOTICE_MAX_TRACKED_UIDS") <= 64);
}

/// PTN14: the documents, the ADR, the spec, the matrix rows and the walkthrough exist and agree.
#[test]
fn test_ptn14_docs_adr_matrix_walkthrough() {
    let doc = flat(&read(DOC));
    for needle in [
        "### Activity notice",
        "PC unlocked by a tap on the paired phone a1b2c3d4 at",
        "`RequestKind::TapUnlockNotice`",
        "its own account only",
        "one fixed refusal",
        "every 5 s",
        "every 60 s",
        "at most 12 times in a row",
        "one connection per request",
        "two connections per account",
        "best effort",
        "cannot delay or change an unlock",
        "is not running is not notified later",
        "58 bytes",
        "a tap unlock never costs the other parts of the notice",
        "Non-Auth message on the auth-reserved connection; closing connection",
    ] {
        assert!(doc.contains(needle), "{DOC} must cover `{needle}`");
    }
    assert!(
        !doc.contains("not delivered yet"),
        "{DOC} no longer says the notice is missing"
    );
    let not_built = &doc[doc.find("## 6. Not built yet").expect("section 6")..];
    assert!(
        !not_built.contains("**The activity notice**"),
        "the activity notice is built"
    );
    assert!(not_built.contains("A rate limit shared with the remote unlock"));

    let ipc = read("Docs/IPC_PROTOCOL.md");
    for needle in [
        "| `RequestKind::TapUnlockNotice` | 7 |",
        "| `RequestKind::TapUnlockNotice` (7) |",
        "### `TapUnlockNoticeResponse`",
        "TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD",
        "## 18. Tap Unlock Notice (`RequestKind::TapUnlockNotice`, GitHub #684)",
        "TAP_NOTICE_MAX_REQUESTS_PER_SEC",
    ] {
        assert!(
            ipc.contains(needle),
            "Docs/IPC_PROTOCOL.md must cover `{needle}`"
        );
    }
    assert!(read("Docs/DAEMON.md").contains("| `RequestKind::TapUnlockNotice` (GitHub #684"));
    assert!(read("Docs/DAEMON.md").contains("TapUnlockDriver::with_notice_board"));
    let companion = flat(&read("Docs/REMOTE_COMPANION.md"));
    assert!(companion.contains("PC unlocked by a tap on the paired phone a1b2c3d4 at"));
    assert!(companion.contains("`tap_unlocks`, `tap_last_unix_ms` and `tap_phone`"));
    assert!(read("Docs/PROXIMITY_CRATE.md").contains("| `notice` | `TapNoticeLedger`"));
    assert!(read("Docs/PUSH_CORE_CRATE.md").contains("private module `tap_notice`"));

    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the tap unlock ADR");
    let item = adr
        .split("(15) **Amendment 2026-12-23: the activity notice")
        .nth(1)
        .map(flat)
        .expect("item (15) of the tap unlock ADR");
    for needle in [
        "`RequestKind::TapUnlockNotice`",
        "#894",
        "journal",
        "`/run/soos`",
        "TapNoticeLedger",
        "after a timeout",
        "`Deny`/`PolicyRefused`",
        "every 5 s",
        "SPL20",
        "RMC-S4",
        "PXY14",
        "Residuals",
        "shared rate limit",
        "one connection per poll",
        "at most 12 times in a row",
        "two things stay reachable",
        "at most 182 bytes",
    ] {
        assert!(item.contains(needle), "ADR item (15) must cover `{needle}`");
    }
    // The activity notice ADR says that this part is the exception to "counts only".
    let notices = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(NOTICES_ADR_TITLE))
        .expect("AI/DECISIONS.md records the activity notice ADR");
    let amendment = notices
        .split("*Amendment 2026-12-23 (GitHub #684")
        .nth(1)
        .expect("the activity notice ADR is amended for the tap unlock part");
    for needle in [
        "proximity tap unlock part",
        "stay counts only",
        "fingerprint",
        "unchanged",
    ] {
        assert!(
            amendment.contains(needle),
            "the amendment of ADR 2026-11-20 must cover `{needle}`"
        );
    }
    assert!(flat(&read("Docs/REMOTE_COMPANION.md"))
        .contains("the one exception is the proximity tap unlock part"));

    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=14 {
        assert_eq!(
            matrix.matches(&format!("| PTN{row} |")).count(),
            1,
            "AI/VERIFICATION_MATRIX.md has row PTN{row} once"
        );
    }
    assert!(workspace_root().join(SPEC).is_file(), "{SPEC}");
    let walkthrough = read(WALKTHROUGH);
    for needle in ["#684", "TapUnlockNotice", "PTN1", "SPL20"] {
        assert!(
            walkthrough.contains(needle),
            "{WALKTHROUGH} must cover `{needle}`"
        );
    }
}
