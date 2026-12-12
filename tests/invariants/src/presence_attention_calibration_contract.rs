//! Calibration helper of the presence attention gate (GitHub #686; ADR 2026-12-12 "Presence
//! Attention Window Calibration Helper"; matrix PACAL13-PACAL15).
//!
//! - PACAL13: the pure suggestion (`soos-policy`) and the helper module (`soos-enroll`) log,
//!   print and write nothing, so no per-frame head pose can leave them;
//! - PACAL14: `calibrate_attention` and its report never write a file (`daemon.toml` is pasted
//!   by the owner), and the RGB copy of each frame is zeroized;
//! - PACAL15: the operator docs, the ADR and the walkthrough describe the command.
//!
//! std only.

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

fn read(rel: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf();
    fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// The source without its comment lines.
fn code(source: &str) -> String {
    source
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Body of `fn <name>(` in `source`, up to the end of the method (four-space indentation).
fn method_body<'a>(source: &'a str, signature: &str) -> &'a str {
    let start = source
        .find(signature)
        .unwrap_or_else(|| panic!("{signature} not found"));
    let body = &source[start..];
    let end = body.find("\n    }\n").expect("end of method");
    &body[..end]
}

const POLICY: &str = "crates/policy/src/attention_calibration.rs";
const HELPER: &str = "crates/enrollment-cli/src/attention_calibration.rs";

#[test]
fn test_pacal13_suggestion_and_helper_log_print_and_write_nothing() {
    for path in [POLICY, HELPER] {
        let code = code(&read(path));
        for forbidden in [
            "println!",
            "eprintln!",
            "print!",
            "eprint!",
            "dbg!",
            "log::",
            "tracing::",
            "info!",
            "warn!",
            "debug!",
            "trace!",
            "std::fs",
            "File::",
            "OpenOptions",
        ] {
            assert!(
                !code.contains(forbidden),
                "{path} must not use `{forbidden}` (GitHub #686: no head pose may leave it)"
            );
        }
    }
    // The pose is never formatted from the helper; only the clamped window is.
    let helper = code(&read(HELPER));
    assert!(
        !helper.contains("{:?}") && !helper.contains("yaw_deg }") && !helper.contains("pose.yaw}"),
        "{HELPER} must not format a per-frame pose"
    );
}

#[test]
fn test_pacal14_calibrate_attention_writes_nothing_and_zeroizes_frames() {
    let service = read("crates/enrollment-cli/src/service.rs");
    let body = method_body(&service, "pub fn calibrate_attention(");
    for forbidden in [
        "println!",
        "eprintln!",
        "log::",
        "tracing::",
        "write_debug_report",
        "fs::",
        "File::",
    ] {
        assert!(
            !body.contains(forbidden),
            "calibrate_attention must not use `{forbidden}`"
        );
    }
    assert!(
        body.contains("Zeroizing::new"),
        "the RGB copy of each frame is zeroized"
    );

    let main = read("crates/enrollment-cli/src/main.rs");
    let start = main
        .find("fn print_attention_calibration(")
        .expect("print_attention_calibration");
    let printer = &main[start..];
    let printer = &printer[..printer.find("\n}\n").expect("end of the printer")];
    for forbidden in ["fs::", "File::", "OpenOptions", "daemon.toml\")"] {
        assert!(
            !printer.contains(forbidden),
            "print_attention_calibration must not write `{forbidden}`"
        );
    }
    assert!(
        printer.contains("Nothing was written"),
        "the report says that daemon.toml was not written"
    );
}

#[test]
fn test_pacal15_docs_adr_and_walkthrough() {
    let enroll_doc = read("Docs/ENROLLMENT_CLI.md");
    assert!(
        enroll_doc.contains("presence calibrate-attention"),
        "Docs/ENROLLMENT_CLI.md documents the command"
    );
    let daemon_doc = read("Docs/DAEMON.md");
    assert!(
        daemon_doc.contains("soos-enroll presence calibrate-attention"),
        "Docs/DAEMON.md points the attention keys at the helper"
    );
    let policy_doc = read("Docs/POLICY_CRATE.md");
    assert!(
        policy_doc.contains("suggest_attention_window"),
        "Docs/POLICY_CRATE.md documents the pure suggestion"
    );
    let decisions = read("AI/DECISIONS.md");
    assert!(
        decisions.contains("Presence Attention Window Calibration Helper"),
        "AI/DECISIONS.md records the ADR"
    );
    read("AI/walkthroughs/394_presence_attention_calibration.md");
}
