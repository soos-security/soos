//! Crate rules of `soos-brand-reveal` (GitHub #709 PR 2, ADR 2026-12-07, matrix BRV7; architect
//! spec `AI/architect_spec_brand_reveal.md` 2.1 "Registration (F14)" and 2.4 N1; `AGENTS.md`
//! "Crate Granularity").
//!
//! The crate holds the pure timeline and geometry of the start-up brand reveal: `std` only, no I/O,
//! no Tokio, no egui, `#![forbid(unsafe_code)]`, only `soos-gui` depends on it, and it is
//! registered in the workspace, the docs index, both workspace trees and the project facts.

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

const CRATE_DIR: &str = "crates/brand-reveal";
const PACKAGE: &str = "soos-brand-reveal";
const DOC: &str = "Docs/BRAND_REVEAL_CRATE.md";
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

/// BRV7 / N1: workspace member and versioned `[workspace.dependencies]` entry (`wildcards = "deny"`).
#[test]
fn test_brv7_crate_registered_in_the_workspace() {
    let root = read("Cargo.toml");
    let members_start = root.find("members = [").expect("members");
    let members_end = members_start + root[members_start..].find(']').expect("members end");
    assert!(
        root[members_start..members_end].contains("\"crates/brand-reveal\""),
        "crates/brand-reveal is a workspace member"
    );
    let deps = table(&root, "workspace.dependencies");
    assert!(
        deps.iter().any(|l| {
            let l = l.trim();
            l.starts_with("soos-brand-reveal ")
                && l.contains("path = \"crates/brand-reveal\"")
                && l.contains("version = \"0.1.0\"")
        }),
        "[workspace.dependencies] soos-brand-reveal = {{ path = \"crates/brand-reveal\", version = \"0.1.0\" }} (N1)"
    );
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    assert!(manifest.contains(&format!("name = \"{PACKAGE}\"")));
}

/// BRV7: business-crate rules: `#![forbid(unsafe_code)]`, workspace lints, listed among the
/// business crates of `test_business_crates_forbid_unsafe_code`.
#[test]
fn test_brv7_forbids_unsafe_and_uses_workspace_lints() {
    let lib = read(&format!("{CRATE_DIR}/src/lib.rs"));
    assert!(
        lib.contains("#![forbid(unsafe_code)]"),
        "soos-brand-reveal forbids unsafe code"
    );
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    assert!(
        table(&manifest, "lints")
            .iter()
            .any(|l| l.trim() == "workspace = true"),
        "[lints] workspace = true"
    );
    let invariants = read("tests/invariants/src/lib.rs");
    let list = invariants
        .split("fn test_business_crates_forbid_unsafe_code()")
        .nth(1)
        .and_then(|s| s.split("];").next())
        .expect("business crate list");
    assert!(
        list.contains("\"brand-reveal\""),
        "brand-reveal is in the business crate list"
    );
}

/// BRV7: `std` only (no dependency of any kind) and no I/O, Tokio, egui, threads or printing.
#[test]
fn test_brv7_std_only_no_io() {
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    for section in ["dependencies", "build-dependencies"] {
        let entries: Vec<_> = table(&manifest, section)
            .into_iter()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        assert!(
            entries.is_empty(),
            "soos-brand-reveal has no [{section}]: {entries:?}"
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
        // Code only: comment lines (`//`, `//!`, `///`) may name what the crate does not use.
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
            "tokio",
            "egui",
            "println!",
            "eprintln!",
            "dbg!",
            "unsafe ",
        ] {
            assert!(
                !text.contains(banned),
                "{}: `{banned}` is not allowed in the pure brand-reveal crate",
                path.display()
            );
        }
    }
    assert!(files >= 1, "the crate has sources");
}

/// BRV7: only `soos-gui` depends on `soos-brand-reveal` (never PAM, the daemon or the companion).
#[test]
fn test_brv7_only_gui_depends_on_brand_reveal() {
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
        let text = fs::read_to_string(&manifest).unwrap();
        let names_it = text
            .lines()
            .map(str::trim)
            .any(|l| l.starts_with("soos-brand-reveal ") || l.starts_with("soos-brand-reveal="));
        assert_eq!(
            names_it,
            rel == "crates/gui/Cargo.toml",
            "{rel}: only soos-gui depends on soos-brand-reveal (BRV7)"
        );
    }
}

/// BRV7: `Docs/BRAND_REVEAL_CRATE.md` describes the crate and is indexed in `Docs/README.md`.
#[test]
fn test_brv7_docs_page_exists_and_is_indexed() {
    assert!(
        workspace_root().join(DOC).is_file(),
        "{DOC} must exist (AGENTS.md crate granularity)"
    );
    let doc = read(DOC);
    for needle in [
        PACKAGE,
        "#![forbid(unsafe_code)]",
        "Docs/UI_MOTION.md",
        "brand_reveal_prototype.html",
        "Reveal",
        "RevealFrame",
        "frame_at",
        "block_settle",
        "depth_scale",
        "flatten",
        "trail",
        "blade_radius",
        "star_ring",
        "soos-gui",
    ] {
        assert!(doc.contains(needle), "{DOC} must describe `{needle}`");
    }
    assert!(
        read("Docs/README.md").contains("BRAND_REVEAL_CRATE.md"),
        "Docs/README.md indexes {DOC}"
    );
}

/// BRV7: the workspace trees of `AGENTS.md` and `AI/ARCHITECTURE.md` and the crate table of the
/// project facts list the crate.
#[test]
fn test_brv7_workspace_trees_and_project_facts_list_the_crate() {
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        let text = read(tree);
        assert!(
            text.lines()
                .any(|l| l.contains("brand-reveal/") && l.contains(PACKAGE)),
            "{tree} workspace tree must list crates/brand-reveal ({PACKAGE})"
        );
    }
    let facts = read(PROJECT_FACTS);
    assert!(
        facts.lines().any(|l| l.contains("`crates/brand-reveal`")
            && l.contains(&format!("`{PACKAGE}`"))
            && l.contains("#![forbid(unsafe_code)]")),
        "{PROJECT_FACTS} crate table must list crates/brand-reveal"
    );
}
