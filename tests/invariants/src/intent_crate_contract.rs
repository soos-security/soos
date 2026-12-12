//! Crate rules of `soos-intent` (GitHub #680, ADR 2026-12-12 "Deliberate Eye Gesture as the
//! Presence Intent Signal: Pure State Machine First", matrix DBI14 and DBI15; `AGENTS.md` "Crate
//! Granularity").
//!
//! The crate holds the pure deliberate-gesture state machine of the presence intent signal: `std`
//! only, no I/O, no clock, no logging, no model, `#![forbid(unsafe_code)]`. Its only allowed
//! consumer is the daemon (its presence worker runs the burst); it is registered in the workspace,
//! the docs index, both workspace trees and the project facts.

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

const CRATE_DIR: &str = "crates/intent";
const PACKAGE: &str = "soos-intent";
const DOC: &str = "Docs/INTENT_CRATE.md";
const PROJECT_FACTS: &str = ".agents/skills/dev-workflow/references/project-facts.md";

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

/// Lines of the TOML table `[name]` (up to the next table header).
fn table<'a>(toml: &'a str, name: &str) -> Vec<&'a str> {
    let header = format!("[{name}]");
    toml.lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .collect()
}

/// DBI14: workspace member, business-crate rules (`#![forbid(unsafe_code)]`, workspace lints,
/// listed in `test_business_crates_forbid_unsafe_code`).
#[test]
fn test_dbi14_registered_and_forbids_unsafe() {
    let root = read("Cargo.toml");
    let members_start = root.find("members = [").expect("members");
    let members_end = members_start + root[members_start..].find(']').expect("members end");
    assert!(
        root[members_start..members_end].contains("\"crates/intent\""),
        "crates/intent is a workspace member"
    );
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    assert!(manifest.contains(&format!("name = \"{PACKAGE}\"")));
    assert!(
        table(&manifest, "lints")
            .iter()
            .any(|l| l.trim() == "workspace = true"),
        "[lints] workspace = true"
    );
    let lib = read(&format!("{CRATE_DIR}/src/lib.rs"));
    assert!(
        lib.contains("#![forbid(unsafe_code)]"),
        "soos-intent forbids unsafe code"
    );
    let invariants = read("tests/invariants/src/lib.rs");
    let list = invariants
        .split("fn test_business_crates_forbid_unsafe_code()")
        .nth(1)
        .and_then(|s| s.split("];").next())
        .expect("business crate list");
    assert!(
        list.contains("\"intent\""),
        "intent is in the business crate list"
    );
}

/// DBI14: `std` only (no normal or build dependency) and no I/O, clock, threads, Tokio, ONNX
/// Runtime, logging or printing in the sources (no eye score can leave the crate in a log).
#[test]
fn test_dbi14_std_only_no_io_no_logging() {
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    for section in ["dependencies", "build-dependencies"] {
        let entries: Vec<_> = table(&manifest, section)
            .into_iter()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        assert!(
            entries.is_empty(),
            "soos-intent has no [{section}]: {entries:?}"
        );
    }
    assert!(
        !manifest.contains("[target."),
        "no target-specific dependency"
    );
    let src = workspace_root().join(CRATE_DIR).join("src");
    let mut files = 0;
    for entry in fs::read_dir(&src).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        files += 1;
        let text: String = fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for banned in [
            "std::fs",
            "std::io",
            "std::net",
            "std::process",
            "std::thread",
            "std::env",
            "std::time",
            "Instant",
            "SystemTime",
            "tokio",
            "ort::",
            "tracing",
            "log::",
            "println!",
            "eprintln!",
            "print!",
            "dbg!",
            "unsafe ",
        ] {
            assert!(
                !text.contains(banned),
                "{}: `{banned}` is not allowed in the pure intent crate",
                path.display()
            );
        }
    }
    assert!(files >= 1, "the crate has sources");
}

