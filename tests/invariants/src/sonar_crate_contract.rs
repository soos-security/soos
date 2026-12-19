//! Crate rules of `soos-sonar` (GitHub #819, ADR 2026-12-19 "Experimental Ultrasonic Sonar
//! Presence Sensing", matrix SON16–SON20; `AGENTS.md` "Crate Granularity").
//!
//! The crate holds the pure DSP of the experimental, opt-in ultrasonic sonar: `std` only, no
//! audio, file or network I/O, no clock, no logging, `#![forbid(unsafe_code)]`. No crate depends
//! on it in PR 1; the PAM module never may. Its verdicts only decide when the camera wakes: the
//! crate names no unlock or lock call, and its hint enum has exactly the four camera decisions.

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

const CRATE_DIR: &str = "crates/sonar";
const PACKAGE: &str = "soos-sonar";
const DOC: &str = "Docs/SONAR_CRATE.md";
const PROJECT_FACTS: &str = ".agents/skills/dev-workflow/references/project-facts.md";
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

/// Lines of the TOML table `[name]` (up to the next table header).
fn table<'a>(toml: &'a str, name: &str) -> Vec<&'a str> {
    let header = format!("[{name}]");
    toml.lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .collect()
}

/// Entries of a TOML table, without blank and comment lines.
fn entries<'a>(toml: &'a str, name: &str) -> Vec<&'a str> {
    table(toml, name)
        .into_iter()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// The crate's Rust sources with comment lines removed, keyed by path.
fn code_without_comments() -> Vec<(PathBuf, String)> {
    let src = workspace_root().join(CRATE_DIR).join("src");
    let mut files = Vec::new();
    for entry in fs::read_dir(&src).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        files.push((path, text));
    }
    assert!(files.len() >= 6, "the crate has its modules");
    files
}

/// SON16: workspace member, business-crate rules (`#![forbid(unsafe_code)]`, workspace lints,
/// listed in `test_business_crates_forbid_unsafe_code`).
#[test]
fn test_son16_registered_and_forbids_unsafe() {
    let root = read("Cargo.toml");
    let members_start = root.find("members = [").expect("members");
    let members_end = members_start + root[members_start..].find(']').expect("members end");
    assert!(
        root[members_start..members_end].contains("\"crates/sonar\""),
        "crates/sonar is a workspace member"
    );
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    assert!(manifest.contains(&format!("name = \"{PACKAGE}\"")));
    assert!(
        entries(&manifest, "lints").contains(&"workspace = true"),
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
        list.contains("\"sonar\""),
        "sonar is in the business crate list"
    );
}

/// SON16: `std` only (no normal or build dependency, proptest as the only dev-dependency) and
/// no audio, file, network or process I/O, clock, thread, Tokio, logging or printing in the
/// sources: no sample, spectrum or level can leave the crate except through its return values.
#[test]
fn test_son16_std_only_no_io_no_logging() {
    let manifest = read(&format!("{CRATE_DIR}/Cargo.toml"));
    for section in ["dependencies", "build-dependencies"] {
        let found = entries(&manifest, section);
        assert!(found.is_empty(), "soos-sonar has no [{section}]: {found:?}");
    }
    assert_eq!(
        entries(&manifest, "dev-dependencies"),
        vec!["proptest = \"1\""],
        "proptest is the only dev-dependency"
    );
    assert!(
        !manifest.contains("[target."),
        "no target-specific dependency"
    );
    assert!(!manifest.contains("[features]"), "no feature can add I/O");
    for (path, text) in code_without_comments() {
        for banned in [
            "std::fs",
            "std::io",
            "std::net",
            "std::os",
            "std::process",
            "std::thread",
            "std::env",
            "std::time",
            "std::sync",
            "Instant",
            "SystemTime",
            "File::",
            "tokio",
            "pipewire",
            "alsa",
            "pulse",
            "cpal",
            "tracing",
            "log::",
            "println!",
            "eprintln!",
            "print!",
            "dbg!",
            "unsafe ",
            "extern ",
        ] {
            assert!(
                !text.contains(banned),
                "{}: `{banned}` is not allowed in the pure sonar crate",
                path.display()
            );
        }
    }
}

/// SON17: the only dependent of `soos-sonar` is the user-level audio helper of PR 2 (through the
/// workspace dependency table); the presence integration of PR 3 amends this list, and the PAM
/// module never depends on it.
#[test]
fn test_son17_only_the_helper_depends_on_it() {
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
        let rel = manifest
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        // The crate itself, the workspace dependency table and the audio helper (GitHub #819
        // PR 2) are the allowed places.
        if rel == format!("{CRATE_DIR}/Cargo.toml")
            || rel == "Cargo.toml"
            || rel == "crates/sonar-helper/Cargo.toml"
        {
            continue;
        }
        let text = fs::read_to_string(&manifest).unwrap();
        let names_it = text
            .lines()
            .map(str::trim)
            .any(|l| l.starts_with("soos-sonar ") || l.starts_with("soos-sonar="));
        assert!(
            !names_it,
            "{rel}: only soos-sonar-helper may depend on soos-sonar (SON17)"
        );
    }
}

