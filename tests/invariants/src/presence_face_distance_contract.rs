//! Presence face distance gate (GitHub #685; ADR 2026-12-12 "Presence Face Distance Gate";
//! matrix PFD13-PFD16).
//!
//! - PFD13: only the presence worker applies the minimum face ratio; the PAM dispatcher always
//!   passes the off value;
//! - PFD14: `soos-daemon` wires `[presence] min_face_ratio` into the worker;
//! - PFD15: the refusal carries no value and the consensus logs nothing per capture for it;
//! - PFD16: the operator docs say what the gate protects against and what it does not, and
//!   the ADR records the decision.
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

#[test]
fn test_pfd13_only_the_presence_worker_applies_the_minimum_face_ratio() {
    let dispatcher = read("crates/daemon/src/dispatcher.rs");
    let mentions: Vec<&str> = dispatcher
        .lines()
        .filter(|l| l.contains("min_face_ratio"))
        .collect();
    assert_eq!(
        mentions,
        vec!["                min_face_ratio: soos_vision::MIN_FACE_RATIO_OFF,"],
        "the PAM path always passes the off value of the presence face distance gate"
    );
    let worker = read("crates/daemon/src/presence/worker.rs");
    assert!(
        worker.contains("min_face_ratio: self.min_face_ratio,"),
        "the presence scan passes its configured ratio to the consensus"
    );
    let consensus = read("crates/daemon/src/consensus.rs");
    assert!(
        consensus.contains(".process_frame_with_min_face_ratio(&job_frame, min_face_ratio)"),
        "the consensus passes the ratio to the vision pipeline"
    );
}

#[test]
fn test_pfd14_daemon_wires_the_configured_ratio_into_the_worker() {
    let main = read("crates/daemon/src/main.rs");
    assert!(
        main.contains(".with_min_face_ratio(config.presence_face_distance.min_face_ratio)"),
        "soos-daemon must hand `[presence] min_face_ratio` to the presence worker"
    );
}

#[test]
fn test_pfd15_the_refusal_carries_no_value_and_is_not_logged_per_capture() {
    let error = read("crates/vision/src/error.rs");
    assert!(
        error.contains("    FaceTooFar,\n"),
        "`VisionError::FaceTooFar` is a unit variant: no face size or ratio can reach a log"
    );
    let consensus = read("crates/daemon/src/consensus.rs");
    let start = consensus
        .find("Err(soos_vision::VisionError::FaceTooFar) => {")
        .expect("the consensus maps FaceTooFar explicitly");
    let arm = &consensus[start..];
    let end = arm
        .find("\n                            }")
        .expect("end of the arm");
    let arm = &arm[..end];
    for macro_name in ["trace!", "debug!", "info!", "warn!", "error!"] {
        assert!(
            !arm.contains(macro_name),
            "the FaceTooFar arm logs nothing per capture: {arm}"
        );
    }
    assert!(
        arm.contains("FrameEvaluation::no_face()"),
        "a far face is an unusable capture, never a pass or a veto: {arm}"
    );
}

#[test]
fn test_pfd16_docs_and_adr_record_the_gate() {
    let daemon = read("Docs/DAEMON.md");
    for needle in [
        "`min_face_ratio`",
        "min_face_ratio = 0.10",
        "**Face distance gate (GitHub #685)**",
        "**What it protects against**",
        "**What it does not**",
        "never applies the gate",
    ] {
        assert!(
            daemon.contains(needle),
            "Docs/DAEMON.md must contain `{needle}`"
        );
    }
    let vision = read("Docs/VISION_CRATE.md");
    for needle in [
        "FaceDistanceBand",
        "process_frame_with_min_face_ratio",
        "**What it does not**",
    ] {
        assert!(
            vision.contains(needle),
            "Docs/VISION_CRATE.md must contain `{needle}`"
        );
    }
    let decisions = read("AI/DECISIONS.md");
    assert!(
        decisions.contains("Presence Face Distance Gate (GitHub #685"),
        "AI/DECISIONS.md records the ADR"
    );
}
