//! Static contracts of the colour-only rule (ADR 2026-12-26 "Colour Cameras Only Until Infrared Is
//! Proven"; spec `AI/architect_spec_colour_camera_only.md`; matrix CCO17–CCO18):
//!
//! - the `infrared-lab` feature is off by default, and outside its own crate only a
//!   `[dev-dependencies]` table may name it, so `cargo build --workspace` never enables it;
//! - no build, install, packaging or Nix file names it or builds with `--all-features`;
//! - the resolver, the capture supervisor and the vision pipeline each keep their barrier.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const FEATURE: &str = "infrared-lab";
const OWNER: &str = "crates/camera-v4l/Cargo.toml";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("list {}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_under(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// Non-comment lines of a manifest that name the feature outside `[dev-dependencies]` tables.
fn lines_naming_the_feature(manifest: &str) -> Vec<&str> {
    let mut in_dev = false;
    manifest
        .lines()
        .filter(|line| {
            if line.starts_with('[') {
                in_dev = line.contains("dev-dependencies");
            }
            !in_dev && !line.trim_start().starts_with('#') && line.contains(FEATURE)
        })
        .collect()
}

/// CCO17: the feature exists, enables nothing by itself and is not a default.
#[test]
fn test_cco17_lab_feature_is_off_by_default() {
    let manifest = read(OWNER);
    assert_eq!(
        lines_naming_the_feature(&manifest),
        ["infrared-lab = []"],
        "declared once, never in `default`"
    );
    assert_eq!(
        lines_naming_the_feature(
            "[features]\nx = [\"a/infrared-lab\"]\n[dev-dependencies]\ny = \"infrared-lab\"\n"
        )
        .len(),
        1,
        "self-test of the scanner"
    );
}

/// CCO17: no other manifest can switch it on in a build that is installed.
#[test]
fn test_cco17_no_shipped_manifest_enables_the_lab_feature() {
    let mut manifests = vec![root().join("Cargo.toml")];
    for dir in ["crates", "tests"] {
        for entry in fs::read_dir(root().join(dir)).unwrap() {
            let manifest = entry.unwrap().path().join("Cargo.toml");
            if manifest.is_file() {
                manifests.push(manifest);
            }
        }
    }
    assert!(manifests.len() > 30, "{}", manifests.len());
    for path in manifests.iter().filter(|p| !p.ends_with(OWNER)) {
        let manifest = fs::read_to_string(path).unwrap();
        assert!(
            lines_naming_the_feature(&manifest).is_empty(),
            "{} enables {FEATURE} outside [dev-dependencies]",
            path.display()
        );
    }
    assert!(
        read("Cargo.toml").contains("resolver = \"2\""),
        "resolver 2 keeps the features of dev-dependencies out of a normal build"
    );
}

/// CCO17: nothing that builds or installs soos names the feature or enables every feature.
#[test]
fn test_cco17_no_install_path_builds_the_lab_feature() {
    let mut files = vec![root().join("setup.sh"), root().join("flake.nix")];
    for dir in ["packaging", "nix"] {
        files_under(&root().join(dir), &mut files);
    }
    for script in ["setup.sh", "install.sh"] {
        files.push(root().join("scripts").join(script));
    }
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else {
            continue; // binary asset
        };
        assert!(!text.contains(FEATURE), "{}", path.display());
        let text = text.replace("\\\n", " ");
        // `--all-targets` would build the tests, whose dev-dependencies enable the feature.
        for line in text.lines().filter(|l| l.contains("cargo build")) {
            assert!(
                !line.contains("--all-features") && !line.contains("--all-targets"),
                "{}: {line}",
                path.display()
            );
        }
    }
}

/// CCO18: each barrier is applied where its decision is made, not left to the callers.
#[test]
fn test_cco18_each_barrier_stays_in_place() {
    let resolver = read("crates/camera-v4l/src/resolver.rs");
    assert!(resolver.matches(".enforced()").count() >= 2);
    let supervisor = read("crates/camera-v4l/src/v4l_impl.rs");
    let open = supervisor
        .split("fn open_and_stream")
        .nth(1)
        .expect("open_and_stream");
    let refusal = open.find("plan_colour_capture(").expect("refusal");
    let format = open.find(".apply_format(").expect("format");
    assert!(refusal < format, "refused before the device is configured");
    let vision = read("crates/vision/src/pipeline.rs");
    assert!(vision.contains("allow_monochrome: false"));
    assert!(vision.contains("Err(VisionError::NoColour)"));
}

/// CCO18: the app marks the faces it enrols itself like `soos-enroll` does.
#[test]
fn test_cco18_the_app_marks_its_own_enrolments() {
    assert!(read("crates/gui/src/app.rs").contains(".with_colour_camera("));
}
