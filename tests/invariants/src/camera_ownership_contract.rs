//! Camera ownership wording (security review 2026-11-10 finding PLOC-02, GitHub #565, matrix
//! rows COW1-COW4 and COW8; owner decisions of 2026-12-10 Q1 a, Q2 a, Q4 a, Q5 a).
//!
//! Nothing outside the daemon's own cgroup stops another seat user (systemd `uaccess` ACL) or a
//! member of the `video` group from opening the camera: the daemon holds it exclusively only
//! while it streams, and releases it on auto-standby. The living documents must say so instead
//! of claiming sole ownership of `/dev/video*`, and a resume from auto-standby refused with
//! `EBUSY` is reported in the journal.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const ADR_TITLE: &str =
    "[2026-12-11] The Daemon Holds the Camera Exclusively Only While It Streams";

/// Unqualified sole-ownership claims removed by GitHub #565.
const FORBIDDEN_CLAIMS: [&str; 5] = [
    "sole owner of `/dev/video*`",
    "Root daemon is the exclusive owner of `/dev/video*`.",
    "Exclusive owner of /dev/video*",
    "Only `soos-daemon` opens `/dev/video*`.",
    "the root daemon must be the only owner of the device",
];

/// Living documents that stated the claim.
const LIVING_DOCS: [&str; 5] = [
    "AGENTS.md",
    "AI/ARCHITECTURE.md",
    "Docs/CAMERA_V4L_CRATE.md",
    "Docs/SECURITY_AND_QUALITY_GUIDELINES.md",
    "Docs/DAEMON.md",
];

const SUPERVISOR_RS: &str = "crates/camera-v4l/src/v4l_impl.rs";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    let path = workspace_root().join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Production part of a Rust source (before the first `#[cfg(test)]`).
fn production_code(source: &str) -> &str {
    source
        .find("#[cfg(test)]")
        .map_or(source, |pos| &source[..pos])
}

/// The line of `text` that contains `marker`.
fn line_with<'a>(text: &'a str, marker: &str, what: &str) -> &'a str {
    text.lines()
        .find(|line| line.contains(marker))
        .unwrap_or_else(|| panic!("{what}: no line contains {marker:?}"))
}

/// COW1: no living document claims unqualified sole ownership of `/dev/video*`.
#[test]
fn test_cow_living_docs_no_longer_claim_sole_camera_ownership() {
    for doc in LIVING_DOCS {
        let text = read(doc);
        for claim in FORBIDDEN_CLAIMS {
            assert!(
                !text.contains(claim),
                "{doc} still claims {claim:?} (GitHub #565: other seat users and `video` \
                 members can open the camera while the daemon does not stream)"
            );
        }
    }
    let supervisor = read(SUPERVISOR_RS);
    assert!(
        !production_code(&supervisor).contains(FORBIDDEN_CLAIMS[4]),
        "{SUPERVISOR_RS} still logs that the daemon must be the only owner"
    );
}

/// COW2: `AGENTS.md` and `AI/ARCHITECTURE.md` state the scoped rule and cite the ADR.
#[test]
fn test_cow_agents_and_architecture_state_the_scoped_rule() {
    let agents = read("AGENTS.md");
    let camera = line_with(&agents, "- **Camera**:", "AGENTS.md immutable decisions");
    for needle in [
        "exclusively only while it streams",
        "uaccess",
        "`video` group",
        "GitHub #565",
        "`v4l` crate in production, not `nokhwa`",
    ] {
        assert!(
            camera.contains(needle),
            "AGENTS.md Camera line must mention {needle:?}"
        );
    }

    let architecture = read("AI/ARCHITECTURE.md");
    let row = line_with(
        &architecture,
        "| Privileged Daemon |",
        "AI/ARCHITECTURE.md key choices",
    );
    for needle in ["exclusively while it streams", "GitHub #565"] {
        assert!(
            row.contains(needle),
            "AI/ARCHITECTURE.md Privileged Daemon row must mention {needle:?}"
        );
    }
}

/// COW3: the ADR records the rewording and the decisions taken.
#[test]
fn test_cow_adr_records_the_rewording() {
    let decisions = read("AI/DECISIONS.md");
    let adr = line_with(&decisions, ADR_TITLE, "AI/DECISIONS.md");
    for needle in [
        "GitHub #565",
        "PLOC-02",
        "uaccess",
        "EBUSY",
        "/proc",
        "no udev rule",
        "Q1 a",
    ] {
        assert!(adr.contains(needle), "ADR must mention {needle:?}");
    }
}

/// COW4: `Docs/DAEMON.md` documents the residual and the journal warning.
#[test]
fn test_cow_daemon_doc_documents_foreign_camera_holders() {
    let daemon = read("Docs/DAEMON.md");
    let start = daemon
        .find("Camera Ownership and Foreign Holders")
        .expect("Docs/DAEMON.md must have a 'Camera Ownership and Foreign Holders' section");
    let rest = &daemon[start..];
    let section = rest.find("\n#").map_or(rest, |end| &rest[..end]);
    for needle in [
        "GitHub #565",
        "uaccess",
        "`video` group",
        "EBUSY",
        "auto-standby",
        "fail closed",
        "password",
        "journal",
    ] {
        assert!(
            section.contains(needle),
            "Docs/DAEMON.md camera ownership section must mention {needle:?}"
        );
    }
}

/// COW8: the supervisor builds every `EBUSY` line through `device_busy_warning` with the
/// standby resume context.
#[test]
fn test_cow_supervisor_reports_busy_resume_through_the_helper() {
    let source = read(SUPERVISOR_RS);
    let production = production_code(&source);
    assert!(
        production.contains("fn device_busy_warning("),
        "{SUPERVISOR_RS} must define device_busy_warning"
    );
    assert!(
        production.contains("device_busy_warning(") && production.contains("busy_after_standby("),
        "{SUPERVISOR_RS} supervise must log EBUSY through device_busy_warning with the resume \
         context"
    );
    assert!(
        !production.contains("/proc/"),
        "{SUPERVISOR_RS} must not scan /proc for the holder (owner decision Q4 a)"
    );
}
