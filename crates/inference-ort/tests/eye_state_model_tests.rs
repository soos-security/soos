//! Eye-state model tests (GitHub #680; ADR 2026-12-19 "Eye-State Model for the Double-Blink
//! Intent Signal"; matrix rows EYM6-EYM9).
//!
//! EYM6 runs synthetic TFLite graphs, converted by `soos-tflite-onnx`, in ONNX Runtime and
//! compares them with reference arithmetic written here. EYM7 drives `OrtEyeStateEstimator`
//! with synthetic mesh and blendshape graphs. EYM8 checks the conversion digest pin. EYM9 needs
//! the real `face_landmarker.task` (models directory `SOOS_MODELS_DIR`, falling back to
//! `/var/lib/soos/models`): absent, it prints `SKIPPED`, unless `SOOS_REQUIRE_REAL_MODELS=1`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::print_stdout,
    reason = "Test assertions and reference arithmetic"
)]

#[path = "../../../tests/fixtures/tflite_builder.rs"]
mod tflite_builder;

use std::path::PathBuf;

use ort::session::Session;
use soos_inference_ort::eye_state_model::{
    BLENDSHAPES_MEMBER, BLENDSHAPES_ONNX_SHA256, BLENDSHAPE_LANDMARK_SUBSET, EYE_BLINK_LEFT,
    EYE_BLINK_RIGHT, LANDMARKS_MEMBER, LANDMARKS_ONNX_SHA256,
};
use soos_inference_ort::{
    convert_face_landmarker, EyeStateEstimator, InferenceError, ModelManifest, ModelRegistry,
    OrtEyeStateEstimator, RegistryConfig, FACE_LANDMARKER_MODEL_ID,
};
use soos_tflite_onnx::tflite_to_onnx;
use tflite_builder::{
    activation, code, f16_const, f32_const, i32_const, model, op, op_with, stored_zip, Fb,
};

fn session(onnx: &[u8]) -> Session {
    Session::builder()
        .unwrap()
        .commit_from_memory(onnx)
        .expect("converted graph loads in ONNX Runtime")
}

/// Runs a converted graph on one float input and returns every output, flattened.
fn run(tflite: &[u8], shape: &[usize], input: &[f32]) -> Vec<Vec<f32>> {
    let mut s = session(&tflite_to_onnx(tflite).expect("converts"));
    let tensor = ort::value::TensorRef::from_array_view((shape.to_vec(), input)).unwrap();
    let outputs = s.run(ort::inputs![tensor]).unwrap();
    outputs
        .values()
        .map(|v| v.try_extract_tensor::<f32>().unwrap().1.to_vec())
        .collect()
}

fn close(actual: &[f32], expected: &[f32], tol: f32) {
    assert_eq!(actual.len(), expected.len(), "length");
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!((a - e).abs() <= tol, "element {i}: {a} vs {e}");
    }
}

/// Reference NHWC convolution with TensorFlow SAME padding (`groups` = 1, or depthwise).
#[allow(clippy::too_many_arguments, reason = "Reference implementation")]
fn conv_ref(
    input: &[f32],
    (h, w, c): (usize, usize, usize),
    weights: &[f32],
    (kh, kw, oc): (usize, usize, usize),
    bias: &[f32],
    stride: usize,
    depthwise: bool,
    relu: bool,
) -> Vec<f32> {
    let oh = h.div_ceil(stride);
    let ow = w.div_ceil(stride);
    let pad_h = ((oh - 1) * stride + kh).saturating_sub(h) / 2;
    let pad_w = ((ow - 1) * stride + kw).saturating_sub(w) / 2;
    let mut out = vec![0.0; oh * ow * oc];
    for y in 0..oh {
        for x in 0..ow {
            for o in 0..oc {
                let mut acc = bias[o];
                for ky in 0..kh {
                    for kx in 0..kw {
                        let iy = (y * stride + ky) as isize - pad_h as isize;
                        let ix = (x * stride + kx) as isize - pad_w as isize;
                        if iy < 0 || ix < 0 || iy >= h as isize || ix >= w as isize {
                            continue;
                        }
                        let base = (iy as usize * w + ix as usize) * c;
                        if depthwise {
                            let ic = o / (oc / c);
                            acc += input[base + ic] * weights[(ky * kw + kx) * oc + o];
                        } else {
                            for ic in 0..c {
                                acc +=
                                    input[base + ic] * weights[((o * kh + ky) * kw + kx) * c + ic];
                            }
                        }
                    }
                }
                out[(y * ow + x) * oc + o] = if relu { acc.max(0.0) } else { acc };
            }
        }
    }
    out
}

