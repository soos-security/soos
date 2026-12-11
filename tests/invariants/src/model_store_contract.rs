//! Root-owned, read-only model store (security review 2026-11-10, GitHub #555 INFR-03; owner
//! decisions 2026-12-10 Q1-Q4; rows MDH8-MDH10 of AI/VERIFICATION_MATRIX.md).
//!
//! The compiled hash allow-list (`soos_inference_ort::pinned`) already binds every model to the
//! binary. This contract pins the remaining subset decided by the owner:
//! - the daemon unit mounts `/var/lib/soos/models` read-only (`ReadOnlyPaths=`) while the
//!   pinned `ReadWritePaths=/var/lib/soos /run/soos` line stays unchanged (Q1 = no, Q2 = yes);
//! - every root binary that loads the models (`soos-daemon`, `soos-enroll`, `soos-gui`) checks
//!   the owner and mode of the store under euid 0, after the allow-list and before any model
//!   byte is read (Q3);
//! - the documentation no longer claims that the deployed manifest alone rejects tampered
//!   weights, and the ADR and walkthrough exist (Q4).

#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::string_slice,
    clippy::indexing_slicing,
    reason = "Contract tests utilize direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const UNIT: &str = "packaging/soos-daemon.service";
const MODELS_DIR: &str = "/var/lib/soos/models";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Active (non-comment) lines of the unit that start with `key=`.
fn directive(unit: &str, key: &str) -> Vec<String> {
    let prefix = format!("{key}=");
    unit.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && l.starts_with(&prefix))
        .map(str::to_string)
        .collect()
}

/// MDH8: the daemon unit mounts the models directory read-only, keeps the pinned
/// `ReadWritePaths=` line, and only starts once the directory exists (its manifest gates the
/// start), so the read-only mount never fails on a missing path.
#[test]
fn test_mdh8_daemon_unit_mounts_the_models_directory_read_only() {
    let unit = read(UNIT);
    assert_eq!(
        directive(&unit, "ReadOnlyPaths"),
        vec![format!("ReadOnlyPaths={MODELS_DIR}")],
        "{UNIT} must mount {MODELS_DIR} read-only, exactly once"
    );
    assert_eq!(
        directive(&unit, "ReadWritePaths"),
        vec!["ReadWritePaths=/var/lib/soos /run/soos".to_string()],
        "owner decision Q1: ReadWritePaths stays unchanged"
    );
    assert!(
        directive(&unit, "ConditionPathExists")
            .iter()
            .any(|l| l == &format!("ConditionPathExists={MODELS_DIR}/manifest.toml")),
        "the read-only mount relies on the models manifest gating the start"
    );
}

/// The first top-level function `fn_name` in `src`, from its signature to its closing brace at
/// column 0, enough to check the order of calls inside it.
fn function_body<'a>(src: &'a str, fn_name: &str) -> &'a str {
    let start = src
        .find(&format!("fn {fn_name}"))
        .unwrap_or_else(|| panic!("fn {fn_name} not found"));
    let rest = &src[start..];
    let end = rest.find("\n}\n").map_or(rest.len(), |i| i + 2);
    &rest[..end]
}

/// MDH9: every binary that loads the attested models checks the store owner under euid 0
/// after `verify_pinned()` and before `verify_integrity()` reads any model byte.
#[test]
fn test_mdh9_model_loaders_check_the_store_owner_before_reading_models() {
    for (file, function) in [
        ("crates/daemon/src/pipeline.rs", "initialize_pipeline("),
        (
            "crates/enrollment-cli/src/service.rs",
            "build_real_pipeline(",
        ),
        ("crates/gui/src/main.rs", "main("),
    ] {
        let src = read(file);
        let body = function_body(&src, function);
        let pinned = body
            .find("verify_pinned()")
            .unwrap_or_else(|| panic!("{file}::{function} must call verify_pinned()"));
        let owner = body
            .find("verify_store_owner_for_euid(")
            .unwrap_or_else(|| panic!("{file}::{function} must call verify_store_owner_for_euid("));
        let integrity = body
            .find("verify_integrity()")
            .unwrap_or_else(|| panic!("{file}::{function} must call verify_integrity()"));
        assert!(
            pinned < owner && owner < integrity,
            "{file}::{function}: the owner check runs after verify_pinned() and before \
             verify_integrity()"
        );
        assert!(
            body[owner..integrity].contains("geteuid()"),
            "{file}::{function}: the owner check receives the process's effective UID"
        );
    }
}

/// MDH10: the crate page no longer claims the deployed manifest alone rejects tampered
/// weights, documents the owner check and the read-only mount; the ADR and the walkthrough
/// exist.
#[test]
fn test_mdh10_docs_adr_walkthrough() {
    let doc = read("Docs/INFERENCE_ORT_CRATE.md");
    assert!(
        !doc.contains("Tampered or corrupted model weights are rejected fail-closed."),
        "Docs/INFERENCE_ORT_CRATE.md overstates what the deployed manifest alone rejects"
    );
    for needle in [
        "verify_store_owner_for_euid",
        "ModelStoreNotTrusted",
        "ReadOnlyPaths=/var/lib/soos/models",
        "GitHub #555",
    ] {
        assert!(
            doc.contains(needle),
            "Docs/INFERENCE_ORT_CRATE.md must mention `{needle}`"
        );
    }
    let decisions = read("AI/DECISIONS.md");
    assert!(
        decisions.contains("Root-Owned Read-Only Model Store"),
        "AI/DECISIONS.md must record the ADR \"Root-Owned Read-Only Model Store\""
    );
    let walkthroughs = fs::read_dir(workspace_root().join("AI/walkthroughs"))
        .expect("walkthroughs dir")
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().starts_with("336_"));
    assert!(walkthroughs, "walkthrough 336 must exist");
}
