//! Rules of the sonar presence integration (GitHub #819 PR 3, ADR 2026-12-19 "Experimental
//! Ultrasonic Sonar Presence Sensing", amendment "PR 3", matrix SPI11–SPI12).
//!
//! No unlock or lock path is reachable from the sonar input: the pure scheduler only answers
//! whether the camera may stay off, the daemon's sonar code names no session call and never
//! produces a camera sample, and the scan path of locked sessions never reads the sonar. The
//! sonar is off by default everywhere; the wire, the fuzz target, the docs, the ADR amendment,
//! the matrix and walkthrough 449 record the design.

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

const ADR_TITLE: &str = "Experimental Ultrasonic Sonar Presence Sensing";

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

/// `rel` without its comment lines.
fn code(rel: &str) -> String {
    read(rel)
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// SPI11: no unlock or lock path from the sonar input, in types and in code.
#[test]
fn test_spi11_no_unlock_or_lock_path_from_the_sonar() {
    let core = code("crates/presence-core/src/sonar.rs");
    for banned in [
        "unlock",
        "request_lock",
        "lock_session",
        "WatchDecision",
        "AbsenceWatch",
        "-> WatchSample",
        "Allow",
    ] {
        assert!(
            !core.contains(banned),
            "presence-core sonar.rs: `{banned}` must not appear"
        );
    }
    let plan = core
        .split("pub enum CameraPlan {")
        .nth(1)
        .and_then(|s| s.split('}').next())
        .expect("CameraPlan");
    let variants: Vec<&str> = plan
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("//"))
        .collect();
    assert_eq!(
        variants,
        vec!["Sample(CameraReason),", "StayOff,"],
        "CameraPlan only says whether the camera samples"
    );
    for rel in [
        "crates/daemon/src/presence/worker/sonar.rs",
        "crates/daemon/src/sonar_report.rs",
    ] {
        let text = code(rel).to_ascii_lowercase();
        for banned in [
            "unlock",
            "request_lock",
            "lock_session",
            "lockedhint",
            "verdict::allow",
            "watchsample::seen",
            "watchsample::missed",
            ".record(now",
        ] {
            assert!(!text.contains(banned), "{rel}: `{banned}` must not appear");
        }
    }
    // The scan path of locked sessions (the only `unlock_session(` caller) never reads the sonar.
    let worker = read("crates/daemon/src/presence/worker.rs");
    let scan_path = worker
        .split("pub async fn tick(")
        .nth(1)
        .expect("PresenceWorker::tick");
    assert!(scan_path.contains("unlock_session("));
    assert!(
        !scan_path.to_ascii_lowercase().contains("sonar"),
        "the tick and the scan path never read the sonar"
    );
    // The absence watch consults it only inside the camera sample, after the due check and
    // every non-camera check (closed lid, camera trust) and right before the camera wakes.
    let watch = read("crates/daemon/src/presence/worker/absence_lock.rs");
    let due = watch.find("watch.sample_due(").expect("due check");
    let sample_fn = watch
        .find("async fn absence_sample(")
        .expect("camera sample");
    let lid = watch
        .find("self.logind.lid_closed()")
        .expect("closed-lid check");
    let trust = watch
        .find(".face_allowed(uid, camera_epoch)")
        .expect("camera trust check");
    let consult = watch.find("link.camera_needed(").expect("sonar consulted");
    let wake = watch.find("wake_camera(").expect("camera wake");
    assert!(due < sample_fn && sample_fn < lid && lid < trust && trust < consult);
    assert!(consult < wake);
    assert_eq!(watch.matches("link.camera_needed(").count(), 1);
    assert!(watch.contains("return Err((SkipReason::SonarCameraOff, true));"));
    // The PAM module never depends on the presence core or sees a sonar report.
    let pam = read("crates/pam/Cargo.toml");
    assert!(!pam.contains("soos-presence-core") && !pam.contains("soos-sonar"));
}

/// SPI11: the sonar is off by default (constant, config, docs) and only with the absence lock.
#[test]
fn test_spi11_sonar_off_by_default() {
    let core = read("crates/presence-core/src/sonar.rs");
    assert!(core.contains("pub const DEFAULT_SONAR_ENABLED: bool = false;"));
    assert!(core.contains("pub const DEFAULT_SONAR_MAX_UNCONFIRMED_S: u64 = 60;"));
    assert!(core.contains("pub const MIN_SONAR_MAX_UNCONFIRMED_S: u64 = 10;"));
    assert!(core.contains("pub const MAX_SONAR_MAX_UNCONFIRMED_S: u64 = 300;"));
    let config = read("crates/daemon/src/config.rs");
    assert!(config.contains("presence_sonar: soos_presence_core::sonar::SonarConfig::default(),"));
    assert!(config.contains("sonar_enabled = true needs [presence] absence_lock"));
    let main = read("crates/daemon/src/main.rs");
    assert!(main.contains("config.presence_sonar.enabled"));
    let daemon = read("Docs/DAEMON.md");
    for needle in ["sonar_enabled", "sonar_max_unconfirmed_s", "never unlocks"] {
        assert!(
            daemon.contains(needle),
            "Docs/DAEMON.md must describe `{needle}`"
        );
    }
}

/// SPI12: wire, fuzz target, docs, ADR amendment, matrix and walkthrough 449.
#[test]
fn test_spi12_wire_docs_adr_matrix_and_walkthrough() {
    let ipc = read("Docs/IPC_PROTOCOL.md");
    for needle in [
        "Sonar Verdict Report",
        "0xA4",
        "SO_PEERCRED",
        "decode_sonar_report",
        "SONAR_MAX_REPORTS_PER_SEC",
    ] {
        assert!(
            ipc.contains(needle),
            "Docs/IPC_PROTOCOL.md must describe `{needle}`"
        );
    }
    assert!(read("crates/protocol/fuzz/Cargo.toml").contains("name = \"decode_sonar_report\""));
    assert!(read("crates/protocol/fuzz/README.md").contains("decode_sonar_report"));
    assert!(read(".github/workflows/fuzz.yml").contains("decode_sonar_report"));
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE) && l.contains("[2026-12-19]"))
        .expect("ADR 2026-12-19 on the ultrasonic sonar");
    let amendment = adr.split("*PR 3 amendment").nth(1).expect("PR 3 amendment");
    for needle in [
        "0xA4",
        "SO_PEERCRED",
        "sonar_enabled",
        "sonar_max_unconfirmed_s",
        "CLOCK_BOOTTIME",
        "SonarCameraOff",
        "never unlocks",
        "camera miss",
        "stale",
        "SPI11",
    ] {
        assert!(
            amendment.contains(needle),
            "the PR 3 amendment must record `{needle}`"
        );
    }
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for row in 1..=12 {
        assert!(
            matrix.contains(&format!("| SPI{row} |")),
            "matrix row SPI{row}"
        );
    }
    for doc in [
        "Docs/SONAR_CRATE.md",
        "Docs/SONAR_HELPER_CRATE.md",
        "Docs/PRESENCE_CORE_CRATE.md",
    ] {
        assert!(read(doc).contains("#819 PR 3"), "{doc} must describe PR 3");
    }
    let found = fs::read_dir(workspace_root().join("AI/walkthroughs"))
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("449_"));
    assert!(found, "walkthrough 449 exists");
}