fn ramp(n: usize, scale: f32) -> Vec<f32> {
    (0..n)
        .map(|i| ((i * 7 % 11) as f32 - 5.0) * scale)
        .collect()
}

/// EYM6: CONV_2D with float16 weights (DEQUANTIZE folded), SAME padding, stride 2, bias, RELU.
#[test]
fn test_eym6_conv_same_stride2_fp16_relu_matches_reference() {
    let weights: Vec<f32> = (0..3 * 3 * 3 * 2)
        .map(|i| (i % 5) as f32 * 0.25 - 0.5)
        .collect();
    let bias = [0.5, -0.25, 0.0];
    let tflite = model(
        &[
            activation(&[1, 5, 5, 2]),
            f16_const(&[3, 3, 3, 2], &weights),
            activation(&[3, 3, 3, 2]),
            f32_const(&[3], &bias),
            activation(&[1, 3, 3, 3]),
        ],
        &[
            op(code::DEQUANTIZE, &[1], &[2]),
            op_with(
                code::CONV_2D,
                &[0, 2, 3],
                &[4],
                code::OPT_CONV,
                vec![
                    (0, Fb::U8(0)),
                    (1, Fb::I32(2)),
                    (2, Fb::I32(2)),
                    (3, Fb::I8(1)),
                ],
            ),
        ],
        &[0],
        &[4],
    );
    let x = ramp(50, 0.3);
    let out = run(&tflite, &[1, 5, 5, 2], &x);
    let expected = conv_ref(&x, (5, 5, 2), &weights, (3, 3, 3), &bias, 2, false, true);
    close(&out[0], &expected, 1e-5);
}

/// EYM6: DEPTHWISE_CONV_2D (multiplier 2) then MAX_POOL_2D 2x2 stride 2 SAME on an odd size.
#[test]
fn test_eym6_depthwise_and_max_pool_match_reference() {
    let weights = ramp(3 * 3 * 4, 0.2);
    let bias = [0.1, -0.1, 0.2, 0.0];
    let tflite = model(
        &[
            activation(&[1, 3, 3, 2]),
            f32_const(&[1, 3, 3, 4], &weights),
            f32_const(&[4], &bias),
            activation(&[1, 3, 3, 4]),
            activation(&[1, 2, 2, 4]),
        ],
        &[
            op_with(
                code::DEPTHWISE_CONV_2D,
                &[0, 1, 2],
                &[3],
                code::OPT_DEPTHWISE,
                vec![
                    (0, Fb::U8(0)),
                    (1, Fb::I32(1)),
                    (2, Fb::I32(1)),
                    (3, Fb::I32(2)),
                ],
            ),
            op_with(
                code::MAX_POOL_2D,
                &[3],
                &[4],
                code::OPT_POOL,
                vec![
                    (0, Fb::U8(0)),
                    (1, Fb::I32(2)),
                    (2, Fb::I32(2)),
                    (3, Fb::I32(2)),
                    (4, Fb::I32(2)),
                ],
            ),
        ],
        &[0],
        &[4],
    );
    let x = ramp(18, 0.5);
    let out = run(&tflite, &[1, 3, 3, 2], &x);
    let conv = conv_ref(&x, (3, 3, 2), &weights, (3, 3, 4), &bias, 1, true, false);
    // SAME 2x2 stride 2 on 3x3: windows {0,1} and {2}; padding is ignored by the max.
    let mut expected = Vec::new();
    for (y0, y1) in [(0, 1), (2, 2)] {
        for (x0, x1) in [(0, 1), (2, 2)] {
            for ch in 0..4 {
                let mut m = f32::NEG_INFINITY;
                for y in y0..=y1 {
                    for xx in x0..=x1 {
                        m = m.max(conv[(y * 3 + xx) * 4 + ch]);
                    }
                }
                expected.push(m);
            }
        }
    }
    close(&out[0], &expected, 1e-5);
}

