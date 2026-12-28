//! Crate rules of `soos-scene` (GitHub #920, ADR 2026-12-25, matrix DUI20 to DUI25; architect spec
//! `AI/architect_spec_desktop_interface.md` section 2; `AGENTS.md` "Crate Granularity").
//!
//! The crate holds the pure drawings of the desktop interface: `std` only, no I/O, no clock, no egui,
//! `#![forbid(unsafe_code)]`, only `soos-gui` depends on it, and it is registered in the workspace, the
//! docs index, both workspace trees and the project facts.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::PathBuf;

const CRATE_DIR: &str = "crates/scene";
const PACKAGE: &str = "soos-scene";
const DOC: &str = "Docs/SCENE_CRATE.md";
const PROJECT_FACTS: &str = ".agents/skills/dev-workflow/references/project-facts.md";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Lines of the TOML table `[name]` (up to the next table header), without comments.
fn table<'a>(toml: &'a str, name: &str) -> Vec<&'a str> {
    let header = format!("[{name}]");
    toml.lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// DUI20: workspace member and versioned `[workspace.dependencies]` entry (`wildcards = "deny"`).
#[test]
fn test_dui20_scene_is_registered_in_the_workspace() {
    let root = read("Cargo.toml");
    let members = root.split("members = [").nth(1).expect("members");
    let members = members.split(']').next().expect("members end");
    assert!(members.contains("\"crates/scene\""), "a workspace member");
    assert!(
        table(&root, "workspace.dependencies").iter().any(|l| {
            l.starts_with("soos-scene ")
                && l.contains("path = \"crates/scene\"")
                && l.contains("version = \"0.1.0\"")
        }),
        "[workspace.dependencies] names soos-scene with its path and version"
    );
    assert!(read("crates/scene/Cargo.toml").contains("name = \"soos-scene\""));
}

/// DUI21: business-crate rules: unsafe code forbidden, workspace lints, listed with the others.
#[test]
fn test_dui21_scene_forbids_unsafe_and_uses_workspace_lints() {
    assert!(read("crates/scene/src/lib.rs").contains("#![forbid(unsafe_code)]"));
    assert!(table(&read("crates/scene/Cargo.toml"), "lints").contains(&"workspace = true"));
    let invariants = read("tests/invariants/src/lib.rs");
    let list = invariants
        .split("fn test_business_crates_forbid_unsafe_code()")
        .nth(1)
        .and_then(|s| s.split("];").next())
        .expect("business crate list");
    assert!(list.contains("\"scene\""), "in the list of business crates");
}

/// DUI22: `std` only, and nothing in it reads a clock, a file, the network, the environment or a
/// random number, prints, starts a thread or knows egui: the same numbers give the same drawing.
#[test]
fn test_dui22_scene_is_std_only_and_pure() {
    let manifest = read("crates/scene/Cargo.toml");
    for section in ["dependencies", "build-dependencies", "dev-dependencies"] {
        let entries = table(&manifest, section);
        assert!(entries.is_empty(), "no [{section}]: {entries:?}");
    }
    assert!(
        !manifest.contains("[target."),
        "no target-specific dependency"
    );
    let mut files = 0;
    for entry in fs::read_dir(workspace_root().join("crates/scene/src"))
        .unwrap()
        .flatten()
    {
        let path = entry.path();
        assert!(path.is_file(), "{}: one flat folder", path.display());
        files += 1;
        // Code only: a comment may name what the crate does not use.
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
            "egui",
            "tracing",
            "println!",
            "dbg!",
            "unsafe ",
        ] {
            assert!(
                !text.contains(banned),
                "{}: `{banned}` in the pure drawings",
                path.display()
            );
        }
    }
    assert!(files >= 8, "one file per drawing");
}

/// DUI23: only `soos-gui` depends on it: never PAM, the daemon or the companion.
#[test]
fn test_dui23_only_the_gui_depends_on_scene() {
    let root = workspace_root();
    let mut manifests = 0;
    for dir in ["crates", "tests"] {
        for entry in fs::read_dir(root.join(dir)).unwrap().flatten() {
            let Ok(text) = fs::read_to_string(entry.path().join("Cargo.toml")) else {
                continue;
            };
            manifests += 1;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == "scene" {
                continue;
            }
            let uses = text
                .lines()
                .map(str::trim)
                .any(|l| l.starts_with("soos-scene ") || l.starts_with("soos-scene="));
            assert_eq!(uses, name == "gui", "{dir}/{name}");
        }
    }
    assert!(manifests >= 10);
}

/// DUI24: the page of the crate names what it offers and is indexed.
#[test]
fn test_dui24_scene_is_documented() {
    let doc = read(DOC);
    for needle in [
        PACKAGE,
        "#![forbid(unsafe_code)]",
        "Docs/UI_DESIGN.md",
        "desktop_interface_prototype.html",
        "Bands",
        "Glass",
        "Opening",
        "Pipes",
        "tube",
        "Horizon",
        "Avatar",
        "head.bin",
        "head.mjs",
        "soos-gui",
    ] {
        assert!(doc.contains(needle), "{DOC} must describe `{needle}`");
    }
    assert!(read("Docs/README.md").contains("SCENE_CRATE.md"));
    assert!(read("Docs/README.md").contains("UI_DESIGN.md"));
}

/// DUI25: both workspace trees and the crate table of the project facts list it.
#[test]
fn test_dui25_trees_and_project_facts_list_scene() {
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        assert!(
            read(tree)
                .lines()
                .any(|l| l.contains("── scene/") && l.contains(PACKAGE)),
            "{tree} must list {CRATE_DIR} ({PACKAGE})"
        );
    }
    assert!(
        read(PROJECT_FACTS)
            .lines()
            .any(|l| l.contains("`crates/scene`")
                && l.contains("`soos-scene`")
                && l.contains("#![forbid(unsafe_code)]")),
        "{PROJECT_FACTS} must list {CRATE_DIR}"
    );
}
