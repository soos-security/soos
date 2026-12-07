//! Static pins for the start-up brand reveal specification (GitHub #709, ADR 2026-12-07 "Start-Up Brand
//! Reveal (V17 "Pinwheel Exit") in soos-gui and the soos-remote Web App", matrix BRV1).
//!
//! PR 1 of #709 is documentation only: the ADR that amends the 2026-10-13 Motion System ADR for this one
//! sequence, the normative `Docs/UI_MOTION.md` section 12, the architect spec and the owner-approved
//! prototype. These checks keep the four in agreement and keep the prototype self-contained, so the later
//! implementation pull requests start from a stable, reviewable reference.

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

const DECISIONS: &str = "AI/DECISIONS.md";
const MOTION_DOC: &str = "Docs/UI_MOTION.md";
const SPEC: &str = "AI/architect_spec_brand_reveal.md";
const PROTOTYPE: &str = "Docs/prototypes/brand_reveal_prototype.html";
const ADR_TITLE: &str = "[2026-12-07] Start-Up Brand Reveal (V17 \"Pinwheel Exit\")";
const MOTION_ADR_TITLE: &str = "[2026-10-13] Motion System for soos-gui and soos-remote";
/// Upper bound for the committed prototype (it carries every reviewed version and one vectorised path).
const MAX_PROTOTYPE_BYTES: usize = 128 * 1024;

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

/// BRV1: the ADR exists, amends the Motion System ADR and records every owner decision of #709.
#[test]
fn test_brv1_adr_records_the_owner_decisions() {
    let decisions = read(DECISIONS);
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE))
        .unwrap_or_else(|| panic!("ADR `{ADR_TITLE}` in {DECISIONS}"));
    assert!(
        decisions.lines().any(|l| l.contains(MOTION_ADR_TITLE)),
        "the amended Motion System ADR is still in {DECISIONS}"
    );
    for needle in [
        "GitHub #709",
        "Amends the 2026-10-13 \"Motion System for soos-gui and soos-remote\" ADR",
        "every launch",
        "skip",
        "Reduced motion",
        "does not run at all",
        "copies V17",
        "the CSP is unchanged",
        "never silently weakened",
        "out of scope",
        "Docs/UI_MOTION.md` section 12",
        "Docs/prototypes/brand_reveal_prototype.html",
        "AI/architect_spec_brand_reveal.md",
        "BRV1–BRV12",
    ] {
        assert!(
            adr.contains(needle),
            "the brand reveal ADR must mention `{needle}`"
        );
    }
}

/// BRV1: `Docs/UI_MOTION.md` section 12 states the exception, the behaviour and the timeline.
#[test]
fn test_brv1_motion_doc_section_twelve_is_normative() {
    let doc = read(MOTION_DOC);
    let (_, section) = doc
        .split_once("## 12. Start-up brand reveal")
        .expect("Docs/UI_MOTION.md section 12");
    for needle in [
        "inside the reveal only",
        "**When**",
        "**Skip**",
        "**Truth first**",
        "**Reduced motion**",
        "does not run at all",
        "**Budget**",
        "**Window only**",
        "1.25× speed",
        "| 13 |",
        "9.50",
        "1500 px",
        "Docs/prototypes/brand_reveal_prototype.html",
        "BRV1–BRV12",
    ] {
        assert!(
            section.contains(needle),
            "{MOTION_DOC} section 12 must mention `{needle}`"
        );
    }
}

/// BRV1: the architect spec maps every matrix row and names the two implementation pull requests.
#[test]
fn test_brv1_spec_maps_every_matrix_row() {
    let spec = read(SPEC);
    for row in 1..=12 {
        let id = format!("| BRV{row} |");
        assert!(spec.contains(&id), "{SPEC} must define {id}");
    }
    for needle in [
        "soos-brand-reveal",
        "reveal.js",
        "#![forbid(unsafe_code)]",
        "Q1",
        "Q2",
    ] {
        assert!(spec.contains(needle), "{SPEC} must mention `{needle}`");
    }
}

/// BRV1: the prototype is self-contained (no network request), opens on the chosen V17 and stays small.
#[test]
fn test_brv1_prototype_is_self_contained_and_opens_on_v17() {
    let html = read(PROTOTYPE);
    assert!(
        html.len() <= MAX_PROTOTYPE_BYTES,
        "{PROTOTYPE} is {} bytes, above {MAX_PROTOTYPE_BYTES}",
        html.len()
    );
    for forbidden in [
        "http://",
        "https://",
        "<link",
        "@import",
        "fetch(",
        "XMLHttpRequest",
    ] {
        assert!(
            !html.contains(forbidden),
            "{PROTOTYPE} must not contain `{forbidden}`"
        );
    }
    for needle in [
        "name: 'Pinwheel exit'",
        "const CHOSEN = 16;",
        "#0047BB",
        "#E59BDC",
        "#EDF1FF",
    ] {
        assert!(html.contains(needle), "{PROTOTYPE} must contain `{needle}`");
    }
}
