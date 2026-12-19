//! Eye-state model of the double-blink intent signal (GitHub #680; ADR 2026-12-19 "Eye-State
//! Model for the Double-Blink Intent Signal"; rows EYM10-EYM12).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use crate::remote_companion_contract::read;

const ID: &str = "mediapipe_face_landmarker_v2";
const BUNDLE_SHA256: &str = "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff";
const LANDMARKS_SHA256: &str = "792abe1a9aeb8c54037527e8cb6b9f9bcff1a311952412c54561e5e7d57f77cf";
const BLENDSHAPES_SHA256: &str = "6ef8d0196ba78ea673a0bede8fa240693bceefc6407566add64558e695adc919";
const BACKEND: &str = "crates/inference-ort/src/eye_state_model.rs";

/// `key = value` lines of the `[models.<id>]` table of a manifest.
fn table(manifest: &str, id: &str) -> Option<Vec<(String, String)>> {
    let header = format!("[models.{id}]");
    let start = manifest.find(&header)?;
    let body = &manifest[start + header.len()..];
    let end = body.find("\n[").unwrap_or(body.len());
    Some(
        body[..end]
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().trim_matches('"').to_string()))
            .collect(),
    )
}

fn value<'a>(entries: &'a [(String, String)], key: &str) -> &'a str {
    entries
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("missing key {key}"))
}

/// EYM10: the bundle is attested in the opt-in manifest with its official versioned source,
/// SHA-256, size and licence; the compiled allow-list pins the same hash; the converted-graph
/// digests recorded in the manifest are the ones the backend enforces.
#[test]
fn test_eym10_optional_entry_is_official_pinned_and_matches_the_backend_pins() {
    let entries = table(&read("models/optional_models.toml"), ID).expect("optional entry");
    assert_eq!(value(&entries, "id"), ID);
    assert_eq!(value(&entries, "filename"), "face_landmarker.task");
    assert_eq!(value(&entries, "sha256"), BUNDLE_SHA256);
    assert_eq!(value(&entries, "size_bytes"), "3758596");
    assert_eq!(value(&entries, "license"), "Apache-2.0");
    assert_eq!(
        value(&entries, "source_url"),
        "https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task"
    );
    assert_eq!(
        value(&entries, "landmarks_converted_sha256"),
        LANDMARKS_SHA256
    );
    assert_eq!(
        value(&entries, "blendshapes_converted_sha256"),
        BLENDSHAPES_SHA256
    );
    let backend = read(BACKEND);
    assert!(
        backend.contains(LANDMARKS_SHA256),
        "backend pins the landmarks graph"
    );
    assert!(
        backend.contains(BLENDSHAPES_SHA256),
        "backend pins the blendshapes graph"
    );
    let pinned = read("crates/inference-ort/src/pinned.rs");
    assert!(
        pinned.contains(ID) && pinned.contains(BUNDLE_SHA256),
        "compiled allow-list"
    );
}

/// EYM11: the bundle stays out of the shipped manifest (opt-in, like the second PAD member):
/// installs that never choose the intent gesture neither download nor verify it.
#[test]
fn test_eym11_bundle_is_not_in_the_shipped_manifest() {
    let shipped = read("models/manifest.toml");
    assert!(table(&shipped, ID).is_none(), "{ID} must stay opt-in");
    assert!(!shipped.contains("face_landmarker.task"));
}

/// EYM12: the converter crate has no dependency, forbids unsafe code and never logs or
/// prints; the backend never logs (no crop, landmark or score may reach a log).
#[test]
fn test_eym12_converter_is_dependency_free_and_nothing_logs() {
    let manifest = read("crates/tflite-onnx/Cargo.toml");
    let deps = manifest
        .split("[dependencies]")
        .nth(1)
        .and_then(|rest| rest.split('[').next())
        .expect("dependencies table");
    assert!(
        deps.trim().is_empty(),
        "soos-tflite-onnx must stay dependency-free: {deps}"
    );
    let lib = read("crates/tflite-onnx/src/lib.rs");
    assert!(lib.contains("#![forbid(unsafe_code)]"));
    let mut sources = vec![read(BACKEND)];
    for file in [
        "lib.rs",
        "bundle.rs",
        "convert.rs",
        "error.rs",
        "flatbuffer.rs",
        "model.rs",
        "onnx.rs",
    ] {
        sources.push(read(&format!("crates/tflite-onnx/src/{file}")));
    }
    for source in &sources {
        for needle in ["tracing::", "log::", "println!", "eprintln!", "dbg!"] {
            assert!(
                !source.contains(needle),
                "{needle} found in an eye-state source"
            );
        }
    }
}