/// DBI14: no crate other than the daemon (the later presence-worker slice) may depend on
/// `soos-intent`; never the PAM module (the gesture is out of scope on the PAM path).
#[test]
fn test_dbi14_only_the_daemon_may_depend_on_intent() {
    let root = workspace_root();
    let mut manifests = Vec::new();
    for dir in ["crates", "tests"] {
        for entry in fs::read_dir(root.join(dir)).unwrap().flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if manifest.is_file() {
                manifests.push(manifest);
            }
        }
    }
    assert!(manifests.len() >= 10);
    for manifest in manifests {
        let rel = manifest
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        if rel == format!("{CRATE_DIR}/Cargo.toml") || rel == "crates/daemon/Cargo.toml" {
            continue;
        }
        let text = fs::read_to_string(&manifest).unwrap();
        let names_it = text
            .lines()
            .map(str::trim)
            .any(|l| l.starts_with("soos-intent ") || l.starts_with("soos-intent="));
        assert!(
            !names_it,
            "{rel}: only soos-daemon may depend on soos-intent (DBI14)"
        );
    }
}

/// DBI15: the docs page describes the crate, the gestures, the limits and the accessibility
/// statement, and says the gesture is not liveness; it is indexed in `Docs/README.md`; the
/// workspace trees and the project facts list the crate.
#[test]
fn test_dbi15_docs_trees_and_project_facts() {
    let doc = read(DOC);
    for needle in [
        PACKAGE,
        "#![forbid(unsafe_code)]",
        "IntentMachine",
        "PresenceIntent",
        "double_blink",
        "long_close",
        "not an anti-spoofing measure",
        "PAD",
        "Accessibility",
        "password",
        "INTENT_WINDOW_MS",
        "MAX_BURST_FRAMES",
        "MAX_FRAME_GAP_MS",
        "#516",
    ] {
        assert!(doc.contains(needle), "{DOC} must describe `{needle}`");
    }
    assert!(
        read("Docs/README.md").contains("INTENT_CRATE.md"),
        "Docs/README.md indexes {DOC}"
    );
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        let text = read(tree);
        assert!(
            text.lines()
                .any(|l| l.contains("intent/") && l.contains(PACKAGE)),
            "{tree} workspace tree must list crates/intent ({PACKAGE})"
        );
    }
    let facts = read(PROJECT_FACTS);
    assert!(
        facts.lines().any(|l| l.contains("`crates/intent`")
            && l.contains(&format!("`{PACKAGE}`"))
            && l.contains("#![forbid(unsafe_code)]")),
        "{PROJECT_FACTS} crate table must list crates/intent"
    );
}

/// DBI15: the ADR records the gesture, the default, the deferred model choice and the PAM scope.
#[test]
fn test_dbi15_adr_records_the_decisions() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains("Deliberate Eye Gesture as the Presence Intent Signal"))
        .expect("ADR 2026-12-12 on the deliberate eye gesture");
    for needle in [
        "#680",
        "double_blink",
        "long_close",
        "`none`",
        "soos-intent",
        "not an anti-spoofing measure",
        "licence",
        "PAM",
    ] {
        assert!(adr.contains(needle), "the ADR must record `{needle}`");
    }
}

/// DBI23: the eye-state model is pending and never faked: `models/manifest.toml` has no model
/// section for it (so no placeholder digest), only the pending comment; the daemon passes no
/// backend and warns when the gesture is configured without one.
#[test]
fn test_dbi23_eye_state_model_is_pending_never_faked() {
    let manifest = read("models/manifest.toml");
    for line in manifest.lines().map(str::trim) {
        if line.starts_with("[models.") {
            let lower = line.to_ascii_lowercase();
            assert!(
                !lower.contains("eye") && !lower.contains("blink"),
                "an eye-state model entry lands only with a verified model: {line}"
            );
        }
    }
    assert!(
        manifest.contains("Pending: eye-state model of the presence intent gesture (GitHub #680"),
        "models/manifest.toml records the pending eye-state model"
    );
    assert!(manifest.contains("a placeholder digest is never written here"));
    let main = read("crates/daemon/src/main.rs");
    assert!(
        main.contains(".with_intent(config.presence_intent.gesture(), None)"),
        "soos-daemon passes no eye-state backend until the model ships"
    );
    assert!(
        main.contains("presence_intent is set but no eye-state model is installed yet"),
        "soos-daemon warns at start-up"
    );
}

