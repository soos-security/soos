//! Owner and mode check of the deployed model store (security review 2026-11-10, GitHub #555
//! INFR-03; owner decision 2026-12-10 Q3: only when the process runs with euid 0, fail closed;
//! rows MDH1-MDH7 of AI/VERIFICATION_MATRIX.md).
//!
//! A root process trusts the models directory, the deployed `manifest.toml` and every model
//! file the manifest lists only when each is owned by root, is not a symbolic link and carries
//! neither the group- nor the world-write bit. User, development and test runs (any other euid)
//! keep their own `models/` directory and skip the check.
//!
//! The tests run as an ordinary user: `verify_store_owner(owner_uid)` takes the required owner
//! as a parameter, so the accepting path is exercised with the test user's own UID and the
//! refusing paths with any other UID or mode.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use soos_inference_ort::error::InferenceError;
use soos_inference_ort::manifest::ModelManifest;
use soos_inference_ort::registry::{ModelRegistry, RegistryConfig};
use tempfile::TempDir;

const MODEL_ID: &str = "store_model";
const MODEL_FILE: &str = "store_model.onnx";

fn manifest_text(filename: &str) -> String {
    format!(
        r#"
[manifest]
version = "2.0.0"

[models.{MODEL_ID}]
id = "{MODEL_ID}"
filename = "{filename}"
sha256 = "{hash}"
license = "MIT"
source_url = "file:///dev/null"
description = "Model store owner test entry"
input_shape = [1, 3]
"#,
        hash = "0".repeat(64)
    )
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
}

/// A deployed-like store: directory 0755, manifest and model 0644, all owned by the test user.
struct Store {
    _root: TempDir,
    dir: PathBuf,
}

impl Store {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("tempdir");
        let dir = root.path().join("models");
        fs::create_dir(&dir).expect("models dir");
        fs::write(dir.join(MODEL_FILE), b"model bytes").expect("model");
        fs::write(dir.join("manifest.toml"), manifest_text(MODEL_FILE)).expect("manifest");
        set_mode(&dir, 0o755);
        set_mode(&dir.join(MODEL_FILE), 0o644);
        set_mode(&dir.join("manifest.toml"), 0o644);
        Self { _root: root, dir }
    }

    fn manifest_path(&self) -> PathBuf {
        self.dir.join("manifest.toml")
    }

    fn model_path(&self) -> PathBuf {
        self.dir.join(MODEL_FILE)
    }

    fn registry(&self) -> ModelRegistry {
        ModelRegistry::new(RegistryConfig::new(&self.dir)).expect("registry")
    }
}

fn current_uid(path: &Path) -> u32 {
    fs::metadata(path).expect("metadata").uid()
}

fn assert_not_trusted(result: Result<(), InferenceError>, context: &str) {
    match result {
        Err(InferenceError::ModelStoreNotTrusted { .. }) => {}
        other => panic!("{context}: expected ModelStoreNotTrusted, got {other:?}"),
    }
}

/// MDH1: a store whose directory, manifest and model files are owned by the required UID and
/// are not group- or world-writable is accepted.
#[test]
fn test_mdh1_owned_store_without_group_or_world_write_is_accepted() {
    let store = Store::new();
    let uid = current_uid(&store.dir);
    store
        .registry()
        .verify_store_owner(uid)
        .expect("a correctly owned store is trusted");
}

/// MDH2: a store not owned by the required UID is refused, fail closed.
#[test]
fn test_mdh2_store_owned_by_another_uid_is_refused() {
    let store = Store::new();
    let other = current_uid(&store.dir).wrapping_add(1);
    assert_not_trusted(
        store.registry().verify_store_owner(other),
        "store owned by another uid",
    );
}

