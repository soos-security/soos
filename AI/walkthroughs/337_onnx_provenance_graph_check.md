# Walkthrough 337 — Structural provenance check of third-party ONNX models

- **Date**: 2026-12-11
- **Issue**: GitHub #554 (review finding INFR-02, severity LOW, tracking #477, batch 16 #493; no backlog id) — **Branch**: `fix/onnx-provenance-graph-check`
- **Owner decisions** (2026-12-10): Q1 a (keep the fork file, add a structural graph comparison that fails on any
  difference), Q2 a (document SCRFD as an unverified third-party file for now), Q3 a (downloads allowed in a
  temporary directory), Q4 a (state only what is proven), Q5 a (manifest invariant: official host or structural
  digest), Q6 a (after batches 8 and 9; launched by the owner with the P3 issues on 2026-12-11)
- **ADR**: 2026-12-11 "Structural Provenance Check of Third-Party ONNX Models" — **Matrix criteria**: OGP1–OGP9

## 1. Context

The shipped PAD model `minifasnet_v2_80x80.onnx` is the ONNX export of a personal GitHub fork
(QingHeYang/Silent-Face-Anti-Spoofing-onnx) and the SCRFD detector a personal Hugging Face re-upload
(`ykk648/face_lib`). The SHA-256 pins prove the files never changed after review, not that they are the upstream
networks. The only evidence for PAD, `scripts/compare_pad_models.py`, compared the sorted initializer values and
the softmax outputs on 156 fixed inputs. A graph with the same weights plus a trigger branch whose constants sit in
`Constant` nodes would have passed, while ADR 2026-10-01 and `models/README.md` §4 said "the fork files are the
upstream models". Nothing checked SCRFD.

## 2. Change

- `scripts/onnx_graph_digest.py` (new, Python standard library only): a minimal protobuf reader against the public
  `onnx.proto` field numbers builds a canonical form of the model and its SHA-256, the *structural digest*:
  operator set imports; graph inputs and outputs (element type, static dimensions, symbolic dimension as `?`);
  every node in file order (domain, op type, overload, every attribute with its exact value, `Constant` tensors
  included, input and output edges under canonical names such as `input:0`, `node:12:0`, `init:3:1`); every used
  initializer by element type, dimensions and SHA-256 of its exact little-endian bytes, whatever protobuf field
  stored them (`raw_data`, `float_data`, `int32_data`, ...); unused initializers. Names, producer, `ir_version`,
  doc strings, `metadata_props` and `value_info` are ignored: they do not change what is computed. External or
  segmented data, sparse initializers, subgraph / type-proto / reference attributes, functions, training info, a
  node reading an undefined tensor, a tensor produced twice and malformed protobuf fail closed (exit 2). CLI:
  `MODEL...` prints digests, `--compare REF CAND` exits 0 / 1, `--self-test`.
- `scripts/compare_pad_models.py`: compares the two graphs structurally first and exits 1 on any difference, before
  importing numpy or onnxruntime; `--structure-only` stops there.
- `scripts/convert_pad_models.py`: computes the structural digest of each export and exits 1 when it differs from
  `EXPECTED_STRUCTURAL_DIGESTS`.
- `models/manifest.toml`: `minifasnet_v2_pad` gains the provenance keys the optional V1SE entry already had
  (upstream repository, commit, weights URL and SHA-256, conversion script, `converted_sha256`) plus
  `structural_digest`; `scrfd_500m_kps` gains `provenance = "unverified-third-party"`.
  `models/optional_models.toml`: `minifasnet_v1se_pad` gains `structural_digest`. The keys are informational: both
  manifest parsers ignore them and the compiled allow-list (`crates/inference-ort/src/pinned.rs`) reads only `id`
  and `sha256`. No SHA-256, size or golden logit changed.
- `models/README.md` §4, `Docs/INFERENCE_ORT_CRATE.md`, `AI/DECISIONS.md` (new ADR, note on ADR 2026-10-01 item 1).

## 3. Measurement (owner decision Q3)

Nothing new was downloaded: the evaluation venv (torch 2.5.1+cpu, onnx 1.17.0, onnxruntime 1.20.1, numpy 2.1.3)
and the upstream files of walkthrough 161 were already on the machine; their SHA-256 match the pins of
`convert_pad_models.py` (`a5eb02e1...`, `84ee1d37...`, `MiniFASNet.py` `e498c4ec...`).

| Step | Result |
|---|---|
| `convert_pad_models.py` in a fresh temporary work directory (removed afterwards) | byte-identical exports, SHA-256 `49f0072a...ca7156a` (V2) and `335ddec8...cbc072` (V1SE), as in walkthrough 161; both digests "matches" |
| Structural digest, conversion and fork V2 (fork exported by torch 2.8.0) | `c1eff45dec76268f2c4e461a46e0d8a0bd41688a7c0b448e930da77b03866a7e` for both, 104 nodes, 137 initializers |
| Structural digest, conversion and fork V1SE | `856f90b5c00d94194aa294f5f8b814859ca8c30b72ebd2c6125abfb9160c5ded` for both, 122 nodes, 149 initializers |
| Deployed `/var/lib/soos/models/minifasnet_v2_80x80.onnx` | SHA-256 `0cbe5cae...` = the fork file |
| Cross-check with the `onnx` package | same node count, same op-type sequence, same initializer count, opset 11 for both pairs |
| V2 conversion with an output-neutral `Constant` (zeros) + `Add` appended (temporary file) | `compare_pad_models.py --structure-only` exits 1, "graph structure DIFFERS" |
| Full `compare_pad_models.py` run, V2 | structure identical, then 0 weight delta and 0 softmax difference on 156 inputs per convention |

So the fork files have exactly the graph and the weights of the reproducible upstream conversions. The structural
proof that Q4 said was missing now exists, so the documents state it with the digest as evidence rather than
falling back to "weights and sampled outputs identical".

## 4. Tests

`tests/invariants/src/onnx_provenance_contract.rs` (new, OGP1–OGP6). OGP2 and OGP3 encode tiny ONNX models with
their own Rust protobuf encoder, independent of the Python tool. Red phase, with the implementation files of
`origin/main`: OGP2, OGP4, OGP5 and OGP6 failed (no `--structure-only`, no `structural_digest`, no `provenance`
marker, no ADR); OGP1 and OGP3 need the new script.

Candid-review follow-up (OGP8, OGP9). The reader kept only the last occurrence of a single-valued field, while
ONNX Runtime merges repeated embedded messages (`graph`, `type`, `shape`, a tensor attribute): a crafted file could
carry nodes the digest never saw. Every single-valued field read now fails closed (exit 2, the error names the
field) when it appears more than once. A graph input with the name of an initializer (a default the caller may
override) was dropped from the canonical form; it is now recorded under `overridable_initializers`, emitted only
when present, so the pinned PAD digests are unchanged (re-measured: V2 still `c1eff45d...`). The digest of
`sface_2021dec.onnx`, which lists its initializers as inputs, changes; it comes from the official OpenCV host and
records no structural digest. Red phase: OGP1 (four new self-test cases), OGP8 and OGP9 failed before the fix.

## 5. Deferred and residuals

- SCRFD stays an unverified third-party file (Q2 a). A structural comparison with, or re-sourcing from, an official
  InsightFace release is deferred; the invariant pins the unverified set to `scrfd_500m_kps`, so a new unverified
  model needs a new ADR.
- The digest proves that two files are the same graph; it does not review the upstream network itself.
- The PAD digests are verified manually (OGP7); CI checks that they are recorded and pinned, not that the files
  match, because the models and the torch toolchain are not available in CI.