/// EYM6: PAD of the channel axis, PRELU with a per-channel slope, ADD.
#[test]
fn test_eym6_pad_prelu_add_match_reference() {
    let alpha = [0.1, 0.5, 0.25, 2.0];
    let tflite = model(
        &[
            activation(&[1, 1, 2, 2]),
            i32_const(&[4, 2], &[0, 0, 0, 0, 0, 0, 0, 2]),
            activation(&[1, 1, 2, 4]),
            f32_const(&[1, 1, 4], &alpha),
            activation(&[1, 1, 2, 4]),
            activation(&[1, 1, 2, 4]),
        ],
        &[
            op(code::PAD, &[0, 1], &[2]),
            op(code::PRELU, &[2, 3], &[4]),
            op_with(code::ADD, &[4, 2], &[5], code::OPT_ADD, vec![]),
        ],
        &[0],
        &[5],
    );
    let x = [-1.0, 2.0, 3.0, -4.0];
    let out = run(&tflite, &[1, 1, 2, 2], &x);
    let mut expected = Vec::new();
    for p in 0..2 {
        for ch in 0..4 {
            let v = if ch < 2 { x[p * 2 + ch] } else { 0.0 };
            let pre = if v < 0.0 { v * alpha[ch] } else { v };
            expected.push(pre + v);
        }
    }
    close(&out[0], &expected, 1e-6);
}