/// MDH3: a group- or world-writable directory, manifest or model file is refused.
#[test]
fn test_mdh3_group_or_world_writable_entries_are_refused() {
    for (target, mode) in [
        ("dir", 0o775),
        ("dir", 0o757),
        ("manifest", 0o664),
        ("manifest", 0o646),
        ("model", 0o664),
        ("model", 0o646),
    ] {
        let store = Store::new();
        let uid = current_uid(&store.dir);
        let registry = store.registry();
        let path = match target {
            "dir" => store.dir.clone(),
            "manifest" => store.manifest_path(),
            _ => store.model_path(),
        };
        set_mode(&path, mode);
        assert_not_trusted(
            registry.verify_store_owner(uid),
            &format!("{target} with mode {mode:o}"),
        );
    }
}

/// MDH4: a symbolic link in place of the directory, the manifest or a model file is refused:
/// the check would otherwise judge the link's target, which the store does not control.
#[test]
fn test_mdh4_symlinked_entries_are_refused() {
    // Symlinked model file.
    let store = Store::new();
    let uid = current_uid(&store.dir);
    let elsewhere = store.dir.join("real.onnx");
    fs::rename(store.model_path(), &elsewhere).expect("move model");
    symlink(&elsewhere, store.model_path()).expect("model symlink");
    assert_not_trusted(
        store.registry().verify_store_owner(uid),
        "symlinked model file",
    );

    // Symlinked manifest.
    let store = Store::new();
    let registry = store.registry();
    let real_manifest = store.dir.join("real_manifest.toml");
    fs::rename(store.manifest_path(), &real_manifest).expect("move manifest");
    symlink(&real_manifest, store.manifest_path()).expect("manifest symlink");
    assert_not_trusted(registry.verify_store_owner(uid), "symlinked manifest");

    // Symlinked models directory.
    let store = Store::new();
    let link = store.dir.with_file_name("models_link");
    symlink(&store.dir, &link).expect("dir symlink");
    let registry = ModelRegistry::new(RegistryConfig::new(&link)).expect("registry");
    assert_not_trusted(registry.verify_store_owner(uid), "symlinked models dir");
}

/// MDH5: a model file the manifest lists but the store lacks is refused without panicking.
#[test]
fn test_mdh5_missing_model_file_is_refused() {
    let store = Store::new();
    let uid = current_uid(&store.dir);
    let registry = store.registry();
    fs::remove_file(store.model_path()).expect("remove model");
    assert_not_trusted(registry.verify_store_owner(uid), "missing model file");
}

/// MDH6: the check applies only to a process with euid 0. Any other euid skips it, even for a
/// store a root process would refuse; euid 0 requires root ownership.
#[test]
fn test_mdh6_only_euid_zero_requires_a_root_owned_store() {
    let store = Store::new();
    let uid = current_uid(&store.dir);
    set_mode(&store.model_path(), 0o666);
    let registry = store.registry();
    let non_root = if uid == 0 { 1000 } else { uid };
    registry
        .verify_store_owner_for_euid(non_root)
        .expect("a non-root process keeps its own models directory");
    assert_not_trusted(
        registry.verify_store_owner_for_euid(0),
        "world-writable model under euid 0",
    );

    let store = Store::new();
    let registry = store.registry();
    let result = registry.verify_store_owner_for_euid(0);
    if uid == 0 {
        result.expect("a root-owned store is trusted under euid 0");
    } else {
        assert_not_trusted(result, "user-owned store under euid 0");
    }
}

/// MDH7: a manifest `filename` that is not one plain file name is refused by the owner check
/// itself (it never joins an absolute or `..` path to the models directory).
#[test]
fn test_mdh7_non_plain_filename_is_refused() {
    for filename in [
        "/etc/passwd",
        "../store_model.onnx",
        "sub/store_model.onnx",
        "..",
    ] {
        let store = Store::new();
        let uid = current_uid(&store.dir);
        let manifest = ModelManifest::from_toml_str(&manifest_text(filename)).expect("manifest");
        let registry = ModelRegistry::with_manifest(RegistryConfig::new(&store.dir), manifest);
        assert_not_trusted(
            registry.verify_store_owner(uid),
            &format!("filename {filename}"),
        );
    }
}
