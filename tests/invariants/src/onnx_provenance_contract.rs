//! Structural provenance of third-party ONNX models (GitHub #554, review finding INFR-02;
//! ADR 2026-12-11 "Structural Provenance Check of Third-Party ONNX Models"; rows OGP1-OGP9).
//!
//! A SHA-256 pin proves a model file never changed after review, not that the pinned file is the
//! upstream network. Comparing weights and sampled outputs cannot exclude a trigger branch whose
//! constants live in `Constant` nodes, so `scripts/onnx_graph_digest.py` computes a canonical,
//! name-independent digest of the whole graph (operator sets, inputs and outputs, every node with
//! its edges and attributes, every initializer by exact bytes), and
//! `scripts/compare_pad_models.py` refuses any structural difference before it compares outputs.
//! Every model the repository attests comes from an allowlisted official host, records the
//! structural digest of the reproducible conversion it equals, or is the one documented
//! unverified third-party file (SCRFD, owner decision 2026-12-10).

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
use std::process::{Command, Output};

use crate::installer_contract::scratch_dir;
use crate::remote_companion_contract::{read, workspace_root};

const DIGEST_SCRIPT: &str = "scripts/onnx_graph_digest.py";
const COMPARE_SCRIPT: &str = "scripts/compare_pad_models.py";
const CONVERSION_SCRIPT: &str = "scripts/convert_pad_models.py";
const MANIFESTS: [&str; 2] = ["models/manifest.toml", "models/optional_models.toml"];
/// Official publishers whose files need no structural attestation. Hugging Face sources are
/// commit-pinned. The second entry is Google's MediaPipe model bucket, the source the MediaPipe
/// documentation names, added for the Face Landmarker bundle of the eye-state backend (GitHub
/// #680, ADR 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal"): its path is
/// versioned (`float16/1/`) but not immutable, so the protection is the SHA-256 pin of the file
/// (manifest and compiled allow-list) plus the pinned digests of its in-memory conversion
/// (`eye_state_model_contract`, EYM10).
const OFFICIAL_SOURCE_PREFIXES: [&str; 2] = [
    "https://huggingface.co/opencv/",
    "https://storage.googleapis.com/mediapipe-models/",
];
/// The only attested models allowed to stay unverified third-party files (owner decision
/// 2026-12-10, #554 Q2): adding one needs a new ADR and a change here.
const UNVERIFIED_THIRD_PARTY: [&str; 1] = ["scrfd_500m_kps"];
const ADR_TITLE: &str = "Structural Provenance Check of Third-Party ONNX Models";

// ---------------------------------------------------------------------------------------------
// Minimal ONNX (protobuf) encoder, independent of the Python tool under test
// ---------------------------------------------------------------------------------------------

fn varint(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return out;
        }
        out.push(byte | 0x80);
    }
}

fn field_len(number: u64, payload: &[u8]) -> Vec<u8> {
    let mut out = varint((number << 3) | 2);
    out.extend(varint(payload.len() as u64));
    out.extend_from_slice(payload);
    out
}

fn field_int(number: u64, value: u64) -> Vec<u8> {
    let mut out = varint(number << 3);
    out.extend(varint(value));
    out
}

fn field_str(number: u64, text: &str) -> Vec<u8> {
    field_len(number, text.as_bytes())
}

/// FLOAT `TensorProto` with raw little-endian data.
fn tensor(name: &str, values: &[f32]) -> Vec<u8> {
    let mut out = field_int(1, values.len() as u64);
    out.extend(field_int(2, 1));
    out.extend(field_str(8, name));
    let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    out.extend(field_len(9, &raw));
    out
}

/// FLOAT tensor `ValueInfoProto` of shape `[len]`.
fn value_info(name: &str, len: u64) -> Vec<u8> {
    let dim = field_len(1, &field_int(1, len));
    let tensor_type = [field_int(1, 1), field_len(2, &dim)].concat();
    [
        field_str(1, name),
        field_len(2, &field_len(1, &tensor_type)),
    ]
    .concat()
}

fn node(op: &str, inputs: &[&str], outputs: &[&str], name: &str, attrs: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for input in inputs {
        out.extend(field_str(1, input));
    }
    for output in outputs {
        out.extend(field_str(2, output));
    }
    out.extend(field_str(3, name));
    out.extend(field_str(4, op));
    out.extend_from_slice(attrs);
    out
}

/// `Constant` node attribute `value` holding a FLOAT tensor.
fn constant_attr(values: &[f32]) -> Vec<u8> {
    let attr = [
        field_str(1, "value"),
        field_int(20, 4),
        field_len(5, &tensor("", values)),
    ]
    .concat();
    field_len(5, &attr)
}