/// EYM6: the layer-norm chain of Blendshape V2 (MEAN, SQUARED_DIFFERENCE, ADD, RSQRT, MUL) and
/// SUB, DIV, NEG, SQRT, SUM, LOGISTIC, TRANSPOSE, CONCATENATION, RESHAPE, STRIDED_SLICE.
#[test]
fn test_eym6_elementwise_reduction_and_slicing_match_reference() {
    let tflite = model(
        &[
            activation(&[1, 1, 2, 3]),      // 0 x
            i32_const(&[1], &[-1]),         // 1 axes
            activation(&[1, 1, 2, 1]),      // 2 mean
            activation(&[1, 1, 2, 3]),      // 3 squared difference
            activation(&[1, 1, 2, 1]),      // 4 variance
            f32_const(&[], &[0.5]),         // 5 eps
            activation(&[1, 1, 2, 1]),      // 6 variance + eps
            activation(&[1, 1, 2, 1]),      // 7 rsqrt
            activation(&[1, 1, 2, 3]),      // 8 normalised = sqdiff * rsqrt
            activation(&[1, 1, 2, 3]),      // 9 x / (variance + eps)
            activation(&[1, 1, 2, 3]),      // 10 (9) - x
            activation(&[1, 1, 2, 3]),      // 11 neg
            activation(&[1, 1, 2, 3]),      // 12 sqrt(sqdiff)
            activation(&[1, 1, 2]),         // 13 sum over the last axis
            activation(&[1, 1, 2]),         // 14 logistic
            i32_const(&[3], &[0, 2, 1]),    // 15 perm
            activation(&[1, 2, 1]),         // 16 transposed
            activation(&[2]),               // 17 reshaped
            activation(&[4]),               // 18 concatenated with itself
            i32_const(&[1], &[1]),          // 19 slice begin
            i32_const(&[1], &[3]),          // 20 slice end
            i32_const(&[1], &[1]),          // 21 slice strides
            activation(&[2]),               // 22 sliced
            activation(&[1, 1, 2, 3]),      // 23 neg + sqrt
            i32_const(&[4], &[0, 0, 1, 1]), // 24 shrink-slice begin
            i32_const(&[4], &[0, 1, 2, 3]), // 25 end
            i32_const(&[4], &[1, 1, 1, 2]), // 26 strides
            activation(&[1, 1, 1]),         // 27 shrink-sliced
        ],
        &[
            op_with(
                code::MEAN,
                &[0, 1],
                &[2],
                code::OPT_REDUCER,
                vec![(0, Fb::Bool(true))],
            ),
            op(code::SQUARED_DIFFERENCE, &[0, 2], &[3]),
            op_with(
                code::MEAN,
                &[3, 1],
                &[4],
                code::OPT_REDUCER,
                vec![(0, Fb::Bool(true))],
            ),
            op_with(code::ADD, &[4, 5], &[6], code::OPT_ADD, vec![]),
            op(code::RSQRT, &[6], &[7]),
            op_with(code::MUL, &[3, 7], &[8], code::OPT_MUL, vec![]),
            op_with(code::DIV, &[0, 6], &[9], code::OPT_DIV, vec![]),
            op_with(code::SUB, &[9, 0], &[10], code::OPT_SUB, vec![]),
            op(code::NEG, &[10], &[11]),
            op(code::SQRT, &[3], &[12]),
            op_with(
                code::SUM,
                &[10, 1],
                &[13],
                code::OPT_REDUCER,
                vec![(0, Fb::Bool(false))],
            ),
            op(code::LOGISTIC, &[13], &[14]),
            op(code::TRANSPOSE, &[14, 15], &[16]),
            op(code::RESHAPE, &[16], &[17]),
            op_with(
                code::CONCATENATION,
                &[17, 17],
                &[18],
                code::OPT_CONCAT,
                vec![(0, Fb::I32(0))],
            ),
            op_with(
                code::STRIDED_SLICE,
                &[18, 19, 20, 21],
                &[22],
                code::OPT_STRIDED_SLICE,
                vec![],
            ),
            op_with(code::ADD, &[11, 12], &[23], code::OPT_ADD, vec![]),
            op_with(
                code::STRIDED_SLICE,
                &[23, 24, 25, 26],
                &[27],
                code::OPT_STRIDED_SLICE,
                // begin_mask axis 0, end_mask axis 0, shrink axis 2.
                vec![(0, Fb::I32(1)), (1, Fb::I32(1)), (4, Fb::I32(4))],
            ),
        ],
        &[0],
        &[8, 22, 27],
    );
    let x = [1.0f32, 2.0, 4.0, -3.0, 0.5, 6.0];
    let out = run(&tflite, &[1, 1, 2, 3], &x);
    let mut normalised = Vec::new();
    let mut logistic = Vec::new();
    let mut summed = Vec::new();
    for row in x.chunks(3) {
        let mean = row.iter().sum::<f32>() / 3.0;
        let sq: Vec<f32> = row.iter().map(|v| (v - mean) * (v - mean)).collect();
        let var = sq.iter().sum::<f32>() / 3.0;
        normalised.extend(sq.iter().map(|s| s / (var + 0.5).sqrt()));
        let sub: Vec<f32> = row.iter().map(|v| v / (var + 0.5) - v).collect();
        let s: f32 = sub.iter().sum();
        logistic.push(1.0 / (1.0 + (-s).exp()));
        summed.push(
            sub.iter()
                .zip(&sq)
                .map(|(a, b)| -a + b.sqrt())
                .collect::<Vec<f32>>(),
        );
    }
    close(&out[0], &normalised, 1e-5);
    // concat [l0, l1, l0, l1] sliced [1..3] = [l1, l0].
    close(&out[1], &[logistic[1], logistic[0]], 1e-6);
    // Axis 2 shrunk at index 1 (second row), axis 3 from 1 to 3 step 2 (element 1).
    close(&out[2], &[summed[1][1]], 1e-5);
    let _ = &summed[0];
}

// -------------------------------------------------------------------------------------------
// Backend plumbing on synthetic graphs (EYM7) and the digest pin (EYM8)
// -------------------------------------------------------------------------------------------

/// Synthetic mesh: the outputs ignore the image (zero weights) and come from the biases:
/// landmark `i` at `(i % 256, (i * 3) % 256, 0)`, the given presence logit, tongue 0.
fn synthetic_mesh(presence_logit: f32) -> Vec<u8> {
    let landmarks: Vec<f32> = (0..478)
        .flat_map(|i| [(i % 256) as f32, ((i * 3) % 256) as f32, 0.0])
        .collect();
    model(
        &[
            activation(&[1, 256, 256, 3]),
            i32_const(&[2], &[1, 2]),
            activation(&[1, 1, 1, 3]),
            f32_const(&[1434, 1, 1, 3], &vec![0.0; 1434 * 3]),
            f32_const(&[1434], &landmarks),
            activation(&[1, 1, 1, 1434]),
            f32_const(&[1, 1, 1, 3], &[0.0; 3]),
            f32_const(&[1], &[presence_logit]),
            activation(&[1, 1, 1, 1]),
            activation(&[1, 1, 1, 1]),
            activation(&[1, 1]),
        ],
        &[
            op_with(
                code::MEAN,
                &[0, 1],
                &[2],
                code::OPT_REDUCER,
                vec![(0, Fb::Bool(true))],
            ),
            op_with(
                code::CONV_2D,
                &[2, 3, 4],
                &[5],
                code::OPT_CONV,
                vec![(0, Fb::U8(1))],
            ),
            op_with(
                code::CONV_2D,
                &[2, 6, 7],
                &[8],
                code::OPT_CONV,
                vec![(0, Fb::U8(1))],
            ),
            op_with(
                code::CONV_2D,
                &[2, 6, -1],
                &[9],
                code::OPT_CONV,
                vec![(0, Fb::U8(1))],
            ),
            op(code::RESHAPE, &[9], &[10]),
        ],
        &[0],
        &[5, 8, 10],
    )
}

