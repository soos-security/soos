# Walkthrough 450 — Eye-state model of the double-blink intent signal (GitHub #680, slice 2b)

- **Date**: 2026-12-19
- **Issue**: GitHub #680 (slice 2b, model and backend) — **Branch**: `feat/blink-eye-state-model`
- **ADR**: 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal"
- **Matrix criteria**: EYM1–EYM13 verified (EYM9 locally, with the real bundle)
- **Behaviour**: unchanged for every installed system. The model is attested in the opt-in
  manifest and a backend exists, but `soos-daemon` does not load it yet: with
  `presence_intent = "double_blink"` presence still fails closed (`Aborted(ModelUnavailable)`)

## 1. Context

Walkthroughs 355 and 402 delivered the gesture machine (`soos-intent`), the `EyeStateEstimator`
seam on the 112×112 aligned crop and the daemon burst, with no real backend. The owner accepted a
1 to 4 MB model on 2026-12-12 and approved the download on 2026-12-19. The brief required a
permissive licence for the weights **and** the training data, an official pinned source, ONNX
Runtime on the CPU, an input derivable from the existing pipeline, and no daemon wiring yet (the
sonar integration branch is changing the presence worker).

## 2. Model choice

Google's **MediaPipe Face Landmarker v2** bundle `face_landmarker.task` (float16, version 1,
3,758,596 bytes, SHA-256 `64184e22…bc9ff`), from Google's MediaPipe model bucket, byte-identical to
the Hugging Face `litert-community` copy. Licence and training data come from the two Google model
cards shipped next to it (Apache-2.0; Google's own smartphone and lab captures). Blendshape V2
returns `eyeBlinkLeft` / `eyeBlinkRight` scores in `[0, 1]` directly, so no eye-aspect threshold
has to be invented. Rejected candidates and the reasons are in the ADR item (3).

The downloads were kept outside the repository (`/home/willi363/projet/soos-680-dl`, each in its
own directory, inspected only with scripts run from elsewhere with `python -I`); the scratch
files were deleted at the end, only the bundle and the two model cards are kept there.

## 3. Conversion in memory (`soos-tflite-onnx`)

No official ONNX export exists; a third-party ONNX file would need a new unverified-provenance
exception, and a Python conversion would break the Python-free download script. The new pure crate
reads the stored ZIP member and the TFLite flatbuffer with bounds-checked readers and emits ONNX
(IR 7, opset 13) for the 21 operators the two graphs use, keeping the TFLite channels-last shapes
and wrapping convolution and pooling in transposes. `soos-inference-ort` refuses any conversion
whose SHA-256 differs from the pinned values, so the graph that runs is reviewed. After the candid
review, a weight shared by several convolutions is transposed and emitted once and every emitted
initializer counts against `MAX_EMITTED_ELEMENTS`, so a crafted graph cannot amplify its output
(EYM13); the real graphs share no weight, so their pinned digests are unchanged.

Equivalence was checked offline against the TFLite reference interpreter: landmark coordinates
differ by at most 3e-4 pixel, blendshape scores by 2e-6. EYM9 pins golden outputs of that
interpreter so a regression shows up whenever the bundle is present.

## 4. Backend (`OrtEyeStateEstimator`)

`from_registry` first checks the manifest hash against the compiled pin itself (not relying on
the caller's `verify_pinned`), takes the hashed bundle bytes from the registry, converts, builds two sessions with
the registry's settings and checks their I/O shapes. `eye_openness` resizes the crop to 256×256,
runs Face Mesh V2 (fails closed below a face presence of 0.5), feeds the 146-landmark subset to
Blendshape V2 and returns `1 - blink` per eye; buffers and ORT outputs are wiped and nothing is
logged. On the MediaPipe test portrait aligned like an ArcFace crop: openness about 0.77 / 0.73,
and about 0.42 / 0.39 with crudely painted-over eyes; about 7 ms per read on the development
laptop.

## 5. Attestation

- `models/optional_models.toml`: `[models.mediapipe_face_landmarker_v2]` with source, SHA-256, size,
  licence and the two converted digests; `models/manifest.toml` keeps its three models and the
  pending comment (DBI23, the immutable "exactly 3 models" test and the NCHW rule of the shipped
  models are unchanged).
- `PINNED_OPT_IN_MODELS` gains the bundle hash.
- The provenance rule (OGP4) lists Google's MediaPipe bucket as a second official publisher.

## 6. Tests

| Rows | Where | What |
|---|---|---|
| EYM1–EYM5, EYM13 | `crates/tflite-onnx/tests/it`, `src/convert.rs` | bundle refusals, determinism, unsupported and inconsistent graphs, truncations and proptests, shared weights emitted once and the output budget |
| EYM6–EYM9 | `crates/inference-ort/tests/eye_state_model_tests.rs` | per-operator ORT equivalence, backend plumbing, digest pin, real-bundle goldens |
| EYM10–EYM12 | `tests/invariants/src/eye_state_model_contract.rs` | manifest and pins agree, opt-in only, converter dependency-free and silent |

Synthetic TFLite models come from the shared fixture `tests/fixtures/tflite_builder.rs`.

## 7. Build cost

`soos-tflite-onnx` has no dependency and compiles in well under a second; it is a leaf next to
`ort-sys` in the build of `soos-inference-ort`, so the `cargo build --timings` critical path is
unchanged (ort-sys → ort → soos-inference-ort → …).

## 8. Next change (ADR item (6))

Load the backend in `soos-daemon` when the gesture is configured and the deployed manifest attests
the bundle; otherwise keep the fail-closed path. Compare the tight 112×112 crop with MediaPipe's
enlarged face region on the same real frames before trusting the thresholds. Check the `soos-intent` thresholds (0.3 / 0.7) on
recorded real frames, measure the per-frame cost in the 3,090 ms burst and the RGB and IR
false-confirm and success rates (DBI16), and update DBI23 and `Docs/DAEMON.md`.
