# `soos-tflite-onnx` Crate — In-Memory TFLite to ONNX Converter

## 1. Purpose

The eye-state model of the presence intent gesture (GitHub #680, ADR 2026-12-19 "Eye-State Model
for the Double-Blink Intent Signal") is Google's MediaPipe Face Landmarker v2 bundle
(`face_landmarker.task`, Apache-2.0). It ships as TFLite flatbuffers inside a stored ZIP archive,
while soos runs every model with ONNX Runtime on the CPU (`AGENTS.md`), and no official ONNX export
exists. Trusting a third-party ONNX re-export would need a new unverified-file exception of the
provenance rule (GitHub #554); running a Python converter at install time would break the
Python-free model download (`scripts/download_models.sh`, GitHub #167).

This crate converts the attested bundle **in memory**, when `soos-inference-ort` loads it:

- `bundle_member(bundle, name)` returns the bytes of one stored member of the `.task` archive;
- `tflite_to_onnx(tflite)` returns the bytes of an ONNX `ModelProto` (IR 7, opset 13).

The bundle is SHA-256-attested before it reaches the converter (`models/optional_models.toml` and
the compiled allow-list), and `soos-inference-ort` pins the SHA-256 of each converted graph, so a
change of this converter is a reviewed change of the graph that runs.

## 2. Scope (closed)

- One subgraph, static positive dimensions, rank at most 6, float32 activations, float32 or float16
  constants (`DEQUANTIZE` of a float16 constant is folded into a float32 initializer), no sparse
  tensor, no buffer outside the flatbuffer, no custom operator.
- The 21 builtin operators the two graphs use: `ADD`, `CONCATENATION`, `CONV_2D`,
  `DEPTHWISE_CONV_2D`, `DEQUANTIZE`, `DIV`, `LOGISTIC`, `MAX_POOL_2D`, `MEAN`, `MUL`, `NEG`, `PAD`,
  `PRELU`, `RESHAPE`, `RSQRT`, `SQRT`, `SQUARED_DIFFERENCE`, `STRIDED_SLICE` (no ellipsis, new-axis
  or offset; positive strides), `SUB`, `SUM`, `TRANSPOSE`; fused activations none, `RELU`,
  `RELU6`, `RELU_N1_TO_1`, `TANH`. Anything else is `ConvertError::Unsupported`.
- Layout: every tensor keeps its TFLite (channels-last) shape. Convolutions and pooling are emitted
  as `Transpose` to NCHW, the ONNX operator, `Transpose` back; TensorFlow `SAME` padding is computed
  from the static shapes, and every convolution or pool output shape is checked against the TFLite
  tensor (`ConvertError::Graph` on a mismatch).
- Graph inputs are named `input_0`, … and outputs `output_0`, … in TFLite order. The output is
  deterministic (same input, same bytes).

## 3. Bounds and safety

`#![forbid(unsafe_code)]`, no dependency, no I/O, no clock, no logging. Every flatbuffer and ZIP
read is bounds-checked and returns an error instead of panicking. Bounds: bundle and TFLite input
16 MiB, 64 bundle members, 4,096 tensors and operators, 64 inputs or outputs per operator, rank 6,
2^24 elements per tensor, 2^23 float constant elements per graph, and 2^24 initializer elements
emitted per ONNX graph (`MAX_EMITTED_ELEMENTS`). A convolution weight shared by several operators is
transposed to the ONNX layout and emitted once, so reusing one weight across many operators grows
the output by the operator nodes only, never by a copy of the weight per operator.

## 4. Verification

- `crates/tflite-onnx/tests/it` (EYM1-EYM5, EYM13): bundle lookup and refusals (missing, duplicated,
  compressed, truncated, out-of-range, oversized), deterministic emission, unsupported constructs,
  inconsistent graphs, every truncation of a valid model, and property tests on arbitrary and
  corrupted bytes (no panic); a weight shared by up to 256 convolutions is emitted once and the
  emitted-element budget refuses beyond its limit (EYM13). Synthetic models come from `tests/fixtures/tflite_builder.rs`.
- `crates/inference-ort/tests/eye_state_model_tests.rs` (EYM6-EYM9): converted graphs run in ONNX
  Runtime against reference arithmetic for every operator family, and the real bundle reproduces
  the TFLite reference interpreter on fixed inputs.
- Offline, the conversion of both real graphs was compared with the TFLite reference interpreter
  (ai-edge-litert 2.x, default delegates off) on random and face inputs: largest difference
  3e-4 pixel on landmark coordinates of up to about 215 pixels, 2e-6 on blendshape scores
  (walkthrough 450). The developer example
  `cargo run -p soos-tflite-onnx --example convert_task_member -- <bundle> <member> <out.onnx>`
  writes one conversion to disk for such comparisons.

## 5. Dependents

Only `soos-inference-ort` (`eye_state_model.rs`). The crate is a leaf: it compiles in well under a
second and is not on the workspace build critical path (`ort`/`ort-sys` dominate the path of
`soos-inference-ort`).