/// Synthetic blendshapes: logits from the biases plus, for `eyeBlinkLeft`, 0.01 x the first
/// subset point's x coordinate (landmark 0, x = 0 in [`synthetic_mesh`]) and, for
/// `eyeBlinkRight`, 0.01 x the second point's x (landmark 1, x = 1).
fn synthetic_blendshapes(blink_left_logit: f32, blink_right_logit: f32) -> Vec<u8> {
    let mut weights = vec![0.0f32; 52 * 146 * 2];
    weights[EYE_BLINK_LEFT * 292] = 0.01;
    weights[EYE_BLINK_RIGHT * 292 + 2] = 0.01;
    let mut bias = vec![-10.0f32; 52];
    bias[EYE_BLINK_LEFT] = blink_left_logit;
    bias[EYE_BLINK_RIGHT] = blink_right_logit;
    model(
        &[
            activation(&[1, 146, 2]),
            activation(&[1, 1, 146, 2]),
            f32_const(&[52, 1, 146, 2], &weights),
            f32_const(&[52], &bias),
            activation(&[1, 1, 1, 52]),
            activation(&[1, 1, 1, 52]),
            activation(&[52]),
        ],
        &[
            op(code::RESHAPE, &[0], &[1]),
            op_with(
                code::CONV_2D,
                &[1, 2, 3],
                &[4],
                code::OPT_CONV,
                vec![(0, Fb::U8(1))],
            ),
            op(code::LOGISTIC, &[4], &[5]),
            op(code::RESHAPE, &[5], &[6]),
        ],
        &[0],
        &[6],
    )
}

fn estimator(presence: f32, left: f32, right: f32) -> OrtEyeStateEstimator {
    let mesh = session(&tflite_to_onnx(&synthetic_mesh(presence)).unwrap());
    let blend = session(&tflite_to_onnx(&synthetic_blendshapes(left, right)).unwrap());
    OrtEyeStateEstimator::from_sessions(mesh, blend).expect("shapes match")
}

fn sigmoid(v: f32) -> f32 {
    1.0 / (1.0 + (-v).exp())
}

const CROP: usize = 112 * 112 * 3;

/// EYM7: openness is `1 - eyeBlink` per eye, read through the 146-point subset.
#[test]
fn test_eym7_backend_reports_one_minus_blink_per_eye() {
    assert_eq!(BLENDSHAPE_LANDMARK_SUBSET[0], 0);
    assert_eq!(BLENDSHAPE_LANDMARK_SUBSET[1], 1);
    let backend = estimator(5.0, 2.0, -3.0);
    let eyes = backend.eye_openness(&vec![128u8; CROP], 112, 112).unwrap();
    close(&[eyes.left], &[1.0 - sigmoid(2.0)], 1e-5);
    close(&[eyes.right], &[1.0 - sigmoid(-3.0 + 0.01)], 1e-5);
    assert_eq!(format!("{eyes:?}"), "EyeOpenness(<redacted>)");
}