fn model(nodes: &[Vec<u8>], initializer: &[u8], input: &str, output: &str) -> Vec<u8> {
    let mut graph = Vec::new();
    for n in nodes {
        graph.extend(field_len(1, n));
    }
    graph.extend(field_str(2, "g"));
    graph.extend(field_len(5, initializer));
    graph.extend(field_len(11, &value_info(input, 2)));
    graph.extend(field_len(12, &value_info(output, 2)));
    [
        field_int(1, 7),
        field_str(2, "contract"),
        field_len(7, &graph),
        field_len(8, &field_int(2, 11)),
    ]
    .concat()
}

/// `y = x * w`.
fn plain_model(x: &str, w: &str, y: &str) -> Vec<u8> {
    model(
        &[node("Mul", &[x, w], &[y], "mul0", &[])],
        &tensor(w, &[1.0, 2.0]),
        x,
        y,
    )
}

/// `y = x * w + Constant(trigger)`: same initializers as [`plain_model`], extra branch.
fn trojan_model(trigger: f32) -> Vec<u8> {
    model(
        &[
            node("Mul", &["x", "w"], &["m"], "mul0", &[]),
            node(
                "Constant",
                &[],
                &["c"],
                "c0",
                &constant_attr(&[0.0, trigger]),
            ),
            node("Add", &["m", "c"], &["y"], "add0", &[]),
        ],
        &tensor("w", &[1.0, 2.0]),
        "x",
        "y",
    )
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).expect("write model");
    path
}

fn python(script: &str, args: &[&std::ffi::OsStr]) -> Output {
    Command::new("python3")
        .arg("-I")
        .arg(workspace_root().join(script))
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("run {script}: {e}"))
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn compare_structure(reference: &Path, candidate: &Path) -> Output {
    python(
        COMPARE_SCRIPT,
        &[
            "--structure-only".as_ref(),
            "--reference".as_ref(),
            reference.as_os_str(),
            "--candidate".as_ref(),
            candidate.as_os_str(),
        ],
    )
}

// ---------------------------------------------------------------------------------------------
// Manifest helpers
// ---------------------------------------------------------------------------------------------

/// `(id, key = value lines)` of every `[models.<id>]` table.
fn model_tables(toml: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut tables: Vec<(String, Vec<(String, String)>)> = Vec::new();
    let mut current: Option<usize> = None;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            current = line
                .strip_prefix("[models.")
                .and_then(|rest| rest.strip_suffix(']'))
                .map(|id| {
                    tables.push((id.to_string(), Vec::new()));
                    tables.len() - 1
                });
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let (Some(index), Some((key, value))) = (current, line.split_once('=')) {
            tables[index].1.push((
                key.trim().to_string(),
                value.trim().trim_matches('"').to_string(),
            ));
        }
    }
    tables
}

fn key<'a>(entries: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let found: Vec<&str> = entries
        .iter()
        .filter(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
        .collect();
    assert!(found.len() <= 1, "duplicate key {name}");
    found.first().copied()
}

fn is_lower_hex_64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

// ---------------------------------------------------------------------------------------------
// Contracts
// ---------------------------------------------------------------------------------------------

/// OGP1: the stdlib-only digest tool passes its own self-test (renaming keeps the digest; an
/// extra branch, swapped edges, another operator, one changed weight or constant change it;
/// external data fails closed).
#[test]
fn test_ogp1_graph_digest_self_test_passes() {
    let out = python(DIGEST_SCRIPT, &["--self-test".as_ref()]);
    assert!(out.status.success(), "self-test failed:\n{}", text(&out));
    assert!(!text(&out).contains("FAIL"), "{}", text(&out));
}

/// OGP2: two graphs with identical initializers, one with an extra `Constant` + `Add` trigger
/// branch, are refused by `compare_pad_models.py` (non-zero exit, before any onnxruntime import)
/// and by `onnx_graph_digest.py --compare`; renamed tensors and nodes still compare equal.
#[test]
fn test_ogp2_compare_refuses_an_extra_constant_branch_with_identical_initializers() {
    let dir = scratch_dir("ogp2");
    let base = write(&dir, "base.onnx", &plain_model("x", "w", "y"));
    let renamed = write(&dir, "renamed.onnx", &plain_model("in", "weights", "out"));
    let trojan = write(&dir, "trojan.onnx", &trojan_model(1000.0));
    let retuned = write(&dir, "retuned.onnx", &trojan_model(999.0));

    let out = compare_structure(&base, &trojan);
    assert_eq!(
        out.status.code(),
        Some(1),
        "trojan accepted:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("DIFFERS"), "{}", text(&out));

    let out = compare_structure(&trojan, &retuned);
    assert_eq!(
        out.status.code(),
        Some(1),
        "changed Constant accepted:\n{}",
        text(&out)
    );

    let out = python(
        DIGEST_SCRIPT,
        &["--compare".as_ref(), base.as_os_str(), trojan.as_os_str()],
    );
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));

    let out = compare_structure(&base, &renamed);
    assert!(
        out.status.success(),
        "renamed graph refused:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("identical"), "{}", text(&out));
    fs::remove_dir_all(&dir).ok();
}

