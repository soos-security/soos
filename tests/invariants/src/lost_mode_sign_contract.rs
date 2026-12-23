//! LMS9–LMS10 (GitHub #908, owner decision 4 of 2026-12-23): the lost-mode sign of the lock
//! screen is discreet by default, read-only, steady (never a strobe, never the lights or the ring)
//! and documented with a pasteable snippet.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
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

/// Source text without comment lines and before the first `#[cfg(test)]` item.
fn code(rel: &str) -> String {
    let src = read(rel);
    let src = match src.find("\n#[cfg(test)]") {
        Some(end) => src[..end].to_owned(),
        None => src,
    };
    src.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The body of `fn <name>(` up to the next item at four-space indentation.
fn method(src: &str, name: &str) -> String {
    src.split(&format!("fn {name}("))
        .nth(1)
        .and_then(|rest| rest.split("\n    }\n").next())
        .unwrap_or_else(|| panic!("fn {name}"))
        .to_owned()
}

/// LMS9: the daemon answers read-only and discreetly; the default is off; the sign code never
/// touches the strobe, the lights or the ring.
#[test]
fn test_lms9_sign_is_read_only_discreet_and_steady() {
    let dispatcher = code("crates/daemon/src/dispatcher.rs");
    let step = dispatcher
        .find("if req.kind == RequestKind::LostModeSign {")
        .expect("the dispatcher answers the sign");
    let session_policy = dispatcher
        .find(".authorize_auth(&cred_struct, req.uid_hint)")
        .expect("session policy step");
    assert!(step < session_policy, "before the pipeline");
    let handler = method(&dispatcher, "handle_lost_mode_sign");
    for forbidden in [
        "enforce()",
        ".arm(",
        "lock_seat_sessions",
        "unlock_session",
        "warn!(",
    ] {
        assert!(
            !handler.contains(forbidden),
            "read-only, debug only: {forbidden}"
        );
    }
    assert!(
        handler.contains("check_and_record(peer_uid, now_ns)"),
        "quota"
    );
    assert!(handler.contains("self.lost_mode_sign.answer(engaged)"));

    let core = code("crates/presence-core/src/lost_mode.rs");
    let answer = method(&core, "answer");
    assert!(answer.contains("if self.enabled && engaged {"));
    assert!(
        answer.contains("(false, \"\")"),
        "off and unarmed answer the same bytes"
    );

    let config = code("crates/daemon/src/config.rs");
    assert!(
        config.contains("\"lock_screen_sign\",") && config.contains("\"lock_screen_contact\",")
    );
    assert!(config.contains("lost_mode_contact_is_valid"));

    for rel in [
        "crates/lockstatus/src/lost_mode.rs",
        "crates/lock-widget/src/lost_sign.rs",
    ] {
        let src = code(rel);
        for forbidden in [
            "strobe",
            "Strobe",
            "vignette_alpha",
            "soos_intruder",
            "soos_ring",
            "lights",
            "OpenRGB",
        ] {
            assert!(
                !src.contains(forbidden),
                "{rel} is steady and silent: {forbidden}"
            );
        }
    }
    let client = code("crates/lockstatus/src/lost_mode.rs");
    assert!(client.contains("query_lost_mode_sign(socket, uid, budget).unwrap_or_default()"));
    assert!(client.contains("!answer.is_current() || !answer.matches_request(&request_id)"));
}

/// LMS10: the documentation: wire index, daemon keys, and the pasteable quickshell snippet
/// (steady, no input, plain text, no `${`, no two single quotes in a row).
#[test]
fn test_lms10_docs_and_snippet() {
    let ipc = read("Docs/IPC_PROTOCOL.md");
    assert!(ipc.contains("| `RequestKind::LostModeSign` | 9 |"));
    assert!(ipc.contains("## 20. Lost-Mode Sign (`RequestKind::LostModeSign`, GitHub #908)"));
    let daemon = read("Docs/DAEMON.md");
    assert!(daemon.contains("| `lock_screen_sign` | boolean | `false` |"));
    assert!(daemon.contains("| `lock_screen_contact` | string | `\"\"` |"));

    let doc = read("Docs/LOCKSCREEN_WIDGET.md");
    let at = doc
        .find("## 16. Lost-mode sign (discreet by default)")
        .expect("section 16");
    let section = &doc[at..];
    let start = section.find("```qml\n").expect("the snippet") + 7;
    let snippet = &section[start..start + section[start..].find("```").unwrap()];
    for needle in [
        "\"--lost-mode\"",
        "textFormat: Text.PlainText",
        "enabled: false",
        "border.color: \"#e02424\"",
        "interval: 2000",
    ] {
        assert!(snippet.contains(needle), "snippet: {needle}");
    }
    assert!(
        !snippet.contains("${") && !snippet.contains("''"),
        "pastes into Nix"
    );
    let part_b = &snippet[snippet.find("part B").expect("part B")..];
    for forbidden in [
        "Timer",
        "Animation",
        "Behavior",
        "MouseArea",
        "TextInput",
        "Keys.",
    ] {
        assert!(
            !part_b.contains(forbidden),
            "part B is steady and takes no input: {forbidden}"
        );
    }
    assert!(section.contains("lock_screen_sign = true"));
    assert!(section.contains("cmd[update:2000] soos-lockstatus --lost-mode"));
}
