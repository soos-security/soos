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