/// EYM7: no face (presence below 0.5), a wrong crop and wrong-shape graphs fail closed.
#[test]
fn test_eym7_backend_fails_closed() {
    let no_face = estimator(-5.0, 0.0, 0.0);
    assert!(matches!(
        no_face.eye_openness(&vec![0u8; CROP], 112, 112),
        Err(InferenceError::EyeStateFailed(_))
    ));
    let backend = estimator(5.0, 0.0, 0.0);
    assert!(backend
        .eye_openness(&vec![0u8; CROP - 1], 112, 112)
        .is_err());
    assert!(backend
        .eye_openness(&vec![0u8; 80 * 80 * 3], 80, 80)
        .is_err());
    // Mesh and blendshapes swapped: refused on their I/O shapes.
    let mesh = session(&tflite_to_onnx(&synthetic_mesh(5.0)).unwrap());
    let blend = session(&tflite_to_onnx(&synthetic_blendshapes(0.0, 0.0)).unwrap());
    assert!(matches!(
        OrtEyeStateEstimator::from_sessions(blend, mesh),
        Err(InferenceError::ModelShapeMismatch { .. })
    ));
}

/// EYM8: a bundle whose conversion differs from the pinned digests is refused, and so is a
/// bundle without the expected members.
#[test]
fn test_eym8_conversion_digest_is_pinned() {
    let mesh = synthetic_mesh(5.0);
    let blend = synthetic_blendshapes(0.0, 0.0);
    let bundle = stored_zip(&[(LANDMARKS_MEMBER, &mesh), (BLENDSHAPES_MEMBER, &blend)]);
    match convert_face_landmarker(&bundle) {
        Err(InferenceError::ModelCorrupted { id, message }) => {
            assert_eq!(id, FACE_LANDMARKER_MODEL_ID);
            assert!(message.contains("differs from the pinned"), "{message}");
        }
        other => panic!("expected a pin mismatch, got {:?}", other.err()),
    }
    let missing = stored_zip(&[(LANDMARKS_MEMBER, &mesh)]);
    assert!(matches!(
        convert_face_landmarker(&missing),
        Err(InferenceError::ModelCorrupted { .. })
    ));
    for digest in [LANDMARKS_ONNX_SHA256, BLENDSHAPES_ONNX_SHA256] {
        assert_eq!(digest.len(), 64);
        assert!(digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    }
}

/// EYM8: `from_registry` checks the manifest hash against the compiled pin itself, so a
/// registry whose caller never ran `verify_pinned` cannot load another bundle, even one whose
/// file matches its (tampered) manifest entry.
#[test]
fn test_eym8_from_registry_refuses_a_bundle_that_is_not_the_compiled_pin() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = stored_zip(&[
        (LANDMARKS_MEMBER, &synthetic_mesh(5.0)),
        (BLENDSHAPES_MEMBER, &synthetic_blendshapes(0.0, 0.0)),
    ]);
    let path = dir.path().join(BUNDLE_FILE);
    std::fs::write(&path, &bundle).unwrap();
    let sha = ModelManifest::compute_sha256(&path).unwrap();
    let table = optional_entry_toml()
        .replace(
            "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff",
            &sha,
        )
        .replace(
            "size_bytes = 3758596",
            &format!("size_bytes = {}", bundle.len()),
        );
    let manifest = ModelManifest::from_toml_str(&table).unwrap();
    let registry = ModelRegistry::with_manifest(RegistryConfig::new(dir.path()), manifest);
    registry.verify_integrity().unwrap();
    match OrtEyeStateEstimator::from_registry(&registry) {
        Err(InferenceError::ModelCorrupted { id, message }) => {
            assert_eq!(id, FACE_LANDMARKER_MODEL_ID);
            assert!(message.contains("compiled pin"), "{message}");
        }
        other => panic!("expected a pin refusal, got {:?}", other.err()),
    }
}

// -------------------------------------------------------------------------------------------
// Real model (EYM9)
// -------------------------------------------------------------------------------------------

const BUNDLE_FILE: &str = "face_landmarker.task";

fn models_dir() -> PathBuf {
    std::env::var_os("SOOS_MODELS_DIR")
        .map_or_else(|| PathBuf::from("/var/lib/soos/models"), PathBuf::from)
}

fn repo_file(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(path).unwrap()
}

/// The `[models.mediapipe_face_landmarker_v2]` table of the optional manifest, as a manifest.
fn optional_entry_manifest() -> ModelManifest {
    ModelManifest::from_toml_str(&optional_entry_toml())
        .expect("the optional entry uses the manifest schema")
}

