//! Crate rules of `soos-setup-tui`, the setup wizard engine (GitHub #707 first slice, ADR
//! 2026-12-12 "Setup Wizard Crate Drives `scripts/setup.sh` (First Slice)", matrix STW12;
//! architect spec `AI/architect_spec_setup_wizard.md`; `AGENTS.md` "Crate Granularity").
//!
//! The crate is its own crate (it never grows `admin-cli`), forbids unsafe code in the library
//! and the binary, has no heavy dependency (no Tokio, egui, `ort`, zbus, no soos crate), runs
//! no shell, no `sudo` and no `systemctl` itself, no other crate depends on it, and every
//! `scripts/setup.sh` option it emits is one that `setup.sh` parses (drift guard).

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

const CRATE_DIR: &str = "crates/setup-tui";
const PACKAGE: &str = "soos-setup-tui";
const DOC: &str = "Docs/SETUP_TUI_CRATE.md";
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

/// Code lines of every `.rs` file of the crate's `src/` (comment lines dropped).
fn src_code() -> Vec<(String, String)> {
    let src = workspace_root().join(CRATE_DIR).join("src");
    let mut out = Vec::new();
    for entry in fs::read_dir(&src).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let code: String = fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        out.push((path.display().to_string(), code));
    }
    out
}

/// STW12: workspace member, own package and binary, workspace lints, business crate.
#[test]
fn test_stw12_crate_registered_and_forbids_unsafe() {
    let root = read("Cargo.toml");
    let members_start = root.find("members = [").expect("members");
    let members_end = members_start + root[members_start..].find(']').expect("members end");
    assert!(
        root[members_start..members_end].contains("\"crates/setup-tui\""),
        "crates/setup-tui is a workspace member"
    );
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    assert!(manifest.contains(&format!("name = \"{PACKAGE}\"")));
    assert!(
        manifest.contains("name = \"soos-setup\""),
        "binary soos-setup"
    );
    assert!(
        table(&manifest, "lints")
            .iter()
            .any(|l| l.trim() == "workspace = true"),
        "[lints] workspace = true"
    );
    for file in ["src/lib.rs", "src/main.rs"] {
        assert!(
            read(&format!("{CRATE_DIR}/{file}")).contains("#![forbid(unsafe_code)]"),
            "{CRATE_DIR}/{file} forbids unsafe code"
        );
    }
    let invariants = read("tests/invariants/src/lib.rs");
    let list = invariants
        .split("fn test_business_crates_forbid_unsafe_code()")
        .nth(1)
        .and_then(|s| s.split("];").next())
        .expect("business crate list");
    assert!(
        list.contains("\"setup-tui\""),
        "setup-tui is in the business crate list"
    );
}

/// STW12: light dependencies only (`serde`, `toml`, `thiserror`, and `ratatui` and `signal-hook`
/// for the full-screen front end, ADR 2026-12-12 "Setup Wizard Full-Screen Front End With
/// ratatui"); no shell, sudo or systemctl
/// in the code; no `unwrap`/`expect`/`panic!` outside tests.
#[test]
fn test_stw12_light_dependencies_no_shell_no_privilege() {
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    let deps: Vec<String> = table(&manifest, "dependencies")
        .into_iter()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split([' ', '=']).next().unwrap_or("").to_string())
        .collect();
    assert_eq!(
        deps,
        ["serde", "toml", "thiserror", "ratatui", "signal-hook"],
        "{deps:?}"
    );
    assert!(
        !manifest.contains("[target."),
        "no target-specific dependency"
    );
    assert!(table(&manifest, "build-dependencies").is_empty());

    let files = src_code();
    assert!(files.len() >= 7, "lib, main and the five modules");
    for (path, code) in files {
        for banned in [
            "\"sh\"",
            "\"bash\"",
            "\"/bin/sh\"",
            "\"-c\"",
            "\"sudo\"",
            "\"pkexec\"",
            "\"run0\"",
            "\"systemctl\"",
            "\"tailscale\"",
            "/etc/pam.d",
            "unsafe ",
            "tokio",
            "egui",
            ".unwrap()",
            ".expect(",
            "panic!(",
        ] {
            let scope = code.split("#[cfg(test)]").next().unwrap_or("");
            assert!(
                !scope.contains(banned),
                "{path}: `{banned}` is not allowed in soos-setup-tui (STW12)"
            );
        }
    }
}

