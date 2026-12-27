# `soos-vision` Crate Documentation

## 1. Overview & Purpose

The `soos-vision` crate is the core image processing, landmark alignment, and facial template matching engine for the `soos` Linux Biometric PAM monorepo. It operates as a high-performance business crate positioned strictly between camera acquisition (`soos-camera-v4l`) and ONNX Runtime neural inference (`soos-inference-ort`). It consumes frames through the pure crate `soos-frame` (`Frame`, `PixelFormat`, `SensorType`; `Docs/FRAME_CRATE.md`) and has no dependency on `soos-camera-v4l` or `v4l`, so it builds on macOS for the `crates/macos-*` crates of this repository (ADR 2026-12-01) (GitHub #367, `Docs/MACOS_PORT.md`).

All operations are implemented in **100% pure Rust** with `#![forbid(unsafe_code)]` and zero third-party C/C++ computer vision libraries (strict prohibition of OpenCV).

---

## 2. Architecture & Modules

```text
crates/vision/
├── Cargo.toml
└── src/
    ├── lib.rs          # #![forbid(unsafe_code)], public re-exports
    ├── error.rs        # VisionError enum using thiserror
    ├── color.rs        # Pure Rust color conversion (YUYV, Grey, RGB24, MJPEG)
    ├── align.rs        # 5-point landmark affine alignment to 112x112
    ├── crop.rs         # Upstream-parity PAD context window, crop-and-resize
    ├── distance.rs     # FaceDistanceBand: presence minimum face ratio (#685) + PAD context floor (#632)
    ├── ir_active.rs    # Lit/unlit active-illumination cues (veto only, provisional, uncalibrated)
    ├── ir_liveness.rs  # PadInputModality, fail-closed IR gate, DEFAULT_IR_PAD_THRESHOLD
    ├── pad_fusion.rs   # Multi-scale PAD fusion (mean live probability)
    ├── preview_image.rs # Bounded camera preview frames for soos-daemon (§2.8)
    ├── quality.rs      # Pre-PAD face quality gate (face size, Laplacian sharpness)
    ├── letterbox.rs    # Letterbox params/resize (wrappers over soos_inference_ort::letterbox)
    ├── matcher.rs      # Cosine similarity and template verification
    ├── pipeline.rs     # VisionPipeline 3-model orchestrator, threshold constants, single-face invariant
    ├── pose.rs         # Head pose estimation (yaw/pitch/roll) from 5-point landmarks (GUI enrollment)
    └── scene.rs        # Scene usability (light and structure) for the presence absence arm (#516)
```

### 2.1 Color Conversion (`color.rs`)

V4L2 capture devices emit frames in various pixel formats. `convert_to_rgb` transforms raw byte slices into a standard contiguous RGB24 buffer (`Vec<u8>` with length `width * height * 3`):

| Format | Input Layout | Conversion Algorithm | Output |
|---|---|---|---|
| `PixelFormat::Rgb24` | 3 bytes/pixel `[R, G, B]` | Length validation; `convert_to_rgb_cow` borrows the frame without a copy (`Cow::Borrowed`, used by `process_frame`), `convert_to_rgb` returns an owned copy (GitHub #252) | Standard RGB24 |
| `PixelFormat::Grey` | 1 byte/pixel `[G]` | Broadcasts grayscale value to 3 channels `[G, G, G]` | Standard RGB24 |
| `PixelFormat::Yuyv` | 4 bytes/2 pixels `[Y0, U, Y1, V]` | Full-range integer fixed-point BT.601 conversion; an odd width is rejected with `InvalidDimensions` (GitHub #253) | Standard RGB24 |
| `PixelFormat::Nv12` | Y plane (`width * height` bytes) then one interleaved `[U, V]` plane at half resolution (`width * height / 2` bytes) | Same fixed-point BT.601 formula, each chroma pair shared by a 2×2 block; an odd width or height is rejected with `InvalidDimensions`, any other buffer length with `InvalidBufferSize` | Standard RGB24 |
| `PixelFormat::Mjpeg` | Compressed JPEG stream | Bounded, header-checked pure-Rust `jpeg-decoder` decompression (§2.1.1) | Standard RGB24 |

#### 2.1.1 Bounded MJPEG Decoding (GitHub #190, review finding VIS-02)

The SOF header of a device-supplied MJPEG frame is attacker-controlled (faulty firmware, BadUSB),
so `convert_to_rgb` never allocates from it before checking it:

1. The compressed buffer must not exceed `MAX_MJPEG_COMPRESSED_BYTES` (16 MiB), else
   `VisionError::MjpegInputTooLarge { max, actual }`.
2. The negotiated frame must not exceed `MAX_MJPEG_DIMENSION` (4096 px per side, covers 4K UHD),
   else `VisionError::InvalidDimensions`.
3. Only the headers are parsed (`Decoder::read_info`); the SOF width and height must equal the
   negotiated frame dimensions, else `VisionError::MjpegFrameMismatch { expected_width,
   expected_height, actual_width, actual_height }`. A transposed frame with the same byte count
   and a 65535×65535 header are both rejected here, before any pixel is decoded.
4. Only 8-bit YCbCr/RGB and 8-bit greyscale JPEGs are accepted (UVC MJPEG is YCbCr); CMYK and
   16-bit frames fail closed with `VisionError::ColorConversionFailed`.
5. `Decoder::set_max_decoding_buffer_size` caps the output at the exact expected size and the
   decoded length is re-checked (`InvalidBufferSize`) before the RGB24 buffer is returned.

Every failure is a typed error, never a panic; error strings never contain pixel data. Contract:
`tests/mjpeg_bounds_tests.rs` (synthetic 16×8 fixtures plus three proptest properties on the
decoder entry point: arbitrary bytes, mutated real frames with arbitrary SOF dimensions, and
header geometry that must match).

#### YUYV Conversion Formula (Fixed-Point BT.601 Full Range)
$$R = \text{clamp}\left(Y + \frac{1436 \cdot (V - 128) + 512}{1024}, 0, 255\right)$$
$$G = \text{clamp}\left(Y - \frac{352 \cdot (U - 128) + 731 \cdot (V - 128) - 512}{1024}, 0, 255\right)$$
$$B = \text{clamp}\left(Y + \frac{1815 \cdot (U - 128) + 512}{1024}, 0, 255\right)$$

### 2.2 5-Point Landmark Affine Alignment (`align.rs`)

The SFace embedding model (OpenCV Zoo SFace 2021dec, attested as `sface_2021dec`, see `models/README.md`) requires facial images to be aligned to canonical reference facial coordinates on a 112×112 canvas (the same 5-point template as OpenCV `FaceRecognizerSF::alignCrop`):

```text
Canonical Target Reference Coordinates (TARGET_LANDMARKS_112):
  1. Left eye center:     (38.2946, 51.6963)
  2. Right eye center:    (73.5318, 51.5014)
  3. Nose tip:            (56.0252, 71.7366)
  4. Mouth left corner:   (41.5493, 92.3655)
  5. Mouth right corner:  (70.7299, 92.2041)
```

The alignment computes a closed-form least-squares 2D similarity transform (scale $s$, rotation angle $\theta$, translation $t$) mapping source landmarks to canonical target landmarks (Umeyama formulation):
1. Compute centroids $\mu_S$ and $\mu_T$.
2. Compute scale-rotation parameters $a = s \cos\theta$ and $b = s \sin\theta$.
3. Compute translation vector $t = \mu_T - M \mu_S$.
4. Apply the inverse transform with bilinear interpolation to sample each target pixel $(u, v) \in [0, 112) \times [0, 112)$ from source image coordinates $(x_s, y_s)$, padding out-of-boundary regions with zero (black).

#### 2.2.1 Non-Finite Landmark Rejection (GitHub #254, review finding VIS-12)

NaN compares false against the `sum_xx_yy <= 1e-6` and `det <= 1e-12` degeneracy guards and
against every bilinear bounds check, so a NaN landmark used to produce an all-black 112x112 crop
that was embedded (and, during enrollment, could be stored). `align_face_112` now returns
`AlignmentFailed` when any landmark coordinate is non-finite, and when the similarity transform
coefficients overflow to a non-finite value (finite but extreme coordinates). The SCRFD decoder
additionally skips non-finite candidates (`Docs/INFERENCE_ORT_CRATE.md`).

### 2.3 Cosine Similarity Matching (`matcher.rs`)

Biometric feature vectors (128D) extracted by the SFace embedding model are compared via cosine similarity:
$$\text{similarity}(a, b) = \frac{a \cdot b}{\|a\|_2 \|b\|_2}$$

- **Dimension Mismatch Protection**: Verifies `a.len() == b.len()`.
- **Degenerate Vector Protection**: Rejects zero or near-zero norms ($\le 10^{-12}$).
- **Output Bounds**: Systematically clamped to the interval $[-1.0, 1.0]$.
- **Verification Decision**: `match_embeddings` checks `score >= threshold`. The pipeline passes `VisionPipelineConfig::match_threshold`, `DEFAULT_MATCH_THRESHOLD = 0.50` (equal to `soos_policy::ThresholdConfig::DEFAULT_MATCH_THRESHOLD`; calibrated for SFace on LFW: FAR 3.9e-6, TAR 0.957, owner decision 2026-10-01, GitHub #278; the retired ArcFace default was 0.70).

### 2.4 Vision Pipeline Orchestrator (`pipeline.rs`)

`VisionPipeline` coordinates the 3-model verification flow:
1. Decompresses/converts the raw frame to RGB24 (`convert_to_rgb`).
2. Runs face detection (`FaceDetector`, e.g. SCRFD).
3. **Enforces Single-Face Invariant (Criterion V4)**:
   - 0 faces detected $\implies$ returns `Err(VisionError::NoFaceDetected)`.
   - $> 1$ faces detected $\implies$ returns `Err(VisionError::MultipleFacesDetected { count })`.
4. Validates face confidence against `min_face_confidence` (`DEFAULT_MIN_FACE_CONFIDENCE = 0.70`).
5. Extracts 5-point facial landmarks directly from `FaceDetection.landmarks` (fails closed with `VisionError::MissingLandmarks` if absent), then binds them to the detection box before any PAD or embedding inference (`quality::check_landmarks_bind_box`, review DDECB-01, GitHub #508): every keypoint must be finite (else `AlignmentFailed`) and lie inside the box expanded by `LANDMARK_BOX_MARGIN` (20 % of its side), and the inter-ocular distance must be 0.2 to 0.7 of the box width; otherwise `VisionError::InconsistentFaceGeometry`. PAD scores the box and the embedding is warped from the keypoints, so both decisions must cover the same face. The daemon consensus and the enrollment CLI treat the rejection like `FaceTooSmall`: an unusable capture, never a pass and never a presentation-attack veto. `analyze_frame` (the soos-gui guided enrollment path) applies the same check and reports `FaceQualityRejection::InconsistentGeometry` with no PAD verdict and no embedding.
6. Computes the PAD context window at `pad_bbox_scale` (2.7×) with the upstream Silent-Face-Anti-Spoofing geometry (`pad_crop_window`, GitHub #213, §2.6).
7. Resizes that window to 80×80 with the `cv2.resize` `INTER_LINEAR` half-pixel convention (`crop_pad_context`). Each additional multi-scale PAD member (`with_additional_pad_model`, GitHub #212, §2.4.2) gets its own window at its own scale.
8. Evaluates Presentation Attack Detection (`PadDetector`, MiniFASNetV2; several members are fused by `fuse_pad_results`) and short-circuits on spoof (`VisionError::PadFailed`). The decision is **format-aware** (GitHub #169, see §2.4.1): a `PixelFormat::Grey` frame, or any frame from an `Infrared` sensor, must first pass the fail-closed IR gate (`VisionError::IrLivenessGateFailed`) and is scored against the stricter IR threshold.
9. Warps face to normalized 112×112 RGB crop using 5-point landmarks (`align_face_112`).
10. Extracts L2-normalized 128D biometric embedding (`EmbeddingExtractor`, SFace 2021dec, NCHW RGB raw input); `VisionPipeline::embedding_dimension()` reports the extractor's dimension so callers bind templates by length (GitHub #278).
11. Compares against enrolled template via `match_embeddings`.

#### 2.4.0 Single-Source Thresholds (GitHub #251 VIS-09, #215 PAD-10)

Every detection and liveness threshold of `soos-daemon`, `soos-enroll` and `soos-gui` is a named
constant of `soos-vision` carried by `VisionPipelineConfig`; no binary passes a literal
(invariant `vision_threshold_contract::test_binaries_build_detectors_from_pipeline_config`).

| Constant | Value | Used for |
|---|---|---|
| `DEFAULT_MIN_FACE_CONFIDENCE` | 0.70 | `OrtScrfdDetector` candidate threshold and pipeline primary-face threshold |
| `DEFAULT_NMS_IOU_THRESHOLD` | 0.45 | `OrtScrfdDetector` NMS (`VisionPipelineConfig::nms_iou_threshold`) |
| `DEFAULT_MATCH_THRESHOLD` | 0.50 | cosine match (= `ThresholdConfig::DEFAULT_MATCH_THRESHOLD`; SFace, GitHub #278) |
| `DEFAULT_PAD_THRESHOLD` | 0.85 | `OrtPadDetector` threshold and `pad_passes` (= `ThresholdConfig::DEFAULT_PAD_THRESHOLD`) |
| `DEFAULT_IR_PAD_THRESHOLD` | 0.95 | monochrome frames, `max(pad_threshold, ir_pad_threshold)` |

`VisionPipelineConfig::pad_passes(&PadResult, PadInputModality)` is the single liveness
decision: live, finite score, `score >= effective_pad_threshold(modality)`. The pipeline uses it
to short-circuit and the GUI uses it for the LIVE/SPOOF label, box colour and guided-enrollment
gating (`LatestFrameData::pad_live`), so the preview never shows LIVE for a frame the daemon
rejects. Enrollment templates are captured under the authentication values. The daemon
applies the policy copy of the PAD threshold a second time in the request consensus
(`soos_policy::PadAggregator`); operator overrides in `daemon.toml` are validated once and copied
into both. Previous per-binary literals (GUI 0.60/0.40/0.80, enrollment 0.70/0.40/0.80) were all
raised to the authentication values. The GUI live-match verdict also reads
`VisionPipelineConfig::match_threshold` (its former `0.70` literal was removed, GitHub #278;
invariant `vision_threshold_contract::test_no_match_threshold_literal_outside_the_constants`).

#### 2.4.1 Format-Aware PAD Policy for IR / Grey Frames (`ir_liveness.rs`, GitHub #169)

MiniFASNetV2 is trained on colour captures. `convert_to_rgb` replicates a `Grey` byte into three
identical channels, which is out-of-distribution for the model.

**Refused by default (ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven").** With
`VisionPipelineConfig::allow_monochrome = false`, the default and the value of every installed
build, a `Monochrome` frame that holds a face returns `VisionError::NoColour`
(`FaceQualityRejection::NoColour` in `analyze_frame`) after the detection, the quality gates and the
landmark check, and before any liveness or recognition model. It is an unusable capture, never a
pass and never a veto. The rest of this section applies only when a developer build allows infrared.

The pipeline derives a
`PadInputModality` with `PadInputModality::for_frame` from `frame.format` **and**
`frame.sensor_type`: any frame from an `Infrared` sensor is `Monochrome` whatever its pixel format
(an IR node streaming YUYV or MJPEG never takes the colour path); otherwise `Grey` ⇒ `Monochrome`
and `Rgb24`, `Yuyv`, `Nv12`, `Mjpeg` ⇒ `Color`. The modality is never taken from metadata alone
(security review 2026-11-10 VPAD-03, GitHub #633): `process_frame` and `analyze_frame` call
`PadInputModality::for_frame_content(frame, rgb)`, which turns a `Yuyv`, `Nv12` or `Mjpeg` frame
whose converted content is achromatic into `Monochrome` (`rgb_is_achromatic`: every sampled pixel,
at most `MAX_ACHROMATIC_SAMPLES = 4096` evenly strided, has `max(R,G,B) - min(R,G,B) <=
ACHROMATIC_CHANNEL_TOLERANCE = 8`, about ±2.5 of neutral chroma; a greyscale `L8` JPEG expands to
equal channels). An IR node classified `Rgb` or `Unknown` from its names, formats and sizes
therefore still takes the IR policy. `Rgb24` keeps the format rule (no near-infrared UVC node
streams RGB24), and an RGB camera with its saturation at 0 takes the stricter IR policy (fail
closed). One exception (ADR camera re-resolution item 5, row CRR23): a perfectly uniform frame
(every pixel identical) stamped `Unknown` keeps the colour/format PAD rule of its pixel format,
so a flat frame from an unclassified node is not promoted to the IR policy. A monochrome frame
never takes the colour PAD path:

| Step | Monochrome (`Grey`) frame | Colour frame |
|---|---|---|
| IR gate on the 80×80 PAD crop (`evaluate_ir_gate`) | mean luma in `[IR_MIN_MEAN_LUMA = 20, IR_MAX_MEAN_LUMA = 235]`, luma std-dev `>= IR_MIN_LUMA_STDDEV = 10`, texture energy (mean abs. horizontal + vertical neighbour difference) `>= IR_MIN_TEXTURE_ENERGY = 2`; failure ⇒ `IrLivenessGateFailed { reason }` and the model is **not** consulted | skipped |
| MiniFASNetV2 liveness | must be live and `score >= max(pad_threshold, ir_pad_threshold)` (default `DEFAULT_IR_PAD_THRESHOLD = 0.95`) | must be live and `score >= pad_threshold` (0.85) |

- The effective IR threshold is never looser than `pad_threshold`; a NaN score or threshold always
  rejects (`is_finite()` guard on both paths).
- The gate constants and `DEFAULT_IR_PAD_THRESHOLD` are **conservative, uncalibrated** values: the
  gate only rejects clearly degenerate crops (unlit, saturated, flat, texture-less) and never grants
  liveness on its own. No FAR/FRR figure is claimed for IR. Calibration on captured IR frames is a
  hardware follow-up (GitHub #172 / PAD-06).
- `analyze_frame` (GUI) applies the same policy and reports a non-live `PadResult` for a gate
  failure or a sub-threshold IR score, so the GUI never shows an IR capture as live when the daemon
  would reject it.
- `soos-daemon` maps `IrLivenessGateFailed` to a spoof capture (`FrameEvaluation::spoof(0.0)`),
  which vetoes the request (`Deny` / `PadFailed`, password fallback).
- IR emitter requirements are documented in `Docs/CAMERA_V4L_CRATE.md` ("IR Sensors and Emitter
  Requirements").

#### 2.4.2 Multi-Scale PAD Fusion (`pad_fusion.rs`, GitHub #212)

Upstream Silent-Face-Anti-Spoofing scores a face with two models on two crops (2.7× MiniFASNetV2 and
4.0× MiniFASNetV1SE) and averages their softmax vectors. `VisionPipeline::with_additional_pad_model(scale, detector)`
adds such a member (at most `MAX_PAD_ENSEMBLE_MODELS = 4` models including the primary; the scale must
be finite and positive, otherwise `VisionError::InvalidPadEnsemble`). `pad_scales()` lists the scales,
primary first.

- Every member runs on its own `crop_pad_context` window; any crop or inference error fails the frame.
- `fuse_pad_results`: one member is returned unchanged (single-model behaviour, the default); several
  members give `score = mean(member scores)` (the mean softmax live probability) and
  `is_live = score.is_finite() && score >= threshold`. A NaN/inf member or NaN threshold rejects.
- The threshold is the modality-aware one (`pad_threshold`, or the stricter IR threshold). For
  monochrome frames the IR gate runs on the primary crop before any model is consulted.
- `analyze_frame` (GUI) reports the fused result.
- **Current deployment**: the 4.0× MiniFASNetV1SE is attested in `models/optional_models.toml`
  (walkthrough 161) but disabled: `models/manifest.toml` does not declare it, so `soos-daemon`,
  `soos-enroll` and `soos-gui` build a single-member pipeline. Appending its table to the deployed
  manifest makes `soos-daemon` fuse it (`attach_optional_pad_members`); `soos-enroll` and `soos-gui`
  do not wire it yet. Measured with the real files (release build, i7-13620H, 640x480 frame,
  `pad_v1se_real_model_tests`): the second member adds about 3 ms per frame (median 2.6-2.8 ms single,
  5.8-6.0 ms fused). The fused threshold is not calibrated (no print / replay corpus), which is why it
  stays disabled (ADR 2026-10-01 "Second PAD Model Attested, Disabled Until Calibrated").

#### 2.4.3 Pre-PAD Face Quality Gate (`quality.rs`, GitHub #218)

MiniFASNet scores are unreliable on tiny or blurred faces, so `process_frame` checks face quality
after the confidence check and before the PAD model and the embedding extractor run:

| Check | Config field (default) | Error |
|---|---|---|
| Smaller bounding-box side >= floor | `min_face_width_px` (`DEFAULT_MIN_FACE_WIDTH_PX` = 48 px) | `VisionError::FaceTooSmall { width_px, min_width_px }` |
| Variance of the Laplacian of the 80x80 PAD crop luma >= floor | `min_pad_crop_sharpness` (`DEFAULT_MIN_PAD_CROP_SHARPNESS` = 0.0, disabled) | `VisionError::FaceBlurred { sharpness, min_sharpness }` |

- The 48 px floor is above the no-upsampling limit of the 2.7x context crop (80 / 2.7 ~= 29.6 px).
- `laplacian_variance(rgb, w, h)` uses integer BT.601 luma and the 4-neighbour kernel; it is 0 on
  a flat crop and returns `None` for a malformed buffer or an image smaller than 3x3. Its luma
  plane (derived from face pixels) is held in `zeroize::Zeroizing` and wiped on drop (GitHub #285).
- Every comparison fails closed: a non-finite size, sharpness or threshold rejects the face.
- The sharpness floor is disabled by default until it is calibrated on real camera captures (ADR
  2026-09-30 "Pre-PAD Face Quality Gate"). Set a positive value to enable it.
- `analyze_frame` (GUI) sets `VisionAnalysis::quality_rejection` (`TooSmall` / `Blurred`) and then
  skips PAD, alignment and embedding, so a rejected face never feeds guided enrollment.
- `soos-daemon` maps both errors to an unusable capture (`FrameEvaluation::no_face()`): `Deny` /
  `NoFace` when no frame of the request is usable, never `Allow` and never `InternalError`.

#### 2.4.4 Real-Face LFW Evaluation Harness (`tests/embedding_lfw_evaluation_tests.rs`, GitHub #278)

An ignored test, `test_lfw_real_face_evaluation_report`, measures the shipped verification path
on the public LFW benchmark. It uses the production MJPEG decode, `OrtScrfdDetector` with
`DEFAULT_MIN_FACE_CONFIDENCE` / `DEFAULT_NMS_IOU_THRESHOLD`, `align_face_112` and
`OrtEmbeddingExtractor` on the shipped SFace model. It reports 10-fold accuracy, TAR and the cosine threshold at FAR 1e-2
to 1e-5, FAR and TAR at fixed thresholds (0.40 to 0.70), score distributions,
failure-to-detect counts and per-stage latency. It covers SFace (production RGB raw, and BGR
raw), the retired ArcFace variants (BGR or RGB, `/127.5` or `/128`) when its file is installed,
loaded through `models/retired_models.toml`, and an optional attested candidate model
(`SOOS_EVAL_CANDIDATE_DIR`).
`scripts/fetch_lfw_eval.sh` fetches the data into `~/.cache/soos-eval`. The download is
bounded and SHA-256 verified, and the script refuses a cache inside the repository.

The harness refuses to run unless `SOOS_EVAL_LFW_DIR`, `SOOS_EVAL_LFW_PAIRS` and
`SOOS_MODELS_DIR` are set. Images, crops, embeddings and per-pair scores never leave memory,
and only aggregates are printed. Results and the reproducible command are in walkthrough 160.
The recalibration proposal built on them is ADR 2026-10-01 "Real-Face Embedding Evaluation and
Recalibration Proposal", accepted on 2026-10-01: SFace (`sface_2021dec`) with
`DEFAULT_MATCH_THRESHOLD = 0.50` (walkthrough 162).

#### 2.4.5 Active-Illumination Differential Liveness Cues (`ir_active.rs`, GitHub #431, PR 2 of #353)

A near-infrared module lights the scene with its own emitter. `evaluate_ir_active_cues` compares a
**lit** frame (emitter on) with an **unlit** frame (emitter off) of the same scene, using the SCRFD
face box and the 5-point landmarks, and reports the first cue that rejects the pair. It is a pure,
zero-I/O function: it never logs, and nothing in the daemon or the policy calls it yet. Strict IR
mode (split item 4 of #353) will call it once it drives the emitter and pairs frames by commanded
state. ADR 2026-10-18 "Active-Illumination Differential Liveness Cues".

| Order | Cue | Statistic (`IrActiveStatistics`) | Rejects when (default) | Reason |
|---|---|---|---|---|
| 1 | Static pair | buffers and sequence numbers | identical bytes, or the same sequence number | `StaticPair` |
| 2 | Response ratio | `face_response` = mean(lit − unlit) over the face box; `background_response` over the ring around it | `face_response < 20` or `face_response / max(background_response, 1) < 1.5` | `NoResponse` |
| 3 | Saturation | `saturated_fraction` = lit face pixels ≥ 250 | `> 0.05` | `Saturated` |
| 4 | Skin NIR reflectance band | `lit_face_mean` | outside `[50, 200]` | `ReflectanceOutOfBand` |
| 5 | Inverse-square relief | `relief_ratio` = nose square / max(face-edge band pooled with the two eye corners, 1) | `< 1.2` | `FlatRelief` |
| 6 | Corneal glint | `glint_pixels` per eye region (lit ≥ 240 and lit − unlit ≥ 120) | fewer than 1, or more than 25 % of the region | `NoGlint` |

- **Veto only.** A pass is `IrActiveCuesClear`, whose only accessor is `statistics()`: it is never a
  liveness decision, has no `is_live`, and a consumer must AND it with the IR gate and threshold of
  §2.4.1. `ir_active_statistics` returns the same statistics without deciding, for calibration.
- **Fail closed.** Before any cue, the pair must be two `Grey` frames from an `Infrared` sensor with
  the same non-zero geometry (at most 4096 × 4096) and exact buffer lengths (`InvalidFrames`); the
  box and every landmark must be finite, the clamped face window at least 16 px per side and at most
  1024 × 1024, both eyes and the nose inside it, the eye distance at least 8 px, and every derived
  region non-empty (`InvalidGeometry`); the ring (window grown by 50 % per side, minus the window)
  must hold at least 64 px (`InsufficientBackground`). A swapped pair has a negative response
  (`NoResponse`). Any non-finite statistic is `InvalidFrames`.
- **Configuration.** `IrActiveConfig` holds every threshold above; `IrActiveConfig::default()` uses
  the `IR_ACTIVE_*` constants and `validate()` names the first non-finite or out-of-range field
  (`IrActiveConfigError`, value never echoed). The evaluation validates first and rejects an invalid
  configuration (`InvalidConfig`). The lower bounds (response > 0, ratios ≥ 1, at least one glint
  pixel) mean a valid configuration cannot switch off the response, relief or glint cue.
- **Provisional and uncalibrated.** The defaults were chosen on the synthetic, non-biometric
  `tests/fixtures` pairs (`ir_strobe::active_pair`: a Lambertian ellipsoid with two specular dots,
  a flat print, a screen, no glint, saturated, unlit and a static injection), not measured on a real
  IR module (matrix IRA36, IRA37 pending). No FAR, APCER or BPCER is claimed.
- **Known limits.** A print of an IR capture carries the captured shading in its reflectance and can
  pass the relief cue; an adaptive USB device that synthesizes lit and unlit frames is out of scope.
  The challenge pattern of split item 4 and the physical protocol of split item 5 address and
  measure these.
- **Memory hygiene.** Only the face window of each frame is copied, into `Zeroizing<Vec<u8>>` with
  exact capacity (wiped on drop, no reallocation); the background ring is summed in place. Results
  carry aggregates only and rejection reasons carry no value.

### 2.5 Letterbox Padding & Coordinate Projection (`letterbox.rs`)

Next-generation face detection (SCRFD) operates on uniform 640×640 square inputs. To accommodate arbitrary camera aspect ratios (e.g. 640×480, 1280×720, 1920×1080) without distortion or stretching:

1. `letterbox_params(img_w, img_h, target_w, target_h) -> Result<LetterboxParams, VisionError>`
   - Computes isotropic scale $s = \min(W_{\text{target}} / W_{\text{orig}}, H_{\text{target}} / H_{\text{orig}})$.
   - Computes centered **integer** padding offsets $\text{pad}_x = \lfloor (W_{\text{target}} - \text{round}(s \cdot W_{\text{orig}})) / 2 \rfloor$ (same for $\text{pad}_y$); the image is placed at, and un-projected with, exactly these integers (GitHub #248).
2. `letterbox_resize(rgb, img_w, img_h, target_w, target_h) -> Result<(Vec<u8>, LetterboxParams), VisionError>`
   - Allocates zero-filled black canvas of target dimensions.
   - Bilinear-interpolates the scaled image into the centered region.
   - Both functions delegate to `soos_inference_ort::letterbox` (`letterbox_geometry`, `letterbox_bilinear`), the implementation the production SCRFD path (`letterbox_pad`) runs; pixel and geometry parity is asserted by `letterbox_parity_tests::test_letterbox_pad_matches_vision_resize_on_gradient` (GitHub #248, VIS-06).
3. `LetterboxParams` Coordinate Mappings:
   - `project(x, y)`: Transforms source frame coordinates to letterbox canvas space: $(x \cdot s + \text{pad}_x, y \cdot s + \text{pad}_y)$.
   - `unproject(x, y)`: Inversely projects detection coordinates from letterbox space back to original camera frame coordinates: $((x - \text{pad}_x) / s, (y - \text{pad}_y) / s)$.
   - `unproject_bbox(bbox)`: Unprojects bounding box corner coordinates.

### 2.6 Bounding Box Expansion & Cropping (`crop.rs`)

MiniFASNetV2 anti-spoofing requires wider facial context than the aligned 112×112 face crop.
The PAD model input is built with the **upstream reference geometry** (GitHub #213):

1. `pad_crop_window(bbox, scale, img_w, img_h) -> Option<PadCropWindow>`: transcription of
   upstream `CropImage._get_new_box` + `CropImage.crop`. With `(x, y, w, h) = (x1, y1, x2 - x1, y2 - y1)`,
   the scale is capped by `(H - 1) / h` and `(W - 1) / w`, the scaled box is centred on the face,
   shifted inward against `0` and the **last pixel index** `W - 1` / `H - 1`, corners are truncated
   like Python `int()` and the slice is inclusive. The requested `f32` scale is snapped to 6 decimals
   so `2.7` behaves like the Python float `2.7`. Zero frames, non-finite or empty boxes and a
   non-finite or non-positive scale give `None`.
2. `crop_pad_context(rgb, img_w, img_h, bbox, scale, target_w, target_h)`: resizes that window with
   the `cv2.resize` `INTER_LINEAR` convention: `src = (dst + 0.5) * (window / target) - 0.5`, clamped
   to the window (replicated border), bilinear, round to nearest. A degenerate box gives an
   all-black crop (scored as a spoof). Golden fixtures produced by
   `crates/vision/tests/fixtures/pad_crop/generate_golden.py` (NumPy transcription of the upstream
   crop; OpenCV is not used) are matched within ±1 LSB.

Continuous-coordinate helpers (display overlays and generic crops):

1. `expand_bbox_for_pad(bbox, scale, img_w, img_h) -> BoundingBox` (GUI overlay only):
   - Scales the bounding box from its center by `scale` factor (typically 2.7×); the effective scale is first bounded so that the expanded box never exceeds the image canvas (`min(scale, W / w, H / h)`).
   - When the expanded box crosses an image border it is **shifted inward** (translated, not clipped), matching Minivision `CropImage._get_new_box`, so the PAD crop keeps its context scale and aspect ratio instead of being distorted by independent per-edge clamping. A final clamp to $[0, W]$ × $[0, H]$ only guards floating-point residue.
2. `crop_and_resize(rgb, img_w, img_h, bbox, target_w, target_h) -> Result<Vec<u8>, VisionError>`:
   - Resizes the cropped region to target dimensions (e.g. 80×80) using bilinear interpolation with
     half-pixel centre sampling `x1 + (u + 0.5) * sx - 0.5` (GitHub #213).
   - Samples within half a pixel of the image replicate the border; regions further out are padded
     with black (zero).

### 2.6.1 Minimum Effective PAD Context Scale (review VPAD-02, GitHub #632)

`pad_crop_window`'s scale cap `min((H - 1) / h, (W - 1) / w, requested)` is silent: a face box
large enough to push it below the model's trained 2.7× context window still produces a crop,
just one that strips the bezel of a phone, the edge of a print or the hand holding it — exactly
the cues PAD relies on. An attacker who brings a screen or print close to the lens therefore
chooses a crop that is almost the face alone.

`effective_pad_scale(bbox, scale, img_w, img_h) -> Option<f32>` (`crop.rs`) is the single
source of truth for that cap, computed in `f64` and narrowed to `f32` for public use;
`pad_crop_window` now calls the same `f64` helper internally, so the cap exists once.
`VisionPipelineConfig::min_pad_context_scale` (default `DEFAULT_MIN_PAD_CONTEXT_SCALE` = 1.5,
`crates/vision/src/quality.rs`; `0.0` disables the gate) is checked by both `process_frame`
and `analyze_frame`, immediately after the face-size check and strictly before any crop, PAD
or embedding inference: a face box below the floor is rejected with
`VisionError::FaceTooClose` / `FaceQualityRejection::TooClose`, fail-closed on a non-computable
geometry or a non-finite scale. `1.5` (not the reviewers' suggested `2.0`) rejects a box taller
or wider than two thirds of the shipped 640×480 frame while still accepting the box produced by
a user leaning toward a laptop screen, which a `2.0` floor would reject (a gate that is too
strict is a lockout, not just a hardening). `crates/daemon/src/consensus.rs` maps
`FaceTooClose` exactly like `FaceTooSmall`/`FaceBlurred` — an unusable capture, never a
presentation-attack veto — so a user merely leaning toward the camera cannot arm the escalating
face back-off of `Docs/POLICY_CRATE.md` §4.1 (fix-design caveat `G202-01`).

### 2.6.2 Face Distance Band and the Presence Minimum Face Ratio (`distance.rs`, GitHub #685)

Both distance bounds of a face live in one check, `FaceDistanceBand { min_face_ratio,
min_pad_context_scale }::check(bbox, pad_bbox_scale, img_w, img_h)`:

- **Lower bound (GitHub #685, presence only)**: `face_frame_ratio(bbox, frame_width)` is the
  smaller side of the face box divided by the frame width (a ratio is more stable across camera
  resolutions than pixels). Below `min_face_ratio` the face is refused with the unit variant
  `VisionError::FaceTooFar`, which carries no value, so no log line built from it can say how far
  the person sat. `MIN_FACE_RATIO_OFF` (`0.0`) disables it. Fail-closed: a zero frame width, a
  non-finite corner, an empty box, or a non-finite or negative threshold refuses the face.
- **Upper bound (GitHub #632, every path)**: the effective PAD context scale floor of §2.6.1,
  unchanged (`FaceTooClose`).

`VisionPipeline::process_frame_with_min_face_ratio(frame, min_face_ratio)` applies the band after
detection, the confidence check and the face-size quality gate (so `FaceTooSmall` keeps priority)
and before the keypoint check, PAD and the embedding: a far face costs no PAD and no embedding.
`process_frame(frame)` is exactly `process_frame_with_min_face_ratio(frame, MIN_FACE_RATIO_OFF)`,
so the PAM path, enrollment and `analyze_frame` are unchanged. The daemon's presence scan is the
only caller with the lower bound on (`[presence] min_face_ratio`, `Docs/DAEMON.md` §1.7).

**What it protects against**: an accidental presence unlock when the owner is seen from across
the room, walking behind the desk or sitting far back. **What it does not**: it is an intent
proxy, not an anti-spoofing control. An attacker holding a photo or a screen close to the lens
makes a large face box and passes it; PAD, the consensus and the "absence seen" arm stay the
defences against that. Head size varies between people and lenses, so the threshold is a
per-host tuning value; a calibration helper is future work (GitHub #685).

---

### 2.7 Scene Usability for the Presence Absence Arm (`scene.rs`, GitHub #516, DPRS-02)

`soos_vision::frame_scene_usable(&Frame)` answers one question for the presence worker: could this
frame have shown a face had one been present? A capture with zero detected faces proves an empty
room only if so; a covered lens, dusk, a blown-out or a flat frame also produce zero faces, and
counting them as absence would let an attacker arm the "absence seen" signal by darkness.

A frame is usable only if the mean BT.601 luma is within `MIN_SCENE_MEAN_LUMA` (40) and
`MAX_SCENE_MEAN_LUMA` (230) **and** the spread between the 10th and 90th percentile of the block
means of an 8 x 8 grid (`SCENE_GRID`) is at least `MIN_SCENE_BLOCK_SPREAD` (12 luma levels); the
per-block averaging removes the amplified sensor noise of a covered lens, so noise is not
structure. A frame that cannot be converted or measured is not usable (fail safe). The function is
pure, allocation-bounded (two 64-cell arrays), logs nothing and keeps no pixel. The daemon calls
it only for zero-face captures of the presence (`Background`) consensus, never on the PAM path.
The thresholds are pinned by `soos-invariants` and await hardware calibration (`tests/physical`).

### 2.8 Camera Preview Frames (`preview_image.rs`, GitHub #196, #305, #671)

`preview_image_for_frame` and `remote_preview_image_for_frame` prepare the frame that `soos-daemon` puts in a
`PreviewResponse`: bounded in bytes and in size, greyscale for an infrared frame, an explicit empty image when the
frame cannot be converted. The rules are in `Docs/IPC_PROTOCOL.md`, "Preview frame size".

The module came from `soos-daemon` (ADR 2026-12-26 "Preview Frame Preparation Moves From `soos-daemon` to
`soos-vision`"), which re-exports it as `soos_daemon::preview_image` and `soos_daemon::preview`. It is the only module
of this crate that uses `soos-protocol` (two preview constants), and the authentication modules never use it (SPL25).
Who may receive a preview is decided in the daemon only. A `PreviewImage` and every intermediate buffer are zeroized,
and the module has no log, file or socket. Its tests stay in `soos-daemon` (`preview_downscale_tests`,
`preview_ir_sensor_tests`, `preview_remote_view_tests`), unchanged: run them after a change here.

## 3. Performance & Latency Budget (Criterion V5)

Target latency budget from `AI/ARCHITECTURE.md` §7 is $\le 150\text{ms}$ at p95.

Automated benchmark results (`bench_tests.rs`) across 50 iterations on 640×480 YUYV frames:
- **p50**: $26.34\text{ms}$
- **p95**: $28.02\text{ms}$
- **p99**: $28.87\text{ms}$

These figures use **mock backends only** (no ONNX model runs) and measure only the Rust
preprocessing path; they are not hardware latency evidence. With the attested
embedding model, one SFace embedding measures p50 9.8 ms / p95 11.0 ms on one ORT intra-op
thread (`soos-inference-ort` `embedding_real_model_tests`, GitHub #278; the retired ArcFace
ResNet34 measured p50 127.5 ms / p95 170.9 ms), so the embedding stage is no longer the
bottleneck; the full per-capture cost on real models is bounded by the daemon budget below. The enforced bounds are the daemon's
`DECISION_BUDGET_MS = 900` and its inference admission estimate; see ADR 2026-09-30 (Face
Embedding Model Identity & Retention) for the decision to keep this model and the scheduled
evaluation of a lighter one.

---

## 4. Verification Matrix Mapping

| Criterion | Specification | Validation Evidence | Status |
|---|---|---|---|
| **V1** | Golden tests: preprocessing matches training pipeline | `align_tests::test_canonical_identity_alignment_matches_reference`, `test_translated_face_alignment_recenters`, `test_rotated_face_alignment_levels_eyes` | ☑ Validated |
| **V2** | L2-normalized embeddings (norm $\approx$ 1.0) | `embedding_tests::test_l2_norm_and_normalization_criterion_v2`, `proptest_suite::prop_embedding_normalization_criterion_v2` | ☑ Validated |
| **V3** | Cosine similarity correctness | `matcher_tests::test_cosine_similarity_identical_vectors`, `test_cosine_similarity_orthogonal_vectors`, `test_cosine_similarity_known_precomputed_vectors` | ☑ Validated |
| **V4** | Rejects if 0 or > 1 face detected | `pipeline_tests::test_pipeline_rejects_zero_faces`, `test_pipeline_rejects_two_faces`, `test_pipeline_rejects_three_faces` | ☑ Validated |
| **V5** | Full pipeline < 150ms p95 on reference hardware | `bench_tests::test_pipeline_latency_budget_under_150ms_p95` (achieved 28.02ms p95) | ☑ Validated |
| **V6** | `forbid(unsafe_code)` enabled | `soos-invariants::test_business_crates_forbid_unsafe_code` | ☑ Validated |
| **NGM11** | VisionPipeline constructs with 3 backends (detector, pad, extractor) | `pipeline_tests::test_pipeline_constructs_with_three_backends` | ☑ Validated |
| **NGM12** | Pipeline extracts landmarks from `FaceDetection`, not separate detector | `pipeline_tests::test_pipeline_extracts_landmarks_from_detection`, `test_pipeline_fails_when_detection_lacks_landmarks` | ☑ Validated |
| **NGM13** | PAD receives 2.7× expanded crop (80×80); embedding receives aligned 112×112 crop | `pipeline_tests::test_pipeline_pad_receives_expanded_crop`, `test_pipeline_embedding_receives_aligned_crop`, `test_expand_bbox_centered`, `test_expand_bbox_clamped_to_image` | ☑ Validated |
| **NGM14** | Letterbox padding preserves aspect ratio with correct coordinate un-projection | `letterbox_tests::test_letterbox_unproject_roundtrip`, `letterbox_tests::test_letterbox_640x480_to_640x640`, `letterbox_tests::test_letterbox_1280x720_to_640x640`, `letterbox_tests::test_letterbox_square_no_padding` | ✅ Verified |
| **NGM14b** | Bounding box crop and resize with bilinear interpolation and out-of-bounds zero (black) padding | `crop_tests::test_crop_and_resize_known_image`, `crop_tests::test_crop_and_resize_out_of_bounds_padding`, `crop_tests::test_crop_and_resize_degenerate_bbox_returns_black`, `crop_tests::test_expand_bbox_for_pad_expansion_and_clamping` | ✅ Verified |
| **MJB1–MJB6** | Bounded, header-checked MJPEG decoding (GitHub #190) | `mjpeg_bounds_tests::*` (see `AI/VERIFICATION_MATRIX.md`) | ✅ Verified |
| **PIR1–PIR5** | Format-aware PAD: `Grey` frames pass the fail-closed IR gate and the stricter IR threshold, colour path unchanged (GitHub #169) | `ir_pad_policy_tests::*`, `pipeline_integration_tests::test_169_*` (see `AI/VERIFICATION_MATRIX.md`) | ✅ Verified |
| **IRA29–IRA35** | Active-illumination lit/unlit cues: shaded head passes, each attack fixture rejected by its cue, fail-closed input and configuration, proptests, zero-I/O invariants (GitHub #431); IRA36–IRA37 calibration on a real IR module pending | `ir_active_cues_tests::*`, `soos-invariants::ir_active_contract::*` (see `AI/VERIFICATION_MATRIX.md`) | ✅ Verified |
| **PFD1–PFD6** | Face distance band (§2.6.2, GitHub #685): the presence minimum face ratio refuses a face below it, passes at or above it, refuses invalid geometry or thresholds fail-closed, keeps the #632 upper bound, and runs before PAD and the embedding; `process_frame` is unchanged | `face_distance_band_tests::*` (see `AI/VERIFICATION_MATRIX.md`) | ✅ Verified |
| **FBO8–FBO9** | Minimum effective PAD context scale gate (§2.6.1, review VPAD-02, GitHub #632): a face box too close to preserve the 2.7× PAD context is rejected before any crop/PAD/embedding inference, and `crates/daemon/src/consensus.rs` maps the rejection like `FaceTooSmall`/`FaceBlurred` — never a presentation-attack veto, so it cannot arm the escalating back-off (batch 8, part of #485/#477) | `pad_context_scale_tests::*`, `crates/daemon/tests/it/consensus_face_too_close_tests.rs::test_g202_01_close_up_face_never_allows_and_never_arms_the_backoff` (see `AI/VERIFICATION_MATRIX.md`) | ✅ Verified |
