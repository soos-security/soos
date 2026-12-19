# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/blink-eye-state-model`
- **Base (merge-base)**: `1a348cc3` (= `origin/main` after the second rebase; earlier reviews at `e0a52290` and `4402347a`)
- **Reviewed commits**: `de71e74b` (feature), `2bf39fba` (fixes), `c22bd761` (rebase artifact removed), the second rebase of `834f1c88`, `3f68cad0`, `068bde43`; earlier reports `ea426f5c`, `3b092dbe`, `946d4852`, `75fd5f2a`
- **Reviewed-Diff-Fingerprint**: `6436df6b7930ebed32b3359ebd3ec3e965cdc700ba8c018ccfb8e39193a0bd46`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`,
  `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/walkthroughs/450_eye_state_model.md`, `Cargo.lock`, `Cargo.toml`,
  `Docs/INFERENCE_ORT_CRATE.md`, `Docs/INTENT_CRATE.md`, `Docs/README.md`,
  `Docs/TFLITE_ONNX_CRATE.md`, `crates/inference-ort/Cargo.toml`,
  `crates/inference-ort/src/{eye_state.rs,eye_state_model.rs,lib.rs,pinned.rs,registry.rs}`,
  `crates/inference-ort/tests/eye_state_model_tests.rs`, `crates/tflite-onnx/**`,
  `models/{README.md,manifest.toml,optional_models.toml}`, `tests/fixtures/tflite_builder.rs`,
  `tests/invariants/src/{eye_state_model_contract.rs,lib.rs,onnx_provenance_contract.rs}`

## R3. Second Rebase (onto `1a348cc3`, #876)

`git range-diff 4402347a..068bde43 1a348cc3..c22bd761` reports every commit as `=` (identical
patch; only the dropped report commit differs). The per-file comparison of added and removed lines
against the approved diff (`e0a52290..d61e4e48`, report excluded) is identical for all 38 files,
and `git diff origin/main -- AI/DECISIONS.md` is the single eye-state ADR insertion. No
base-induced change needs review; the approval below carries over. No build was run for this
pass (the coordinator runs the invariants lib).

## R2. Status After `068bde43`

- **MAJOR (stale duplicate sonar ADR) — RESOLVED.** `068bde43` deletes the older sonar copy; the
  remaining sonar entry is byte-identical to `origin/main`, and `git diff origin/main -- AI/DECISIONS.md`
  is a single insertion, the eye-state ADR line. The per-file comparison of added and removed lines
  against the approved diff (`e0a52290..d61e4e48`, report excluded) is now identical for all 38
  files, so the approval of sections 0 to 4 applies to the rebased branch unchanged.

## R. Rebase Check (`e0a52290..d61e4e48` -> `4402347a..3f68cad0`)

The approved diff and the rebased diff were compared file by file on their added and removed
lines (report file excluded). 37 of 38 files are identical, code and tests included, so the
approval of sections 0 to 4 carries over for them.

- **[MAJOR] `AI/DECISIONS.md:317` — rebase artifact: a stale duplicate ADR.** The rebased branch
  adds a second `[2026-12-19] Experimental Ultrasonic Sonar Presence Sensing` entry: line 316 is
  the current entry from `origin/main` (22,235 characters, amended by #874) and line 317 is the
  older `e0a52290` version (16,996 characters), re-added by the rebase next to the new eye-state ADR.
  The branch therefore reverts part of #874's ADR amendment by adding a contradicting copy to the
  immutable decision register. Required: delete line 317 (the older sonar entry) so the branch
  only adds the `[2026-12-19] Eye-State Model for the Double-Blink Intent Signal` line, then
  re-run the review.
- No other base-induced difference was found (matrix, AGENTS and ARCHITECTURE trees, Cargo files
  are unchanged relative to the approved diff).

## 0. Re-Review of the Fix Commit `d61e4e48`

This report replaces the first review (CHANGES_REQUESTED, `ea426f5c`) and covers the full diff
`origin/main...HEAD` again; sections 1 to 3 below are the first review, kept for traceability, and
section 4 records the status of each finding after the fix.

- **MAJOR (weight amplification) — RESOLVED.** Every initializer now goes through one
  `push_initializer` that charges a total `MAX_EMITTED_ELEMENTS = 1 << 24` and returns
  `ConvertError::Bounds`; `grep initializers.push` finds that single site only (convert.rs:184).
  Paths checked: `data()` float constants (once per tensor via `emitted`), `int64_init` (Reshape,
  Pad, ReduceSum axes, Slice starts/ends/axes/steps, Squeeze axes), Clip bounds, convolution
  weights. Convolution weights are transposed once per `(weight tensor, depthwise)` and the name
  reused. Dedup key: the transposed layout is a pure function of the weight's own shape
  (`o_dim, kh, kw, i_dim` all from `w.shape`) and of the depthwise flag, so one key cannot stand for
  two layouts. Re-running the reviewer's scratch harness: 1 op 1,000,391 bytes, 16 ops 1,003,949,
  256 ops 1,061,897 (was 256,072,098). What still grows with the operator count is only node bytes
  (names, small attributes, at most 64 inputs per node, at most 4096 operators) and the int64/Clip
  initializers, which are themselves budgeted. Worst-case output is now about 64 MB of
  initializers plus nodes, with a few transient copies in `onnx::model`. New tests EYM13 (256 shared
  convolutions incl. depthwise, a 32-case linear-growth proptest, a budget unit test that also
  checks a refused initializer is not kept) would fail against the previous code.
- **MINOR (pub registry methods) — RESOLVED.** `build_session` and `take_verified_model_bytes` are
  `pub(crate)`; their only callers are in `eye_state_model.rs`.
- **MINOR (pin binding) — RESOLVED.** `from_registry` compares the manifest hash with
  `pinned_model_hashes()` before reading or converting any byte; new EYM8 test builds a valid
  bundle with a matching (tampered) manifest entry, runs `verify_integrity` without
  `verify_pinned`, and expects `ModelCorrupted` "compiled pin".
- **SUGGESTIONS — addressed.** Provenance comment now says the GCS path is versioned, not
  immutable, and names the SHA-256 pins; ADR item (6)(c) asks the wiring PR to measure the crop
  geometry.
- **New SUGGESTION** `crates/tflite-onnx/src/convert.rs` (`store`, `conv_weights`): the converter
  does not refuse a tensor written by two operators (not valid TFLite). If two `DEQUANTIZE` ops wrote
  the same weight tensor, a later convolution would reuse the first transposed copy, the same
  first-writer-wins behaviour that `data()` already had. This is bounded, cannot be reached with
  the pinned graphs (output digests pinned), and changes no security property. A one-line
  single-writer check would make it explicit.
- Test changes in the delta: only additions (EYM8, EYM13) and the comment of
  `OFFICIAL_SOURCE_PREFIXES` (the constant is unchanged); the EYM8 matrix row is extended, not
  narrowed. No assertion removed.
- Checks on `d61e4e48` (sources touched first): `soos-tflite-onnx` 13 integration + 1 unit pass;
  `eye_state_model_tests` 10/10 pass with the real bundle and `SOOS_REQUIRE_REAL_MODELS=1` (EYM9
  digests unchanged); clippy `-D warnings` clean on both crates; invariants `eye_state` 4,
  `onnx_provenance` 8, `business_crates` 1, `model` 35 pass.

## 1. Executive Summary

The change adds the MediaPipe Face Landmarker v2 bundle as an opt-in attested model, a new
dependency-free converter crate `soos-tflite-onnx` (stored-ZIP member lookup, bounded flatbuffer
reader, 21-operator TFLite to ONNX mapping), and the `OrtEyeStateEstimator` backend, with no
daemon wiring. The order of operations is sound: the converter only ever runs, in the backend, on
bytes that `ModelManifest::read_verified_model` (or `verify_integrity`) has hashed against the
registry manifest, and the converted bytes are pinned again. The parser is panic-free on the
inputs tried (proptests, every truncation, real bundle), deterministic, and needs no deflate
(stored members only; any other method is refused).

One MAJOR finding: the converter's memory use is not bounded by its documented bounds. Every
`CONV_2D` / `DEPTHWISE_CONV_2D` emits a fresh transposed copy of its weight tensor that is not
charged to `MAX_CONSTANT_ELEMENTS`, so one weight shared by many operators is amplified
linearly (measured: 1 MB input -> 256 MB output with 256 convolutions; up to 4096 operators x a
weight of up to ~16 MB are accepted). It is not reachable with the pinned bundle, but the crate's
public API promises a bounded conversion of arbitrary input and will run in the root daemon.

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: `crates/inference-ort/tests/eye_state_model_tests.rs` (new),
  `crates/tflite-onnx/tests/it/{bundle_tests.rs,convert_tests.rs,main.rs}` (new),
  `tests/fixtures/tflite_builder.rs` (new), `tests/invariants/src/eye_state_model_contract.rs`
  (new), `tests/invariants/src/lib.rs` (list entry `"tflite-onnx"` + module declaration, additive),
  `tests/invariants/src/onnx_provenance_contract.rs` (constant `OFFICIAL_SOURCE_PREFIXES` 1 -> 2).
- Removed or changed assertions (`^-` with assert/#[test]/proptest!/should_panic): **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance/epsilon): **none**
  (numeric tolerances in `close(...)` are explicit per call: 1e-5 for synthetic graphs, 2e-3 /
  1e-3 / 1e-5 for the real-model goldens, consistent with the ADR's measured 3e-4 px / 2e-6).
- Inline `mod tests` changes: none.
- Contract change to judge: `OFFICIAL_SOURCE_PREFIXES` gains
  `https://storage.googleapis.com/mediapipe-models/`. It is an exact HTTPS prefix with the bucket
  name and trailing slash (no `mediapipe-models-other/` match), justified by ADR 2026-12-19 and the
  official MediaPipe documentation URL, and the entry is additionally SHA-256 pinned in code and
  both converted graphs are pinned. Accepted (see SUGGESTION 4 on the wording "commit-pinned").
  The business-crate list gains `tflite-onnx` (strengthens).
- Process note: the developer states the TDD red-phase order was not strictly followed. The
  resulting tests are discriminating (see Test Integrity), so this is recorded, not a finding.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Order of operations: `OrtEyeStateEstimator::from_registry` -> `take_verified_model_bytes`
  (retained bytes from `verify_integrity`, else `read_verified_model`: bounded read + SHA-256 vs the
  manifest entry) -> `bundle_member` -> `tflite_to_onnx` -> digest vs `LANDMARKS_ONNX_SHA256` /
  `BLENDSHAPES_ONNX_SHA256` -> `build_session`. No path converts unhashed file bytes. The binding of
  the manifest hash to the compiled pin (`PINNED_OPT_IN_MODELS`) depends on the caller having run
  `verify_pinned()`, as for every other model (MINOR 3).
- `take_verified_model_bytes` for another id only consumes retained bytes; the next
  `get_or_load_session` re-reads and re-hashes, so no bypass. `build_session` builds a session from
  arbitrary bytes without hash or shape check and is `pub` although only used in-crate (MINOR 2).
- Blendshape indices 9/10 and the 146-point subset match MediaPipe v0.10.14; EYM9 goldens against
  the TFLite reference interpreter pass on the real bundle (run here with `SOOS_MODELS_DIR` set to
  the downloaded bundle and `SOOS_REQUIRE_REAL_MODELS=1`: 2/2 pass). Left/right are the subject's
  eyes, matching `EyeOpenness` docs; EYM7 uses distinct per-eye values so a swap fails.
- Presence: sigmoid of a finite logit, refused below 0.5; non-finite landmarks, wrong tensor lengths
  and out-of-range openness fail closed with `EyeStateFailed`.
- Determinism / i686: conversion is pure byte and integer work plus bit-exact f16 -> f32 (subnormal
  renormalisation checked by hand: exponent 113-k is correct); no `HashMap`, no float arithmetic on
  weights, `usize` products bounded far below 2^32. Digests are platform-independent.
- Crate registration: `Docs/TFLITE_ONNX_CRATE.md`, `Docs/README.md`, AGENTS.md and ARCHITECTURE.md
  trees, project-facts, forbid-unsafe list (42 -> 43), `#![forbid(unsafe_code)]`; walkthrough 7
  states the `--timings` critical path is unchanged (leaf crate with no dependency built beside
  `ort-sys`), plausible. Matrix IDs EYM1-EYM12 are unique.
- Manifest entry `input_shape = [1, 3, 256, 256]` with `input_layout = "NHWC"` follows the existing
  logical-NCHW convention and passes `validate_session_shapes` in EYM9.

### PAM Concurrency & Deadlines

No change under `crates/pam`, no new thread or runtime. PASS (not applicable).

### Panic Safety & Fail-Closed

- Flatbuffer reader: every read through `get(..)` with `checked_add`; vtable position computed in
  `i64` with checked subtraction; vtable length even, >= 4 and inside the buffer; no recursion
  (tables are followed explicitly, one level per call site); vector sizes `checked_mul` and checked
  against the buffer before any element read; integer vectors bounded (`MAX_RANK`, `MAX_OP_IO`)
  before allocation; tensor/operator/buffer counts bounded before `with_capacity`.
- ZIP: EOCD scan bounded to 65,536 positions, entries <= 64, multi-disk refused, encrypted or
  non-stored (`method != 0` or `compressed != size`) refused, duplicates refused, data must end
  before the EOCD. No decompressor exists.
- Converter: arithmetic under `allow(arithmetic_side_effects)` is on parser-bounded positive
  dimensions; strides/kernels/dilations limited to 1..=64; `VALID` with a window larger than the
  input is an error; axes normalised and range-checked. Tried: every truncation (EYM5), 512 random
  and 512 single-byte corruption cases (pass), real bundle (pass). No `unwrap`/`expect`/indexing in
  production code of the new crate; `eye_state_model.rs` indexing is via `get`.
- PASS, except the allocation amplification below (MAJOR 1), which aborts rather than panics.

### Test Integrity & Anti-Weakening

- No existing assertion removed or changed (step 3 listing empty).
- EYM6 compares ORT execution of converted graphs with reference arithmetic written in the test
  (convolution reference, depthwise, pool, pad, prelu, reductions, slicing), so a wrong transpose,
  padding split or weight layout fails. EYM8 builds a valid bundle whose conversion differs and
  expects the pin mismatch message. EYM9 is gated on the presence of the file and turns into a hard
  failure with `SOOS_REQUIRE_REAL_MODELS=1`; without the model it prints `SKIPPED` and passes, so CI
  without models is green.
- EYM10-EYM12 tie the manifest, the backend pins and the compiled allow-list together.
- Gap: no test asserts a bound on the emitted size relative to `MAX_CONSTANT_ELEMENTS` (MAJOR 1).

### Memory, Bounds & Secrets

- Input bounded (`MAX_BUNDLE_BYTES`, `MAX_TFLITE_BYTES`, model read bound). Constants
  dequantised/decoded are charged to `MAX_CONSTANT_ELEMENTS`.
- **FINDING (MAJOR 1)**: `Converter::conv` allocates `vec![0.0f32; w.values.len()]` and pushes a
  new `float_tensor` initializer for every convolution, without charging `constant_elements`, and
  outputs may be shared, so N operators referencing one weight produce N copies. Reproduced with a
  scratch harness outside the repository using the branch's own `tflite_builder` fixture: one
  500x500 float32 weight (1,000,380-byte model) -> output 1,000,391 bytes (1 op), 16,004,520
  (16 ops), 256,072,098 (256 ops). The accepted worst case is about 4096 x 16 MB plus the copies
  made by `onnx::model` (graph then model buffer), i.e. tens of GB, an allocation failure that
  aborts the process. `lib.rs:17` and `lib.rs:49` document the conversion as bounded.
- Crop input and ORT outputs are wiped (`Zeroizing`, `ZeroizingOutputs`); nothing is logged
  (EYM12 grep, and read by hand). Converted ONNX bytes are model weights, not secrets.

### Supply Chain & Automation

- No new external crate: `soos-tflite-onnx` has an empty `[dependencies]`; `proptest = "1"` as a
  dev-dependency follows the existing crates. `Cargo.lock` gains only the workspace member.
- Model download: `scripts/download_models.sh` reads `optional_models.toml` generically (HTTPS
  only, size-bounded, SHA-256 checked), so no script change is needed.
- Licence evidence: weights Apache-2.0 per the two model cards; training data recorded as Google's
  own captures per the model cards' "Training data" sections, worded as sourced from the cards, not
  as an independent audit. The MediaPipe landmark subset is cited from Apache-2.0 sources. No
  overclaim found.

### English-Only Policy

All added code, comments, docs, matrix rows and the commit message are English. PASS.

## 4. Detailed Findings & Action Items (first review; status after `d61e4e48`: MAJOR and both MINOR resolved, suggestions addressed, see section 0)

- **[MAJOR]** `crates/tflite-onnx/src/convert.rs:565`, `:585`, `:614` — each convolution emits a
  new transposed weight initializer that is not charged to `MAX_CONSTANT_ELEMENTS`; a weight shared
  by many operators is amplified linearly (measured 256x with 256 ops; up to 4096x of ~16 MB
  accepted), contradicting the bounded-conversion contract of `lib.rs:17`/`:49` for a crate that
  will run inside the root daemon. Not reachable with the pinned bundle. Required: charge every
  emitted float initializer (transposed weights included) to the constant budget, or emit the
  transposed weight once per weight tensor index and reuse its name, and add a test that a graph
  reusing one weight in many convolutions is refused with `ConvertError::Bounds` (or converts with
  one copy).
- **[MINOR]** `crates/inference-ort/src/registry.rs:260` and `:289` — `build_session` (builds a
  session from arbitrary bytes, without hash or manifest shape check) and
  `take_verified_model_bytes` are `pub` but only used inside the crate. Make them `pub(crate)` so no
  external consumer gets an unattested session path.
- **[MINOR]** `crates/inference-ort/src/eye_state_model.rs:186`-`195` — `from_registry` trusts the
  registry manifest hash; the tie to the compiled pin relies on the caller having called
  `verify_pinned()`. Since the converter runs on these bytes, check the entry's `sha256` against
  `pinned_model_hashes()` inside `from_registry` (cheap defence in depth), or make it an explicit
  requirement of the daemon wiring change with a test there.
- **[SUGGESTION]** `tests/invariants/src/onnx_provenance_contract.rs:34` — the comment says
  "commit-pinned files"; the GCS path is versioned (`float16/1`) but not immutable. The SHA-256 pin
  is the real guard; consider wording "versioned official path, SHA-256 pinned".
- **[SUGGESTION]** `crates/inference-ort/src/eye_state_model.rs` — the mesh receives the tight
  SCRFD-aligned 112x112 crop upscaled to 256, not MediaPipe's enlarged face ROI, and the blendshape
  input is in 256-pixel crop space. EYM9 checks the graphs, not this pipeline geometry; the wiring
  change (ADR item (6)) should measure it on real frames before thresholds are trusted.

## 5. Final Verdict

**VERDICT: APPROVED**
