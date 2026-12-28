//! Crate rules of `soos-settings` (GitHub #920, matrix DUI59; `AGENTS.md` "Crate Granularity").
//!
//! The crate holds the catalogue of the Settings page as data and pure functions: no I/O, no
//! clock, no egui, no logging, `#![forbid(unsafe_code)]`, `soos-protocol` and `toml` only. The
//! desktop app reads it, and later `soos-admin`; nothing that decides about a face does. With `toml`
//! comes `toml_edit`, the crate below it, which changes a text (GitHub #920.6).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const CRATE_DIR: &str = "crates/settings";
const PACKAGE: &str = "soos-settings";
const DOC: &str = "Docs/SETTINGS_CRATE.md";
const PROJECT_FACTS: &str = ".agents/skills/dev-workflow/references/project-facts.md";

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Keys of the TOML table `[name]` of a manifest.
fn keys(manifest: &str, name: &str) -> Vec<String> {
    let header = format!("[{name}]");
    manifest
        .lines()
        .skip_while(|line| line.trim() != header)
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, _)| key.trim().trim_end_matches(".workspace").to_owned())
        .collect()
}

/// Every `.rs` file below `dir`.
fn sources(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(sources(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}

/// DUI59: a member of the workspace, with a versioned entry (`wildcards = "deny"`).
#[test]
fn test_dui59_the_crate_is_in_the_workspace() {
    let root = read("Cargo.toml");
    let (_, members) = root.split_once("members = [").expect("members");
    let (members, _) = members.split_once(']').expect("the end of the members");
    assert!(members.contains("\"crates/settings\""));
    assert!(root.contains("soos-settings = { path = \"crates/settings\", version = \"0.1.0\" }"));
    assert!(read(&format!("{CRATE_DIR}/Cargo.toml")).contains(&format!("name = \"{PACKAGE}\"")));
}

/// DUI59: the rules of a business crate, and its three dependencies.
#[test]
fn test_dui59_no_unsafe_code_and_three_dependencies() {
    assert!(read(&format!("{CRATE_DIR}/src/lib.rs")).contains("#![forbid(unsafe_code)]"));
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    assert!(manifest.contains("[lints]\nworkspace = true"));
    assert_eq!(
        keys(&manifest, "dependencies"),
        ["soos-protocol", "toml", "toml_edit"]
    );
    for table in [
        "dev-dependencies",
        "build-dependencies",
        "target.",
        "features",
    ] {
        assert!(!manifest.contains(&format!("[{table}")), "no [{table}]");
    }
    let invariants = read("tests/invariants/src/lib.rs");
    let (_, list) = invariants
        .split_once("fn test_business_crates_forbid_unsafe_code()")
        .expect("the list of business crates");
    let (list, _) = list.split_once("];").expect("the end of the list");
    assert!(list.contains("\"settings\""), "in the business crate list");
}

/// DUI59: the caller reads and writes; the crate has no file, no process, no clock and no log.
#[test]
fn test_dui59_the_crate_touches_nothing() {
    let files = sources(&workspace_root().join(CRATE_DIR).join("src"));
    assert!(files.len() > 11, "one file for each section and more");
    for path in files {
        // Code only: a comment may name what the crate does not use.
        let code: String = fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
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
            "tracing",
            "println!",
            "eprintln!",
            "dbg!",
            "unsafe ",
            "f32",
            "f64",
        ] {
            assert!(!code.contains(banned), "{}: {banned}", path.display());
        }
    }
}

/// DUI59: only the two crates of the desktop app and `soos-admin` may use the catalogue.
#[test]
fn test_dui59_only_the_app_and_the_admin_command_depend_on_it() {
    let root = workspace_root();
    let mut manifests = 0;
    for dir in ["crates", "tests"] {
        for entry in fs::read_dir(root.join(dir)).unwrap().flatten() {
            let folder = entry.file_name().into_string().unwrap();
            let Ok(manifest) = fs::read_to_string(entry.path().join("Cargo.toml")) else {
                continue;
            };
            manifests += 1;
            let names_it = manifest
                .lines()
                .any(|line| line.trim_start().starts_with(PACKAGE));
            assert!(
                !names_it || ["gui", "gui-onboarding", "admin-cli"].contains(&folder.as_str()),
                "{dir}/{folder} depends on {PACKAGE}"
            );
        }
    }
    assert!(manifests > 40);
}

/// DUI59: the page of the crate, its line in the index, both workspace trees and the crate table.
#[test]
fn test_dui59_the_crate_is_documented() {
    let doc = read(DOC);
    for needle in [
        PACKAGE,
        "#![forbid(unsafe_code)]",
        "SECTIONS",
        "Entry",
        "Known",
        "State",
        "read_daemon",
        "read_remote",
        "read_lights",
        "follows",
        "lowers",
        "offers",
        "questions",
        "by_hand",
        "search",
        "tests/parsers",
    ] {
        assert!(doc.contains(needle), "{DOC} describes `{needle}`");
    }
    assert!(read("Docs/README.md").contains("SETTINGS_CRATE.md"));
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        assert!(
            read(tree)
                .lines()
                .any(|line| line.contains("── settings/ ") && line.contains(PACKAGE)),
            "{tree} lists crates/settings"
        );
    }
    assert!(
        read(PROJECT_FACTS)
            .lines()
            .any(|line| line.contains("`crates/settings`")
                && line.contains("`soos-settings`")
                && line.contains("#![forbid(unsafe_code)]")),
        "{PROJECT_FACTS} lists crates/settings"
    );
}

/// DUI163: every fixed path of a program that `soos-admin` runs as root has its place on NixOS too.
#[test]
fn test_dui163_nix_moves_every_program_of_the_administrator() {
    let source = read("crates/admin-cli/src/programs.rs");
    let nix = read("nix/package.nix");
    let paths: Vec<&str> = source
        .lines()
        .filter(|line| line.starts_with("pub const "))
        .filter_map(|line| line.split('"').nth(1))
        .collect();
    assert!(paths.len() >= 6, "{paths:?}");
    for path in paths {
        let moved = format!("--replace-fail '\"{path}\"' ");
        assert!(nix.contains(&moved), "nix/package.nix does not move {path}");
    }
}