/// OGP3: a malformed or unsupported file fails closed (exit 2), never compares equal.
#[test]
fn test_ogp3_malformed_model_fails_closed() {
    let dir = scratch_dir("ogp3");
    let base = write(&dir, "base.onnx", &plain_model("x", "w", "y"));
    let mut truncated = plain_model("x", "w", "y");
    truncated.truncate(truncated.len() - 3);
    let truncated = write(&dir, "truncated.onnx", &truncated);
    for out in [
        python(
            DIGEST_SCRIPT,
            &[
                "--compare".as_ref(),
                base.as_os_str(),
                truncated.as_os_str(),
            ],
        ),
        compare_structure(&base, &truncated),
    ] {
        assert_eq!(
            out.status.code(),
            Some(2),
            "malformed model not refused:\n{}",
            text(&out)
        );
    }
    fs::remove_dir_all(&dir).ok();
}

/// OGP8: a single-valued embedded message repeated in the file (here a second `graph` field
/// carrying a hidden node) is merged by ONNX Runtime, so both scripts refuse it (exit 2, the
/// error names the field) instead of digesting only the last occurrence.
#[test]
fn test_ogp8_repeated_single_valued_field_fails_closed() {
    let dir = scratch_dir("ogp8");
    let base = write(&dir, "base.onnx", &plain_model("x", "w", "y"));
    let hidden = field_len(
        1,
        &node(
            "Constant",
            &[],
            &["h"],
            "hidden",
            &constant_attr(&[0.0, 1.0]),
        ),
    );
    let mut merged = plain_model("x", "w", "y");
    merged.extend(field_len(7, &hidden));
    let merged = write(&dir, "merged.onnx", &merged);

    let out = python(DIGEST_SCRIPT, &[merged.as_os_str()]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(text(&out).contains("graph"), "{}", text(&out));
    for out in [
        python(
            DIGEST_SCRIPT,
            &["--compare".as_ref(), base.as_os_str(), merged.as_os_str()],
        ),
        compare_structure(&base, &merged),
    ] {
        assert_eq!(
            out.status.code(),
            Some(2),
            "repeated graph field not refused:\n{}",
            text(&out)
        );
    }
    fs::remove_dir_all(&dir).ok();
}

/// OGP9: an initializer that is also listed as a graph input (a caller may override it) does
/// not digest like the same graph where the initializer is a fixed constant.
#[test]
fn test_ogp9_initializer_listed_as_graph_input_changes_the_digest() {
    let dir = scratch_dir("ogp9");
    let base = write(&dir, "base.onnx", &plain_model("x", "w", "y"));
    let mut graph = field_len(1, &node("Mul", &["x", "w"], &["y"], "mul0", &[]));
    graph.extend(field_str(2, "g"));
    graph.extend(field_len(5, &tensor("w", &[1.0, 2.0])));
    graph.extend(field_len(11, &value_info("x", 2)));
    graph.extend(field_len(11, &value_info("w", 2)));
    graph.extend(field_len(12, &value_info("y", 2)));
    let overridable = [
        field_int(1, 7),
        field_str(2, "contract"),
        field_len(7, &graph),
        field_len(8, &field_int(2, 11)),
    ]
    .concat();
    let overridable = write(&dir, "overridable.onnx", &overridable);

    let out = python(
        DIGEST_SCRIPT,
        &[
            "--compare".as_ref(),
            base.as_os_str(),
            overridable.as_os_str(),
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(1),
        "overridable initializer accepted:\n{}",
        text(&out)
    );
    let out = compare_structure(&base, &overridable);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    fs::remove_dir_all(&dir).ok();
}

/// OGP4: every attested model (shipped and opt-in manifests) comes from an allowlisted official
/// host, or records the structural digest of the reproducible conversion it equals (pinned in the
/// conversion script too), or is the single documented unverified third-party file.
#[test]
fn test_ogp4_every_attested_model_is_official_or_structurally_attested() {
    let conversion = read(CONVERSION_SCRIPT);
    let mut unverified = Vec::new();
    for manifest in MANIFESTS {
        for (id, entries) in model_tables(&read(manifest)) {
            let source = key(&entries, "source_url").unwrap_or_default();
            if OFFICIAL_SOURCE_PREFIXES
                .iter()
                .any(|p| source.starts_with(p))
            {
                continue;
            }
            if let Some(digest) = key(&entries, "structural_digest") {
                assert!(
                    is_lower_hex_64(digest),
                    "{manifest} {id}: bad structural_digest"
                );
                let script = key(&entries, "conversion_script")
                    .unwrap_or_else(|| panic!("{manifest} {id}: no conversion_script"));
                assert_eq!(script, CONVERSION_SCRIPT, "{manifest} {id}");
                assert!(
                    conversion.contains(digest),
                    "{manifest} {id}: {CONVERSION_SCRIPT} does not pin structural digest {digest}"
                );
                let converted = key(&entries, "converted_sha256")
                    .unwrap_or_else(|| panic!("{manifest} {id}: no converted_sha256"));
                assert!(is_lower_hex_64(converted), "{manifest} {id}");
                let weights = key(&entries, "upstream_weights_sha256")
                    .unwrap_or_else(|| panic!("{manifest} {id}: no upstream_weights_sha256"));
                assert!(
                    conversion.contains(weights),
                    "{manifest} {id}: upstream weights {weights} not pinned by the conversion"
                );
                continue;
            }
            assert_eq!(
                key(&entries, "provenance"),
                Some("unverified-third-party"),
                "INVARIANT VIOLATION (#554): {manifest} {id} ({source}) is neither from an \
                 official host nor structurally attested nor marked unverified"
            );
            unverified.push(id);
        }
    }
    assert_eq!(
        unverified, UNVERIFIED_THIRD_PARTY,
        "INVARIANT VIOLATION (#554): the unverified third-party set changed without an ADR"
    );
}

/// OGP5: both PAD exports record the measured structural digest, and the scripts wire the check:
/// the conversion compares its output with the pinned digest, the comparison runs the structural
/// check first and exits non-zero on a difference.
#[test]
fn test_ogp5_pad_models_record_their_structural_digest_and_scripts_enforce_it() {
    let expected = [
        (
            "models/manifest.toml",
            "minifasnet_v2_pad",
            "c1eff45dec76268f2c4e461a46e0d8a0bd41688a7c0b448e930da77b03866a7e",
        ),
        (
            "models/optional_models.toml",
            "minifasnet_v1se_pad",
            "856f90b5c00d94194aa294f5f8b814859ca8c30b72ebd2c6125abfb9160c5ded",
        ),
    ];
    for (manifest, id, digest) in expected {
        let tables = model_tables(&read(manifest));
        let (_, entries) = tables
            .iter()
            .find(|(t, _)| t == id)
            .unwrap_or_else(|| panic!("{manifest}: no {id}"));
        assert_eq!(key(entries, "structural_digest"), Some(digest), "{id}");
    }
    let conversion = read(CONVERSION_SCRIPT);
    assert!(
        conversion.contains("onnx_graph_digest"),
        "conversion must compute the digest"
    );
    assert!(
        conversion.contains("EXPECTED_STRUCTURAL_DIGESTS"),
        "conversion must pin digests"
    );
    let compare = read(COMPARE_SCRIPT);
    assert!(
        compare.contains("onnx_graph_digest"),
        "comparison must run the structural check"
    );
    assert!(
        compare.contains("--structure-only"),
        "comparison must offer --structure-only"
    );
}

/// OGP6: documentation matches the proof: the ADR exists, README section 4 no longer claims the
/// fork files are the upstream models on weights and sampled outputs alone, names the structural
/// digest and documents SCRFD as an unverified third-party file.
#[test]
fn test_ogp6_documentation_states_what_is_proven() {
    let decisions = read("AI/DECISIONS.md");
    assert!(decisions.contains(ADR_TITLE), "missing ADR \"{ADR_TITLE}\"");
    let readme = read("models/README.md");
    assert!(
        !readme.contains("The fork ONNX files are therefore the upstream models."),
        "README still bases the equivalence claim on weights and sampled outputs only"
    );
    assert!(
        readme.contains("onnx_graph_digest.py"),
        "README must name the digest tool"
    );
    assert!(
        readme.contains("structural digest"),
        "README must cite the structural digest"
    );
    assert!(
        readme.contains("unverified third-party"),
        "README must document SCRFD as an unverified third-party file"
    );
}
