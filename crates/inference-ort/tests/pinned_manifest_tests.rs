//! Compiled model-hash allow-list (security review 2026-11-10 batch 16, GitHub #555 INFR-03;
//! spec AI/architect_spec_repo_hygiene.md §(2); rows RH3-RH5): the attested SHA-256 values are
//! embedded in the binary, so a tampered deployed `manifest.toml` cannot change them.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::path::PathBuf;

use soos_inference_ort::manifest::MAX_MANIFEST_BYTES;
use soos_inference_ort::pinned::{check_manifest_pinned, pinned_model_hashes};
use soos_inference_ort::{InferenceError, ModelManifest, ModelRegistry, RegistryConfig};

fn repo_file(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(path).expect("repository file")
}

fn shipped_source() -> String {
    repo_file("models/manifest.toml")
}

/// The `[models.<id>]` tables of an optional-models file, without its `[manifest]` header
/// (the documented way to opt in, `models/optional_models.toml`).
fn optional_entries() -> String {
    let src = repo_file("models/optional_models.toml");
    let start = src.find("\n[models.").expect("optional entry") + 1;
    src[start..].to_string()
}

fn assert_not_pinned<T: std::fmt::Debug>(result: Result<T, InferenceError>, context: &str) {
    match result {
        Err(InferenceError::ManifestNotPinned { .. }) => {}
        other => panic!("{context}: expected ManifestNotPinned, got {other:?}"),
    }
}

/// RH3: the compiled allow-list holds exactly the ids and SHA-256 values of the repository
/// manifests (shipped and optional), each 64 lowercase hex characters.
#[test]
fn test_rh3_compiled_allow_list_matches_the_repository_manifests() {
    let pins = pinned_model_hashes().expect("embedded manifests are well formed");
    let shipped = ModelManifest::from_toml_str(&shipped_source()).expect("shipped");
    let optional =
        ModelManifest::from_toml_str(&repo_file("models/optional_models.toml")).expect("optional");
    let mut expected = std::collections::BTreeMap::new();
    for manifest in [&shipped, &optional] {
        for (id, meta) in &manifest.models {
            expected.insert(id.clone(), meta.sha256.clone());
        }
    }
    assert_eq!(pins, expected);
    for id in [
        "scrfd_500m_kps",
        "sface_2021dec",
        "minifasnet_v2_pad",
        "minifasnet_v1se_pad",
    ] {
        let hash = pins.get(id).unwrap_or_else(|| panic!("{id} pinned"));
        assert_eq!(hash.len(), 64, "{id}");
        assert!(
            hash.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "{id}: {hash}"
        );
    }
}

/// RH4: the shipped manifest, the shipped manifest plus the optional member and a subset are
/// accepted; a changed hash, an unknown id, a key differing from `id` and a `filename` that is
/// not one plain path component are refused.
#[test]
fn test_rh4_manifest_entries_must_match_the_compiled_hashes() {
    let shipped = shipped_source();
    check_manifest_pinned(&ModelManifest::from_toml_str(&shipped).unwrap()).expect("shipped");
    let with_optional = format!("{shipped}\n{}", optional_entries());
    check_manifest_pinned(&ModelManifest::from_toml_str(&with_optional).unwrap())
        .expect("shipped + optional member");
    let mut subset = ModelManifest::from_toml_str(&shipped).unwrap();
    subset.models.retain(|id, _| id == "scrfd_500m_kps");
    check_manifest_pinned(&subset).expect("a subset of the allow-list");

    let base = || ModelManifest::from_toml_str(&shipped).unwrap();

    let mut tampered = base();
    tampered.models.get_mut("minifasnet_v2_pad").unwrap().sha256 = "0".repeat(64);
    assert_not_pinned(check_manifest_pinned(&tampered), "changed hash");

    let mut unknown = base();
    let mut extra = unknown.models["minifasnet_v2_pad"].clone();
    extra.id = "always_live_pad".into();
    unknown.models.insert("always_live_pad".into(), extra);
    assert_not_pinned(check_manifest_pinned(&unknown), "unknown id");

    let mut key_mismatch = base();
    let entry = key_mismatch.models.remove("minifasnet_v2_pad").unwrap();
    key_mismatch.models.insert("other_key".into(), entry);
    assert_not_pinned(check_manifest_pinned(&key_mismatch), "key differs from id");

    for filename in ["/etc/passwd", "../x.onnx", "sub/x.onnx", ".", "..", ""] {
        let mut bad = base();
        bad.models.get_mut("scrfd_500m_kps").unwrap().filename = filename.into();
        assert_not_pinned(
            check_manifest_pinned(&bad),
            &format!("filename {filename:?}"),
        );
    }
}

/// RH5: `ModelRegistry::verify_pinned` refuses a deployed manifest whose hash was rewritten before
/// any model file is read (none exists here), accepts the shipped manifest, and the manifest
/// read is bounded by `MAX_MANIFEST_BYTES` (64 KiB).
#[test]
fn test_rh5_pinned_registry_refuses_a_rewritten_manifest_and_bounds_the_read() {
    assert_eq!(MAX_MANIFEST_BYTES, 64 * 1024);
    let dir = tempfile::tempdir().expect("tempdir");
    let manifest = dir.path().join("manifest.toml");

    std::fs::write(&manifest, shipped_source()).unwrap();
    ModelRegistry::new(RegistryConfig::new(dir.path()))
        .expect("registry")
        .verify_pinned()
        .expect("shipped manifest");

    let rewritten = shipped_source().replace(
        "0cbe5caec95c31de9d2ef845cb85407d76aecd1b6a2c0e343f7d35306bfbccb8",
        &"ab".repeat(32),
    );
    assert_ne!(rewritten, shipped_source());
    std::fs::write(&manifest, rewritten).unwrap();
    assert_not_pinned(
        ModelRegistry::new(RegistryConfig::new(dir.path()))
            .expect("a rewritten manifest still parses")
            .verify_pinned(),
        "rewritten PAD hash",
    );

    let mut oversized = shipped_source();
    oversized.push_str(&format!("# {}\n", "x".repeat(64 * 1024)));
    std::fs::write(&manifest, oversized).unwrap();
    match ModelManifest::from_file(&manifest) {
        Err(InferenceError::ManifestIo { source, .. }) => {
            assert_eq!(source.kind(), std::io::ErrorKind::InvalidData);
        }
        other => panic!("an oversized manifest must be refused, got {other:?}"),
    }
}