/// The same table as manifest TOML text.
fn optional_entry_toml() -> String {
    let optional = repo_file("models/optional_models.toml");
    let header = format!("[models.{FACE_LANDMARKER_MODEL_ID}]");
    let start = optional.find(&header).expect("optional eye-state table");
    let rest = &optional[start..];
    let end = rest[1..].find("\n[").map_or(rest.len(), |i| i + 1);
    format!("[manifest]\nversion = \"2.0.0\"\n{}", &rest[..end])
}

/// Deterministic input in `[0, 1)`, identical to the generator of the TFLite golden values.
fn golden_input(n: usize) -> Vec<f32> {
    (0..n)
        .map(|k| ((k as u32).wrapping_mul(2_654_435_761) >> 8) as f32 / 16_777_216.0)
        .collect()
}

fn real_bundle(test: &str) -> Option<(PathBuf, Vec<u8>)> {
    let dir = models_dir();
    let path = dir.join(BUNDLE_FILE);
    if !path.is_file() {
        assert!(
            !std::env::var("SOOS_REQUIRE_REAL_MODELS").is_ok_and(|v| v == "1"),
            "SOOS_REQUIRE_REAL_MODELS=1 but {BUNDLE_FILE} is missing from {}",
            dir.display()
        );
        println!(
            "SKIPPED {test}: {BUNDLE_FILE} not found in {}",
            dir.display()
        );
        return None;
    }
    let manifest = optional_entry_manifest();
    let bytes = manifest
        .read_verified_model(FACE_LANDMARKER_MODEL_ID, &path)
        .expect("the installed bundle matches its attested SHA-256");
    Some((dir, bytes))
}

/// EYM9: the attested bundle converts to the pinned graphs, and both graphs reproduce the
/// outputs of the TFLite reference interpreter (ai-edge-litert 2.x, default delegates off) on
/// a fixed input.
#[test]
fn test_eym9_real_bundle_matches_pins_and_tflite_reference() {
    let Some((_, bytes)) = real_bundle("test_eym9_real_bundle_matches_pins_and_tflite_reference")
    else {
        return;
    };
    let converted = convert_face_landmarker(&bytes).expect("pinned conversion");
    let mut mesh = session(&converted.landmarks_onnx);
    let input = golden_input(256 * 256 * 3);
    let tensor =
        ort::value::TensorRef::from_array_view(([1usize, 256, 256, 3], &input[..])).unwrap();
    let outputs = mesh.run(ort::inputs![tensor]).unwrap();
    let values: Vec<Vec<f32>> = outputs
        .values()
        .map(|v| v.try_extract_tensor::<f32>().unwrap().1.to_vec())
        .collect();
    close(
        &values[0][..6],
        &[
            118.137_76,
            136.319_21,
            -2.106_245,
            108.781_08,
            113.786_32,
            -20.075_445,
        ],
        2e-3,
    );
    close(&values[1], &[1.762_603_8], 1e-3);

    let mut blend = session(&converted.blendshapes_onnx);
    let points: Vec<f32> = golden_input(292).iter().map(|v| v * 256.0).collect();
    let tensor = ort::value::TensorRef::from_array_view(([1usize, 146, 2], &points[..])).unwrap();
    let outputs = blend.run(ort::inputs![tensor]).unwrap();
    let scores = outputs
        .values()
        .next()
        .unwrap()
        .try_extract_tensor::<f32>()
        .unwrap()
        .1
        .to_vec();
    close(
        &[scores[0], scores[EYE_BLINK_LEFT], scores[EYE_BLINK_RIGHT]],
        &[7.297_197_6e-5, 0.025_582_932, 0.004_564_618_7],
        1e-5,
    );
}

/// EYM9: the backend loads through the registry from the attested optional entry, and a
/// uniform grey crop (no face) fails closed instead of returning a score.
#[test]
fn test_eym9_real_backend_loads_from_the_registry_and_refuses_a_faceless_crop() {
    let Some((dir, _)) = real_bundle("test_eym9_real_backend_loads_from_the_registry") else {
        return;
    };
    let registry =
        ModelRegistry::with_manifest(RegistryConfig::new(dir), optional_entry_manifest());
    registry
        .verify_pinned()
        .expect("the optional entry is compiled into the allow-list");
    let backend = OrtEyeStateEstimator::from_registry(&registry).expect("backend loads");
    assert!(matches!(
        backend.eye_openness(&vec![128u8; CROP], 112, 112),
        Err(InferenceError::EyeStateFailed(_))
    ));
}
