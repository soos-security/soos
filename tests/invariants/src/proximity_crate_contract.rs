//! Crate rules of `soos-proximity` (GitHub #682, part of the proximity epic #681; ADR 2026-12-12
//! "BLE Proximity Token Foundation"; matrix PXY12–PXY15; `AGENTS.md` "Crate Granularity").
//!
//! The crate holds the pure logic of the BLE proximity token: `std` only, no I/O, no clock, no
//! logging, `#![forbid(unsafe_code)]`. No crate depends on it yet (the BlueZ adapter and the
//! daemon gate come in later slices), and `soos-pam` never may.
//!
//! Update (second slice of #682, ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store"):
//! only `soos-daemon` (the BlueZ adapter seam and the pairing store) and `soos-admin-cli` (the
//! read-only `proximity status`) now depend on it; `soos-pam` still never may.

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

const CRATE_DIR: &str = "crates/proximity";
const PACKAGE: &str = "soos-proximity";
const DOC: &str = "Docs/PROXIMITY_CRATE.md";
const PROJECT_FACTS: &str = ".agents/skills/dev-workflow/references/project-facts.md";
const ADR_TITLE: &str = "BLE Proximity Token Foundation";
/// The only manifests allowed to name `soos-proximity` (second slice of #682; `soos-gui` since the
/// last code slice of #682, for the runtime status codec and its labels).
const ALLOWED_CONSUMERS: [&str; 3] = [
    "crates/daemon/Cargo.toml",
    "crates/admin-cli/Cargo.toml",
    // The reader of the desktop app, out of `crates/gui` since GitHub #920.
    "crates/gui-onboarding/Cargo.toml",
];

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

/// Code lines of every `.rs` file under the crate's `src/` (comment lines dropped).
fn source_code() -> Vec<(PathBuf, String)> {
    let src = workspace_root().join(CRATE_DIR).join("src");
    let mut out = Vec::new();
    for entry in fs::read_dir(&src).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text: String = fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        out.push((path, text));
    }
    assert!(out.len() >= 4, "the crate has its modules: {out:?}");
    out
}

/// PXY12: workspace member, `#![forbid(unsafe_code)]`, workspace lints, business crate list.
#[test]
fn test_pxy12_crate_registered_and_forbids_unsafe() {
    let root = read("Cargo.toml");
    let members_start = root.find("members = [").expect("members");
    let members_end = members_start + root[members_start..].find(']').expect("members end");
    assert!(
        root[members_start..members_end].contains("\"crates/proximity\""),
        "crates/proximity is a workspace member"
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
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    let invariants = read("tests/invariants/src/lib.rs");
    let list = invariants
        .split("fn test_business_crates_forbid_unsafe_code()")
        .nth(1)
        .and_then(|s| s.split("];").next())
        .expect("business crate list");
    assert!(
        list.contains("\"proximity\""),
        "proximity is in the business crate list"
    );
}

/// PXY13: `std` only, no I/O, no clock, no thread, no async runtime, no D-Bus, no logging or
/// printing of any kind: an address, an RSSI value or a key can never reach a log from here.
#[test]
fn test_pxy13_std_only_no_io_no_logging() {
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    for section in ["dependencies", "build-dependencies"] {
        let entries: Vec<_> = table(&manifest, section)
            .into_iter()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        assert!(
            entries.is_empty(),
            "{PACKAGE} has no [{section}]: {entries:?}"
        );
    }
    assert!(
        !manifest.contains("[target."),
        "no target-specific dependency"
    );
    assert!(!manifest.contains("[features]"), "no feature");
    for (path, text) in source_code() {
        for banned in [
            "std::fs",
            "std::io",
            "std::net",
            "std::os",
            "std::process",
            "std::thread",
            "std::env",
            "std::time",
            "SystemTime",
            "Instant",
            "tokio",
            "zbus",
            "bluer",
            "btleplug",
            "tracing",
            "log::",
            "println!",
            "eprintln!",
            "print!",
            "eprint!",
            "dbg!",
            "unsafe ",
        ] {
            assert!(
                !text.contains(banned),
                "{}: `{banned}` is not allowed in the pure proximity crate",
                path.display()
            );
        }
    }
}

/// PXY14: only `soos-daemon`, `soos-admin-cli` and `soos-gui-onboarding` depend on `soos-proximity`
/// (second slice of #682: the first slice had no consumer; the desktop app joined with the last code
/// slice); `crates/pam` never names it, a D-Bus crate or a
/// Bluetooth crate (the resolved graph is checked by
/// `lexing_contract::test_fil_pam_dependency_graph_has_no_async_runtime`).
#[test]
fn test_pxy14_no_consumer_and_never_pam() {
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
        if rel == format!("{CRATE_DIR}/Cargo.toml") {
            continue;
        }
        if ALLOWED_CONSUMERS.contains(&rel.as_str()) {
            continue;
        }
        let text = fs::read_to_string(&manifest).unwrap();
        assert!(
            !text.contains(PACKAGE),
            "{rel}: only {ALLOWED_CONSUMERS:?} may depend on {PACKAGE} (PXY14)"
        );
    }
    let pam = read("crates/pam/Cargo.toml");
    for forbidden in [PACKAGE, "zbus", "dbus", "bluer", "btleplug", "bluez"] {
        assert!(
            !pam.contains(forbidden),
            "crates/pam/Cargo.toml must not depend on '{forbidden}'"
        );
    }
}

/// PXY15: docs page indexed, ADR recorded, workspace trees, project facts and mock strategy.
#[test]
fn test_pxy15_docs_adr_trees_and_project_facts() {
    let doc = read(DOC);
    for needle in [
        PACKAGE,
        "#![forbid(unsafe_code)]",
        "ProximityMachine",
        "RssiFilter",
        "PairedDevice",
        "ProximityChallenge",
        "Near",
        "Uncertain",
        "Away",
        "never unlocks",
        ADR_TITLE,
    ] {
        assert!(doc.contains(needle), "{DOC} must describe `{needle}`");
    }
    assert!(read("Docs/README.md").contains("PROXIMITY_CRATE.md"));
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .split("\n* **[")
        .find(|entry| entry.contains(ADR_TITLE))
        .expect("AI/DECISIONS.md records the proximity ADR");
    for needle in [
        "#682",
        "relay",
        "never unlocks",
        "fail closed",
        "0600",
        "never logged",
        "soos-daemon",
        "Uncertain",
    ] {
        assert!(
            adr.contains(needle),
            "the proximity ADR must cover `{needle}`"
        );
    }
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        let text = read(tree);
        assert!(
            text.lines()
                .any(|l| l.contains("proximity/") && l.contains(PACKAGE)),
            "{tree} workspace tree must list crates/proximity ({PACKAGE})"
        );
    }
    let facts = read(PROJECT_FACTS);
    assert!(
        facts.lines().any(|l| l.contains("`crates/proximity`")
            && l.contains(&format!("`{PACKAGE}`"))
            && l.contains("#![forbid(unsafe_code)]")),
        "{PROJECT_FACTS} crate table must list crates/proximity"
    );
    assert!(
        read("AI/MOCK_STRATEGY.md").contains(PACKAGE),
        "AI/MOCK_STRATEGY.md describes how the proximity logic is tested without hardware"
    );
}
