//! Rules of the lock and unlock history of the phone page (GitHub #921, ADR 2026-12-26 "History of
//! Locks and Unlocks in Memory", spec `AI/architect_spec_phone_activity.md`, matrix ACT17 and
//! ACT18): it lives in memory only, says nothing in a log, and decides nothing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const CRATE_DIR: &str = "crates/activity";
const PACKAGE: &str = "soos-activity";
/// The only crate that may hold a history.
const CONSUMER: &str = "crates/remote/Cargo.toml";

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// ACT17: the crate has no dependency, and its code names no file, clock, log, thread or process.
/// The history has no `Debug`, so it cannot be written to a log by accident.
#[test]
fn test_act17_history_crate_is_pure() {
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    let tables: Vec<&str> = manifest
        .lines()
        .filter(|l| l.starts_with('['))
        .map(str::trim)
        .collect();
    assert_eq!(
        tables,
        [
            "[package]",
            "[dependencies]",
            "[dev-dependencies]",
            "[lints]"
        ]
    );
    let (_, dependencies) = manifest.split_once("[dependencies]").unwrap();
    let (dependencies, _) = dependencies.split_once('[').unwrap();
    assert!(dependencies.trim().is_empty(), "std only: {dependencies}");

    let sources: Vec<_> = fs::read_dir(workspace_root().join(CRATE_DIR).join("src"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(sources, ["lib.rs"], "one source file, read below");
    let lib = read(&format!("{CRATE_DIR}/src/lib.rs"));
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    let code: String = lib
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .map(|l| format!("{l}\n"))
        .collect();
    // `std` is used for these two items only: no file, socket, process, thread or clock.
    for (at, _) in code.match_indices("std::") {
        let item = &code[at..];
        assert!(
            item.starts_with("std::collections::VecDeque")
                || item.starts_with("std::mem::replace("),
            "unexpected use of std: {}",
            item.lines().next().unwrap_or_default()
        );
    }
    for banned in ["print!", "println!", "dbg!", "tracing", "log::", "extern "] {
        assert!(!code.contains(banned), "`{banned}` in {PACKAGE}");
    }
    for item in [
        "pub struct History {",
        "pub struct View {",
        "pub struct EventView {",
        "struct Event {",
        "struct Watch {",
    ] {
        let (before, _) = code.split_once(item).expect(item);
        let attributes = before.rsplit("\n}\n").next().unwrap_or_default();
        assert!(!attributes.contains("Debug"), "`{item}` has no `Debug`");
    }
    assert!(!code.contains("Debug for"));
}

/// ACT18: only `soos-remote` may hold the history, so no decision of the daemon, the PAM module or
/// the policy crate can use it. That `soos-remote` itself decides nothing from it is pinned when it
/// starts to hold one (spec step S3).
#[test]
fn test_act18_only_the_companion_may_hold_the_history() {
    let crates = workspace_root().join("crates");
    let mut seen = 0;
    for entry in fs::read_dir(crates).unwrap() {
        let dir = entry.unwrap().file_name().into_string().unwrap();
        let rel = format!("crates/{dir}/Cargo.toml");
        if rel == CONSUMER || dir == "activity" || !workspace_root().join(&rel).is_file() {
            continue;
        }
        seen += 1;
        assert!(!read(&rel).contains(PACKAGE), "{rel} depends on {PACKAGE}");
    }
    assert!(seen > 40, "the manifests were read");
}

const DISPATCHER: &str = "crates/daemon/src/dispatcher.rs";
const TABLE: &str = "crates/admission/src/unlock_grants.rs";

/// Source text without comment lines.
fn code(rel: &str) -> String {
    strip(&read(rel))
}

fn strip(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .map(|l| format!("{l}\n"))
        .collect()
}

/// ACT6 and ACT10: the question is routed before the pipeline (a kind that is not routed falls
/// into the face check), its answer is no verdict and depends on no other state, and a yes is
/// noted only after the answer was written, with a time read before it.
#[test]
fn test_act10_the_question_never_reaches_the_pipeline() {
    let dispatcher = code(DISPATCHER);
    let at = |text: &str| {
        assert_eq!(dispatcher.matches(text).count(), 1, "{text}");
        dispatcher.find(text).unwrap()
    };
    let routed = at("if req.kind == RequestKind::LastUnlock {");
    assert!(at("if let Err(err) = verify_peer_credentials(") < routed);
    assert!(routed < at(".authorize_auth(&cred_struct, req.uid_hint)"));

    let (_, handler) = dispatcher
        .split_once("async fn handle_last_unlock(")
        .unwrap();
    let (handler, _) = handler.split_once("\n    }\n").unwrap();
    assert!(handler.contains(".lock_state_limiter"));
    assert!(handler.contains("self.unlock_grants.view(uid_hint, now)"));
    for banned in [
        "Verdict::Allow",
        "lost_mode",
        "dead_man",
        "key_mode",
        "hwkey",
        ".record(",
        "info!(",
        "warn!(",
        "error!(",
    ] {
        assert!(!handler.contains(banned), "{banned}");
    }

    let noted = at("self.unlock_grants.record(uid, method, boot_ns);");
    let (before, _) = dispatcher.split_at(noted);
    let written = before
        .rfind("self.write_response(&mut stream, encoded_resp).await?;")
        .expect("the answer is written first");
    let clock = before.rfind("(self.boot_clock_fn)()").unwrap();
    assert!(clock < written, "the time is read before the answer");
}

/// ACT17, daemon part: the table says nothing: no log, file or clock, and no `Debug`.
#[test]
fn test_act17_the_table_of_the_daemon_is_silent() {
    let table = code(TABLE);
    for (at, _) in table.match_indices("std::") {
        let item = &table[at..];
        assert!(
            item.starts_with("std::collections::BTreeMap")
                || item.starts_with("std::sync::{Arc, Mutex}"),
            "unexpected use of std: {}",
            item.lines().next().unwrap_or_default()
        );
    }
    for banned in ["Debug", "tracing", "print!", "println!", "dbg!", "log::"] {
        assert!(!table.contains(banned), "`{banned}` in {TABLE}");
    }
}

/// ACT18, daemon part: a yes is noted at three places, read at one, the answer to the phone, and
/// never seen by the PAM module or the policy crate: nothing is authorised from it.
#[test]
fn test_act18_the_daemon_decides_nothing_from_the_table() {
    let (mut noted, mut read_at) = (Vec::new(), Vec::new());
    for (rel, text) in crate::remote_companion_contract::daemon_family_rust_files() {
        // Without line breaks and spaces, so the layout of a call does not matter.
        let code: String = strip(&text).split_whitespace().collect();
        for _ in code.matches("grants.record(") {
            noted.push(rel.clone());
        }
        for _ in code.matches("grants.view(") {
            read_at.push(rel.clone());
        }
    }
    noted.sort();
    assert_eq!(
        noted,
        [
            DISPATCHER,
            "crates/daemon/src/presence/worker.rs",
            "crates/daemon/src/proximity/tap_unlock.rs"
        ]
    );
    assert_eq!(read_at, [DISPATCHER]);
    for dir in ["crates/pam/src", "crates/policy/src"] {
        for entry in fs::read_dir(workspace_root().join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                let text = fs::read_to_string(&path).unwrap();
                for banned in ["LastUnlock", "UnlockGrant", "unlock_grants"] {
                    assert!(!text.contains(banned), "{banned} in {}", path.display());
                }
            }
        }
    }
}

const RUNTIME: &str = "crates/remote/src/unlock_history.rs";
const CLIENT: &str = "crates/remote/src/unlock_grant.rs";
const HANDLERS: &str = "crates/remote/src/server/activity_handlers.rs";
const SERVER: &str = "crates/remote/src/server.rs";

/// ACT17, companion part: the client, the runtime and the route write no file, say nothing in a log
/// and start no process. What holds times has no `Debug`.
#[test]
fn test_act17_memory_only_and_silent() {
    for rel in [RUNTIME, CLIENT, HANDLERS] {
        let code = code(rel);
        for banned in [
            "tracing",
            "debug!",
            "info!",
            "warn!",
            "error!",
            "print!",
            "println!",
            "dbg!",
            "audit",
            "std::fs",
            "tokio::fs",
            "File",
            "std::env",
            "Command",
            "Debug for",
        ] {
            assert!(!code.contains(banned), "`{banned}` in {rel}");
        }
    }
    let runtime = code(RUNTIME);
    assert!(!runtime.contains("Debug"), "nothing here can be printed");
    // The only lines that name the history in the server around an unlock write no log either.
    let server = code(SERVER);
    let (_, noted) = server.split_once("fn note_own_unlock<").unwrap();
    let (noted, _) = noted.split_once("\n}\n").unwrap();
    for banned in ["debug!", "info!", "warn!", "audit::"] {
        assert!(!noted.contains(banned), "{banned}");
    }
}

/// ACT18, companion part: the history decides nothing. Its types are named by its runtime only, it is
/// read by its route only, and the unlock flow only writes to it, once `UnlockSession` was sent.
#[test]
fn test_act18_information_only() {
    let (mut types, mut reads, mut writes) = (Vec::new(), Vec::new(), Vec::new());
    for (rel, text) in crate::remote_companion_contract::remote_family_rust_files() {
        if rel.starts_with(CRATE_DIR) {
            continue;
        }
        let code: String = strip(&text).split_whitespace().collect();
        for (found, needle) in [
            (&mut types, "soos_activity::"),
            (&mut reads, "history.view("),
            (&mut writes, "history.note_own("),
        ] {
            for _ in code.matches(needle) {
                found.push(rel.clone());
            }
        }
    }
    assert_eq!(types, [RUNTIME]);
    assert_eq!(reads, [HANDLERS]);
    assert_eq!(
        writes,
        [SERVER, RUNTIME],
        "one caller, and the runtime that passes it on"
    );

    let server = code(SERVER);
    let (_, flow) = server.split_once("async fn unlock_flow<").unwrap();
    let (flow, _) = flow.split_once("\n}\n").unwrap();
    let sent = flow
        .find("sent.store(true")
        .expect("the point of no return");
    let first = flow.find("note_own_unlock(").expect("the note");
    assert!(sent < first, "nothing is noted before the call");
    let before: String = flow[..sent].split_whitespace().collect();
    assert_eq!(
        before.matches("history").count(),
        0,
        "no decision of the unlock names the history"
    );
}

/// ACT15: the service wires the history behind its switch only, with the pause that sees a sleep.
#[test]
fn test_act15_the_service_wires_it_behind_the_switch() {
    let main: String = code("crates/remote/src/main.rs")
        .split_whitespace()
        .collect();
    assert_eq!(main.matches("with_unlock_history(").count(), 1);
    let (before, wired) = main.split_once("with_unlock_history(").unwrap();
    assert!(
        before.ends_with("ifunlock_history{state=state."),
        "{}",
        &before[before.len() - 60..]
    );
    let (wired, _) = wired.split_once("});").unwrap();
    assert!(wired.contains("DaemonUnlockGrantClient::new("));
    assert!(wired.contains("boot_pause("));
    let runtime = code(RUNTIME);
    assert_eq!(
        runtime.matches("ClockId::").count(),
        1,
        "one timer, on the clock that goes on during a sleep"
    );
    assert!(runtime.contains("ClockId::CLOCK_BOOTTIME"));
}