/// STW12: no other crate depends on `soos-setup-tui`.
#[test]
fn test_stw12_no_crate_depends_on_the_wizard() {
    let root = workspace_root();
    let mut manifests = vec![root.join("Cargo.toml")];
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
        let rel = manifest.strip_prefix(&root).unwrap().display().to_string();
        if rel == format!("{CRATE_DIR}/Cargo.toml") {
            continue;
        }
        let text = fs::read_to_string(&manifest).unwrap();
        assert!(
            !text
                .lines()
                .map(str::trim)
                .any(|l| l.starts_with("soos-setup-tui ") || l.starts_with("soos-setup-tui=")),
            "{rel}: no crate depends on soos-setup-tui (STW12)"
        );
    }
}

/// STW12 drift guard: every option the wizard emits is a `case` label that `scripts/setup.sh`
/// parses, and the wizard never emits an internal option of the system phase.
#[test]
fn test_stw12_every_emitted_option_is_parsed_by_setup_sh() {
    let command = read(&format!("{CRATE_DIR}/src/command.rs"));
    let mut emitted = Vec::new();
    for piece in command.split('"').skip(1).step_by(2) {
        if piece.starts_with("--") && piece.len() > 2 && !piece.contains(' ') {
            emitted.push(piece.to_string());
        }
    }
    emitted.sort();
    emitted.dedup();
    assert!(
        emitted.len() >= 16,
        "the wizard emits its options: {emitted:?}"
    );
    let setup = read("scripts/setup.sh");
    let labels: Vec<&str> = setup
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("--") || l.starts_with("-y|--yes"))
        .filter_map(|l| l.strip_suffix(')'))
        .flat_map(|l| l.split('|'))
        .collect();
    for option in &emitted {
        assert!(
            labels.contains(&option.as_str()),
            "setup.sh does not parse {option} (STW12)"
        );
        for internal in [
            "--system-phase",
            "--artifact-dir",
            "--local-seat",
            "--push-sender",
        ] {
            assert_ne!(option, internal, "the wizard never emits {internal}");
        }
    }
}

/// STW12: docs page indexed; workspace trees and project facts list the crate.
#[test]
fn test_stw12_docs_trees_and_project_facts() {
    assert!(workspace_root().join(DOC).is_file(), "{DOC} must exist");
    let doc = read(DOC);
    for needle in [
        PACKAGE,
        "soos-setup",
        "#![forbid(unsafe_code)]",
        "scripts/setup.sh",
        "--answers",
        "--print-command",
        "Answers",
        "setup_args",
        "Flow",
        "SetupOutcome",
        "GitHub #707",
    ] {
        assert!(doc.contains(needle), "{DOC} must describe `{needle}`");
    }
    assert!(
        read("Docs/README.md").contains("SETUP_TUI_CRATE.md"),
        "Docs/README.md indexes {DOC}"
    );
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        assert!(
            read(tree)
                .lines()
                .any(|l| l.contains("setup-tui/") && l.contains(PACKAGE)),
            "{tree} workspace tree must list crates/setup-tui ({PACKAGE})"
        );
    }
    assert!(
        read(PROJECT_FACTS)
            .lines()
            .any(|l| l.contains("`crates/setup-tui`")
                && l.contains(&format!("`{PACKAGE}`"))
                && l.contains("#![forbid(unsafe_code)]")),
        "{PROJECT_FACTS} crate table must list crates/setup-tui"
    );
}