/// DBI23: the burst module and the worker log no eye value, crop, embedding, similarity or
/// template: every `tracing` call of the burst names none of them, and the worker's intent
/// notice logs the outcome enum only.
#[test]
fn test_dbi23_intent_burst_logs_no_values() {
    let burst = read("crates/daemon/src/intent_burst.rs");
    let code: Vec<&str> = burst
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect();
    let code = code.join("\n");
    for banned in ["println!", "eprintln!", "print!", "dbg!", "info!"] {
        assert!(
            !code.contains(banned),
            "intent_burst.rs must not use {banned}"
        );
    }
    let mut calls = 0;
    for (start, _) in code.match_indices(['w', 'd']) {
        let rest = &code[start..];
        if !(rest.starts_with("warn!(") || rest.starts_with("debug!(")) {
            continue;
        }
        calls += 1;
        let call = &rest[..rest.find(");").expect("end of the tracing call")];
        for field in [
            "eyes",
            "left",
            "right",
            "similarity",
            "embedding",
            "template",
            "aligned",
            "frame",
            "score",
        ] {
            assert!(
                !call.contains(field),
                "intent_burst.rs logs `{field}`: {call}"
            );
        }
    }
    assert!(calls >= 3, "the burst's tracing calls were found");
    let worker = read("crates/daemon/src/presence/worker.rs");
    let notice = worker
        .split("fn note_intent(")
        .nth(1)
        .and_then(|s| s.split("\n    }\n").next())
        .expect("note_intent");
    assert!(notice.contains("outcome = ?outcome"));
    for field in ["eye", "score", "left", "right"] {
        assert!(
            !notice.to_ascii_lowercase().contains(field),
            "note_intent logs `{field}`"
        );
    }
}

/// DBI23: the docs and the ADR amendment record the owner decisions of 2026-12-12, the pending
/// model, the fail-closed default, the lock-screen prompt and the PAM scope.
#[test]
fn test_dbi23_docs_and_adr_amendment() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains("Double Blink Wired Behind an Eye-State Trait (amends"))
        .expect("ADR amendment 2026-12-12 on the double blink");
    for needle in [
        "#680",
        "owner decisions of 2026-12-12",
        "double blink",
        "`presence_intent = \"none\"`",
        "1 to 4 MB",
        "never a placeholder digest",
        "#554",
        "Aborted(ModelUnavailable)",
        "AwaitingIntent",
        "not an anti-spoofing measure",
        "PAM path out of scope",
        "Latency budget impact",
    ] {
        assert!(
            adr.contains(needle),
            "the ADR amendment must record `{needle}`"
        );
    }
    let doc = read(DOC);
    for needle in ["walkthrough 402", "**Pending**", "decisions of 2026-12-12"] {
        assert!(doc.contains(needle), "{DOC} must record `{needle}`");
    }
    let daemon = read("Docs/DAEMON.md");
    for needle in [
        "### 6.5 Double-Blink Intent Gesture (GitHub #680)",
        "`presence_intent`",
        "INTENT_BURST_BUDGET_MS",
        "not an anti-spoofing",
        "Accessibility",
    ] {
        assert!(
            daemon.contains(needle),
            "Docs/DAEMON.md must describe `{needle}`"
        );
    }
    let ipc = read("Docs/IPC_PROTOCOL.md");
    assert!(ipc.contains("**Intent prompt**") && ipc.contains("**Old readers.**"));
    assert!(read("Docs/INFERENCE_ORT_CRATE.md").contains("### `EyeStateEstimator` Trait"));
    assert!(read("AI/MOCK_STRATEGY.md").contains("MockEyeStateEstimator"));
    assert!(workspace_root()
        .join("AI/walkthroughs/402_presence_double_blink_intent.md")
        .is_file());
}
