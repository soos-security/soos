//! Model SHA-256 allow-list compiled into the binary (security review 2026-11-10 batch 16,
//! GitHub #555 INFR-03; ADR "Supply-Chain and Repository Hygiene").
//!
//! The deployed `manifest.toml` lives next to the models it attests, so whoever can replace a
//! model could also rewrite its hash. The repository manifest is therefore embedded at build
//! time, and every entry of a deployed manifest must carry the compiled hash of its id. The
//! allow-list (not byte equality) keeps the opt-in second PAD member (GitHub #212) working: a
//! deployed manifest may list any subset of the compiled ids, never another id or another hash.
//! The opt-in member stays disabled by default: its hash is a constant here, and the runtime
//! never reads the repository's opt-in models file (PVA2).

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path};

use serde::Deserialize;

use crate::error::InferenceError;
use crate::manifest::ModelManifest;

/// The repository manifest whose `(id, sha256)` pairs are compiled into the binary.
pub const PINNED_MANIFEST_SOURCE: &str = include_str!("../../../models/manifest.toml");

/// Attested `(id, sha256)` pairs of the opt-in models that the repository manifest does not
/// declare. Each must equal its entry in the repository's opt-in models file under `models/`
/// (checked by `pinned_manifest_tests::test_rh3_compiled_allow_list_matches_the_repository_manifests`).
pub const PINNED_OPT_IN_MODELS: [(&str, &str); 2] = [
    (
        "minifasnet_v1se_pad",
        "a25886a85cdcfa2c4ea23edb71de35f250c17827b4cadd253a972b28c80fdf1e",
    ),
    // MediaPipe Face Landmarker v2 bundle, eye-state backend of the presence intent gesture
    // (GitHub #680, ADR 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal").
    (
        "mediapipe_face_landmarker_v2",
        "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff",
    ),
];

/// Length of a hexadecimal SHA-256 digest.
const SHA256_HEX_LEN: usize = 64;

#[derive(Deserialize)]
struct PinFile {
    #[serde(default)]
    models: HashMap<String, PinEntry>,
}

#[derive(Deserialize)]
struct PinEntry {
    id: String,
    sha256: String,
}

fn not_pinned(id: &str, detail: &str) -> InferenceError {
    InferenceError::ManifestNotPinned {
        id: id.to_string(),
        detail: detail.to_string(),
    }
}

fn is_lower_hex_sha256(value: &str) -> bool {
    value.len() == SHA256_HEX_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The compiled allow-list: model id → lowercase SHA-256 of the attested file.
///
/// Errors (`ManifestNotPinned`, fail closed): an embedded manifest that does not parse, a table
/// key that differs from its `id`, a hash that is not 64 lowercase hex characters, or an id
/// compiled in more than once.
pub fn pinned_model_hashes() -> Result<BTreeMap<String, String>, InferenceError> {
    let parsed: PinFile = toml::from_str(PINNED_MANIFEST_SOURCE)
        .map_err(|_| not_pinned("<compiled>", "the embedded manifest does not parse"))?;
    let embedded = parsed.models.into_iter().map(|(key, entry)| {
        let consistent = key == entry.id;
        (key, entry.sha256, consistent)
    });
    let opt_in = PINNED_OPT_IN_MODELS
        .iter()
        .map(|(id, sha256)| ((*id).to_string(), (*sha256).to_string(), true));
    let mut pins = BTreeMap::new();
    for (key, sha256, consistent) in embedded.chain(opt_in) {
        if !consistent {
            return Err(not_pinned(&key, "embedded table key differs from its id"));
        }
        if !is_lower_hex_sha256(&sha256) {
            return Err(not_pinned(&key, "compiled sha256 is not 64 lowercase hex"));
        }
        if pins.insert(key.clone(), sha256).is_some() {
            return Err(not_pinned(&key, "id compiled in more than once"));
        }
    }
    Ok(pins)
}

/// `true` when `filename` is exactly one plain path component (no separator, `.`, `..`, root
/// or empty name), so joining it to the models directory stays inside that directory.
pub(crate) fn is_single_normal_component(filename: &str) -> bool {
    let mut components = Path::new(filename).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    ) && !filename.contains('/')
}

/// Checks every entry of a deployed manifest against the compiled allow-list (ids in sorted
/// order, first defect wins): the table key equals `id`, `filename` is one plain path
/// component, the id is compiled in, and `sha256` equals the compiled value (ASCII
/// case-insensitive, the comparison used when the model bytes are verified).
pub fn check_manifest_pinned(manifest: &ModelManifest) -> Result<(), InferenceError> {
    let pins = pinned_model_hashes()?;
    let mut keys: Vec<&String> = manifest.models.keys().collect();
    keys.sort();
    for key in keys {
        let Some(meta) = manifest.models.get(key) else {
            continue;
        };
        if *key != meta.id {
            return Err(not_pinned(key, "manifest table key differs from its id"));
        }
        if !is_single_normal_component(&meta.filename) {
            return Err(not_pinned(key, "filename is not a single plain file name"));
        }
        let Some(pinned) = pins.get(key) else {
            return Err(not_pinned(key, "id is not in the compiled allow-list"));
        };
        if !pinned.eq_ignore_ascii_case(&meta.sha256) {
            return Err(not_pinned(key, "sha256 differs from the compiled value"));
        }
    }
    Ok(())
}
