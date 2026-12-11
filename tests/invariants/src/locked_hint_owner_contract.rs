//! `LockedHint` has exactly one writer, the screen locker (GitHub #706; ADR 2026-12-11
//! "`LockedHint` Belongs to the Screen Locker"; matrix LKH1-LKH4).
//!
//! A phone showed `Locked` for an open desktop because logind kept `LockedHint = true` after a
//! local unlock (Hyprland, hypridle and a Quickshell `WlSessionLock` locker that writes the
//! hint itself while the hypridle `unlock_cmd` writes it too). The fix is on the locker side:
//!
//! - LKH1: no soos component writes the hint. A soos-side `SetLockedHint false` after
//!   `UnlockSession` would report an open desktop for a screen whose locker ignored the
//!   unlock, and would hide the presence "locker ignored" detection;
//! - LKH2: the deployment guide states the one-writer rule for lockers that set the hint
//!   themselves, gives the hypridle hooks without a hint write, and a troubleshooting
//!   procedure for a hint stuck on `true` (bus monitor, the consequences for presence, the
//!   companion and the ring);
//! - LKH3: the companion troubleshooting table points to that procedure;
//! - LKH4: the ADR records the decision.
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

const DEPLOY_DOC: &str = "Docs/DISTRIBUTION_DEPLOYMENT.md";
const REMOTE_DOC: &str = "Docs/REMOTE_COMPANION.md";
const DECISIONS: &str = "AI/DECISIONS.md";
/// Heading of the deployment-guide section this contract reads.
const SINGLE_WRITER_HEADING: &str = "#### Lockers That Set `LockedHint` Themselves";
/// Heading of the troubleshooting procedure.
const STUCK_HEADING: &str = "#### `LockedHint` Stays `true` After an Unlock";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    let path = workspace_root().join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("Cannot read {}: {e}", path.display()))
}

/// Every file under `dir` (recursive) whose name ends with one of `extensions`.
fn files_with(dir: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            files_with(&path, extensions, out);
        } else if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| extensions.iter().any(|ext| name.ends_with(ext)))
        {
            out.push(path);
        }
    }
}

/// The text of a Markdown section: from `heading` to the next heading of the same or a
/// higher level.
fn section<'a>(doc: &'a str, heading: &str) -> &'a str {
    let start = doc
        .find(heading)
        .unwrap_or_else(|| panic!("missing section {heading}"));
    let level = heading.chars().take_while(|c| *c == '#').count();
    let body = &doc[start + heading.len()..];
    let mut offset = 0;
    for line in body.split_inclusive('\n') {
        let hashes = line.chars().take_while(|c| *c == '#').count();
        if offset > 0 && hashes > 0 && hashes <= level && line[hashes..].starts_with(' ') {
            break;
        }
        offset += line.len();
    }
    &body[..offset]
}

// ---------------------------------------------------------------------------------------
// LKH1 — no soos component writes LockedHint
// ---------------------------------------------------------------------------------------

#[test]
fn test_lkh1_no_soos_component_writes_locked_hint() {
    let root = workspace_root();
    let mut files = Vec::new();
    // Every shipped program: the crates (Rust and the companion web app), the scripts and
    // the packaged files.
    files_with(
        &root.join("crates"),
        &[".rs", ".js", ".kt", ".sh"],
        &mut files,
    );
    files_with(&root.join("scripts"), &[".sh", ".py"], &mut files);
    files_with(&root.join("packaging"), &[""], &mut files);
    assert!(!files.is_empty(), "no source file found");
    for path in files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .display()
            .to_string();
        for (index, line) in content.lines().enumerate() {
            let trimmed = line.trim_start();
            // Comments and user-facing hints may name the method; only a call writes it.
            if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('*') {
                continue;
            }
            if rel == "scripts/setup.sh" && trimmed.starts_with("info ") {
                continue;
            }
            for forbidden in ["SetLockedHint", "set_locked_hint", "setLockedHint"] {
                assert!(
                    !line.contains(forbidden),
                    "{rel}:{}: soos never writes LockedHint (ADR 2026-12-11, #706): {line}",
                    index + 1
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// LKH2 — deployment guide: one writer, hypridle hooks, troubleshooting
// ---------------------------------------------------------------------------------------

#[test]
fn test_lkh2_deployment_guide_states_the_single_writer_rule() {
    let doc = read(DEPLOY_DOC);
    let rule = section(&doc, SINGLE_WRITER_HEADING);
    for needle in [
        "exactly one writer",
        "hypridle",
        "WlSessionLock",
        "unlock_cmd",
        "Display",
        "#706",
    ] {
        assert!(
            rule.contains(needle),
            "{DEPLOY_DOC} {SINGLE_WRITER_HEADING} must mention {needle}"
        );
    }
    // The hypridle example forwards the unlock to the locker and never writes the hint.
    let block_start = rule
        .find("```")
        .expect("the section holds a hypridle example");
    let block_body = &rule[block_start + 3..];
    let block_end = block_body.find("```").expect("closed code block");
    let block = &block_body[..block_end];
    assert!(block.contains("unlock_cmd"), "the example sets unlock_cmd");
    assert!(block.contains("lock_cmd"), "the example sets lock_cmd");
    assert!(
        !block.contains("SetLockedHint"),
        "the hypridle example never writes LockedHint (one writer: the locker)"
    );
}

#[test]
fn test_lkh2_deployment_guide_has_the_stuck_hint_procedure() {
    let doc = read(DEPLOY_DOC);
    let procedure = section(&doc, STUCK_HEADING);
    for needle in [
        "busctl --system monitor org.freedesktop.login1",
        "LockedHint",
        "UnlockSession",
        // The consequences, each named.
        "locker ignored",
        "soos-remote",
        "ring",
        // soos never repairs the hint itself, and why.
        "never writes",
    ] {
        assert!(
            procedure.contains(needle),
            "{DEPLOY_DOC} {STUCK_HEADING} must mention {needle}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// LKH3 — companion troubleshooting points to the procedure
// ---------------------------------------------------------------------------------------

#[test]
fn test_lkh3_companion_troubleshooting_covers_a_stuck_locked_status() {
    let doc = read(REMOTE_DOC);
    let row = doc
        .lines()
        .find(|line| line.starts_with("| Status stays `Locked` while the desktop is open"))
        .expect("troubleshooting row for a Locked status on an open desktop");
    assert!(
        row.contains("DISTRIBUTION_DEPLOYMENT.md") && row.contains("#706"),
        "the row points to the deployment-guide procedure: {row}"
    );
}

// ---------------------------------------------------------------------------------------
// LKH4 — ADR
// ---------------------------------------------------------------------------------------

#[test]
fn test_lkh4_adr_records_the_locker_owned_hint() {
    let decisions = read(DECISIONS);
    let adr = decisions
        .lines()
        .find(|line| line.contains("`LockedHint` Belongs to the Screen Locker"))
        .expect("ADR 2026-12-11 \"`LockedHint` Belongs to the Screen Locker\"");
    for needle in ["#706", "2026-12-11", "Accepted", "SetLockedHint", "LKH1"] {
        assert!(adr.contains(needle), "the ADR must mention {needle}");
    }
}
