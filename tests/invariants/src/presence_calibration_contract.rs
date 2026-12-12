//! Calibration helper of the presence face distance gate (GitHub #766; ADR 2026-12-12
//! "Presence Face Distance Calibration Helper"; matrix PCAL13-PCAL15).
//!
//! - PCAL13: the bounds and default the helper suggests within are the daemon's own
//!   `[presence] min_face_ratio` bounds and default;
//! - PCAL14: the helper logs, prints and writes nothing itself (no face size can leak from
//!   it, and `daemon.toml` is never written);
//! - PCAL15: the operator docs, the ADR and the walkthrough describe the command.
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

/// Literal value of `pub const <name>: f32 = <value>;` in `source`.
fn f32_const(source: &str, name: &str) -> String {
    let needle = format!("pub const {name}: f32 = ");
    let start = source
        .find(&needle)
        .unwrap_or_else(|| panic!("constant {name} not found"))
        + needle.len();
    let end = start + source[start..].find(';').expect("end of constant");
    source[start..end].trim().to_string()
}

const CALIBRATION: &str = "crates/enrollment-cli/src/distance_calibration.rs";
const DAEMON_PRESENCE_CONFIG: &str = "crates/daemon/src/presence/config.rs";

#[test]
fn test_pcal13_calibration_bounds_mirror_the_daemon() {
    let calibration = read(CALIBRATION);
    let daemon = read(DAEMON_PRESENCE_CONFIG);
    for (ours, theirs) in [
        (
            "CALIBRATION_MIN_FACE_RATIO_FLOOR",
            "MIN_PRESENCE_MIN_FACE_RATIO",
        ),
        (
            "CALIBRATION_MIN_FACE_RATIO_CEILING",
            "MAX_PRESENCE_MIN_FACE_RATIO",
        ),
        (
            "DAEMON_DEFAULT_MIN_FACE_RATIO",
            "DEFAULT_PRESENCE_MIN_FACE_RATIO",
        ),
    ] {
        let a: f32 = f32_const(&calibration, ours).parse().expect(ours);
        let b: f32 = f32_const(&daemon, theirs).parse().expect(theirs);
        assert!(
            (a - b).abs() < f32::EPSILON,
            "{ours} ({a}) must equal soos-daemon {theirs} ({b})"
        );
    }
}

#[test]
fn test_pcal14_calibration_logs_prints_and_writes_nothing() {
    let calibration = read(CALIBRATION);
    let code: String = calibration
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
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
        "write!",
    ] {
        assert!(
            !code.contains(forbidden),
            "{CALIBRATION} must not use `{forbidden}` (GitHub #766: no face size may leave it)"
        );
    }

    let service = read("crates/enrollment-cli/src/service.rs");
    let start = service
        .find("pub fn calibrate_distance(")
        .expect("calibrate_distance");
    let body = &service[start..];
    let end = body.find("\n    }\n").expect("end of calibrate_distance");
    let body = &body[..end];
    for forbidden in [
        "println!",
        "eprintln!",
        "log::",
        "tracing::",
        "write_debug_report",
        "fs::",
    ] {
        assert!(
            !body.contains(forbidden),
            "calibrate_distance must not use `{forbidden}`"
        );
    }
    assert!(
        body.contains("Zeroizing::new"),
        "the RGB copy of each frame is zeroized"
    );
}

#[test]
fn test_pcal15_docs_adr_and_walkthrough() {
    let enroll_doc = read("Docs/ENROLLMENT_CLI.md");
    assert!(
        enroll_doc.contains("presence calibrate-distance"),
        "Docs/ENROLLMENT_CLI.md documents the command"
    );
    let daemon_doc = read("Docs/DAEMON.md");
    assert!(
        daemon_doc.contains("soos-enroll presence calibrate-distance"),
        "Docs/DAEMON.md points `min_face_ratio` at the helper"
    );
    let decisions = read("AI/DECISIONS.md");
    assert!(
        decisions.contains("Presence Face Distance Calibration Helper"),
        "AI/DECISIONS.md records the ADR"
    );
    read("AI/walkthroughs/371_presence_distance_calibration.md");
}
