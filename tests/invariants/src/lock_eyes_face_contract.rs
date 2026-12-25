//! Face-in-view signal of the lock-screen eyes (GitHub #840, owner decisions of 2026-12-20, spec
//! `AI/architect_spec_lock_eyes_face_signal.md`; matrix LEF10).
//!
//! - `RequestKind::LockStateFace` is wire value 6 and `LockStateFaceResponse` carries exactly the
//!   four coarse fields of `LockStateResponse` plus `face_in_view` (no score, reason, frame,
//!   embedding, template, session, identity or timestamp field);
//! - the dispatcher answers it from the `LockState` read path only, reads the bit only beside
//!   the local seat session check and never logs it;
//! - the bit is produced only through `consensus::observe_faces` around the PAM and presence
//!   scans (never around the absence-lock probe), with the fixed 400 ms reveal delay;
//! - `pam_soos.so` never names the new kind; the eyes module reads the key through
//!   `parseFeedFace`; the documents and the ADR describe the signal.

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

fn production_part(src: &str) -> &str {
    src.split("#[cfg(test)]").next().unwrap_or(src)
}

fn struct_fields(src: &str, name: &str) -> Vec<String> {
    let header = format!("pub struct {name} {{");
    let start = src
        .find(&header)
        .unwrap_or_else(|| panic!("`{header}` not found"));
    let rest = &src[start + header.len()..];
    let end = rest.find("\n}").expect("item end");
    rest[..end]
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

fn method_body<'a>(src: &'a str, name: &str) -> &'a str {
    let header = format!("fn {name}(");
    let start = src
        .find(&header)
        .unwrap_or_else(|| panic!("`{header}` not found"));
    let rest = &src[start..];
    let end = rest.find("\n    }\n").expect("method end");
    &rest[..end]
}

const FORBIDDEN_FIELD_WORDS: [&str; 14] = [
    "score",
    "reason",
    "frame",
    "embedding",
    "template",
    "session",
    "pixel",
    "image",
    "match",
    "similar",
    "pad",
    "spoof",
    "uid",
    "time",
];

#[test]
fn test_lef10_face_response_is_coarse() {
    let types = read("crates/protocol/src/types.rs");
    let fields = struct_fields(&types, "LockStateFaceResponse");
    assert_eq!(
        fields,
        vec![
            "version",
            "state",
            "sequence",
            "remote_view",
            "face_in_view"
        ]
    );
    for field in &fields {
        for word in FORBIDDEN_FIELD_WORDS {
            assert!(
                !field.to_ascii_lowercase().contains(word),
                "LockStateFaceResponse field `{field}` names forbidden data `{word}`"
            );
        }
    }
    assert!(types.contains("    LockStateFace = 6,"));
    assert!(types.contains("pub const LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD: usize = 14;"));
}

#[test]
fn test_lef10_dispatcher_reads_the_bit_only_on_the_read_path() {
    let src = read("crates/daemon/src/dispatcher.rs");
    let prod = production_part(&src);
    assert_eq!(
        prod.matches(".face_in_view(").count(),
        1,
        "the dispatcher reads the face bit at exactly one place"
    );
    let body = method_body(prod, "handle_lock_state_request");
    assert!(
        body.contains(".face_in_view(uid_hint, now_ns)"),
        "the bit is read on the lock-state read path"
    );
    let at = body.find(".face_in_view(").unwrap();
    assert!(
        body[..at].contains("has_local_seat_session"),
        "the bit is read only after the local seat session check"
    );
    let mut rest = body;
    while let Some(at) = rest.find("debug!(") {
        let call = &rest[at..];
        let end = call.find(");").expect("debug! call end");
        assert!(
            !call[..end].contains("face"),
            "the read path never logs the face bit: `{}`",
            &call[..end]
        );
        rest = &call[end..];
    }
    assert!(
        prod.contains("RequestKind::LockState | RequestKind::LockStateFace"),
        "both kinds share step 6d"
    );
}

#[test]
fn test_lef10_bit_is_produced_only_around_scans() {
    let consensus = production_part(&read("crates/daemon/src/consensus.rs")).to_string();
    assert!(consensus.contains("pub async fn observe_faces<"));
    let dispatcher = read("crates/daemon/src/dispatcher.rs");
    assert_eq!(
        production_part(&dispatcher)
            .matches("observe_faces(")
            .count(),
        1,
        "the PAM scan is observed once"
    );
    assert!(dispatcher.contains("scan.face_marker()"));
    let worker = read("crates/daemon/src/presence/worker.rs");
    assert!(worker.contains("observe_faces("));
    assert!(worker.contains(".face_marker()"));
    let absence = read("crates/daemon/src/presence/worker/absence_lock.rs");
    assert!(
        !absence.contains("observe_faces") && !absence.contains("face_marker"),
        "the absence-lock probe is not a lock-screen scan"
    );
    let lock_state = read("crates/daemon/src/lock_state.rs");
    assert!(lock_state.contains("pub const FACE_IN_VIEW_REVEAL_DELAY_MS: u64 = 400;"));
}

#[test]
fn test_lef10_pam_and_other_adapters_never_name_the_kind() {
    for dir in [
        "crates/pam/src",
        "crates/lock-widget/src",
        "crates/gui/src",
        "crates/gui-onboarding/src",
        "crates/remote/src",
    ] {
        let mut paths = vec![workspace_root().join(dir)];
        while let Some(path) = paths.pop() {
            if path.is_dir() {
                let entries = fs::read_dir(&path).expect("src dir");
                paths.extend(entries.map(|entry| entry.expect("entry").path()));
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let src = fs::read_to_string(&path).expect("read");
            assert!(
                !src.contains("LockStateFace") && !src.contains("face_in_view"),
                "{} must not use the eyes-only face signal",
                path.display()
            );
        }
    }
}

#[test]
fn test_lef10_bridge_and_module_wiring() {
    let main = read("crates/lockstatus/src/main.rs");
    assert!(main.contains("FacePoller::new("));
    assert!(main.contains("watch_with_eyes_face("));
    let face = read("crates/lockstatus/src/face.rs");
    assert!(face.contains("pub const FACE_FILE_NAME: &str = \"soos-lockstatus.face\";"));
    assert!(face.contains("pub const FACE_REPROBE_MS: u64 = 30_000;"));
    let feed = read("packaging/quickshell/SoosLockEyes/LockEyesFeed.qml");
    assert!(feed.contains("Core.parseFeedFace("));
    let core = read("packaging/quickshell/SoosLockEyes/core/feed.mjs");
    assert!(core.contains("export function parseFeedFace("));
}

#[test]
fn test_lef10_documents_and_adr() {
    let ipc = read("Docs/IPC_PROTOCOL.md");
    for needle in [
        "| `RequestKind::LockStateFace` | 6 |",
        "`LockStateFaceResponse`",
        "LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD",
        "`face_in_view: bool`",
    ] {
        assert!(
            ipc.contains(needle),
            "Docs/IPC_PROTOCOL.md must document {needle}"
        );
    }
    assert!(read("Docs/DAEMON.md").contains("| `RequestKind::LockStateFace` |"));
    assert!(read("Docs/DAEMON.md").contains("`FACE_IN_VIEW_REVEAL_DELAY_MS` | 400 |"));
    let widget = read("Docs/LOCKSCREEN_WIDGET.md");
    assert!(widget.contains("`T.faceLookMax`"));
    assert!(widget.contains("\"face\""));
    let adr = read("AI/DECISIONS.md");
    assert!(adr.contains("Face-in-View Signal for the Lock-Screen Eyes"));
    assert!(adr.contains("#352 Q2"));
}