/// SON18: the restrict-only rule in code. The crate names no unlock or lock call, and
/// `SonarHint` has exactly the four camera decisions of the ADR: none grants access.
#[test]
fn test_son18_sonar_never_unlocks() {
    for (path, text) in code_without_comments() {
        let lower = text.to_ascii_lowercase();
        for banned in [
            "unlock",
            "lock_session",
            "lockedhint",
            "allow",
            "authenticate",
            "grant",
        ] {
            // `#[allow(` lint attributes are not access decisions.
            let hits = lower.matches(banned).count();
            let attributes = if banned == "allow" {
                lower.matches("#[allow(").count()
            } else {
                0
            };
            assert_eq!(
                hits,
                attributes,
                "{}: `{banned}` must not appear in the sonar crate's code",
                path.display()
            );
        }
    }
    let hint = read(&format!("{CRATE_DIR}/src/hint.rs"));
    let body = hint
        .split("pub enum SonarHint {")
        .nth(1)
        .and_then(|s| s.split('}').next())
        .expect("SonarHint enum");
    let variants: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("//"))
        .collect();
    assert_eq!(
        variants,
        vec![
            "CameraMayStayOff,",
            "ConfirmAbsenceWithCamera,",
            "WakeCameraForArrival,",
            "CameraOnly,"
        ],
        "SonarHint holds exactly the four camera decisions"
    );
}

/// SON19: the ADR records the restrict-only invariant, the audibility rules, the privacy rule,
/// the process split, the calibration gate and the plan of the next PRs.
#[test]
fn test_son19_adr_records_the_decisions() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE) && l.contains("[2026-12-19]"))
        .expect("ADR 2026-12-19 on the ultrasonic sonar");
    for needle in [
        "#819",
        "#811",
        "#565",
        "soos-sonar",
        "never unlocks",
        "never locks on its own",
        "restrict",
        "camera confirmation",
        "18 kHz",
        "spectral margin",
        "SPECTRAL_MARGIN_HZ_MS",
        "MIN_OUT_OF_BAND_REJECTION_DB",
        "-20 dBFS",
        "raised-cosine",
        "consent",
        "off by default",
        "experimental",
        "Advanced mode",
        "internal speaker",
        "never raises the sink volume",
        "no audio is stored, logged or sent",
        "user session",
        "not the root daemon",
        "SNR",
        "refuses to enable",
        "Unknown",
        "camera-only",
        "PR 2",
        "PR 3",
        "PR 4",
        "PR 5",
    ] {
        assert!(adr.contains(needle), "the ADR must record `{needle}`");
    }
}

/// SON20: the docs page describes the crate and its limits, it is indexed in `Docs/README.md`,
/// the workspace trees and the project facts list the crate, and walkthrough 447 exists.
#[test]
fn test_son20_docs_trees_project_facts_and_walkthrough() {
    let doc = read(DOC);
    for needle in [
        PACKAGE,
        "#![forbid(unsafe_code)]",
        "Chirp",
        "EchoAnalyzer",
        "Calibrator",
        "PresenceEstimator",
        "Verdict",
        "SonarHint",
        "BAND_FLOOR_HZ",
        "SPECTRAL_MARGIN_HZ_MS",
        "MIN_OUT_OF_BAND_REJECTION_DB",
        "MAX_AMPLITUDE",
        "MAX_FRAME_SAMPLES",
        "never unlocks",
        "experimental",
        "Limits",
        "pets",
        "#819",
    ] {
        assert!(doc.contains(needle), "{DOC} must describe `{needle}`");
    }
    assert!(read("Docs/README.md").contains("SONAR_CRATE.md"));
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        let text = read(tree);
        assert!(
            text.lines()
                .any(|l| l.contains("sonar/") && l.contains(PACKAGE)),
            "{tree} workspace tree must list crates/sonar ({PACKAGE})"
        );
    }
    let facts = read(PROJECT_FACTS);
    assert!(
        facts.lines().any(|l| l.contains("`crates/sonar`")
            && l.contains(&format!("`{PACKAGE}`"))
            && l.contains("#![forbid(unsafe_code)]")),
        "{PROJECT_FACTS} crate table must list crates/sonar"
    );
    let walkthroughs = workspace_root().join("AI/walkthroughs");
    let found = fs::read_dir(walkthroughs)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("447_"));
    assert!(found, "walkthrough 447 exists");
}
