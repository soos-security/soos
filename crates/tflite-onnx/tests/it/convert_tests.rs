//! EYM2-EYM5: TFLite parsing and ONNX emission (structure, refusals, bounds, no panic).

use proptest::prelude::*;
use soos_tflite_onnx::{tflite_to_onnx, ConvertError, MAX_TFLITE_BYTES};

use crate::tflite_builder::{
    activation, code, f16_const, f32_const, i32_const, model, op, op_with, Fb, TfTensor,
};

/// 1x4x4x2 input -> DEQUANTIZE(fp16 weights) -> CONV_2D 3x3 SAME stride 2 + RELU -> 1x2x2x3.
fn conv_model() -> Vec<u8> {
    let weights: Vec<f32> = (0..3 * 3 * 3 * 2)
        .map(|i| (i % 5) as f32 * 0.25 - 0.5)
        .collect();
    let tensors = vec![
        activation(&[1, 4, 4, 2]),
        f16_const(&[3, 3, 3, 2], &weights),
        activation(&[3, 3, 3, 2]),
        f32_const(&[3], &[0.5, -0.25, 0.0]),
        activation(&[1, 2, 2, 3]),
    ];
    let ops = vec![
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
    ];
    model(&tensors, &ops, &[0], &[4])
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn test_eym2_conversion_is_deterministic_and_emits_layout_transposes() {
    let tflite = conv_model();
    let first = tflite_to_onnx(&tflite).unwrap();
    let second = tflite_to_onnx(&tflite).unwrap();
    assert_eq!(first, second, "same input, same bytes");
    for needle in [&b"Conv"[..], b"Transpose", b"Relu", b"input_0", b"output_0"] {
        assert!(
            contains(&first, needle),
            "{}",
            String::from_utf8_lossy(needle)
        );
    }
}

#[test]
fn test_eym3_unsupported_operators_and_types_are_refused() {
    let unary = |code: i32| {
        model(
            &[activation(&[1, 4]), activation(&[1, 4])],
            &[op(code, &[0], &[1])],
            &[0],
            &[1],
        )
    };
    assert!(matches!(
        tflite_to_onnx(&unary(code::TANH)),
        Err(ConvertError::Unsupported(_))
    ));
    assert!(matches!(
        tflite_to_onnx(&unary(code::CUSTOM)),
        Err(ConvertError::Unsupported(_))
    ));
    // DEQUANTIZE of a float32 constant (only float16 is folded).
    let deq = model(
        &[
            f32_const(&[2], &[1.0, 2.0]),
            activation(&[2]),
            activation(&[2]),
        ],
        &[op(code::DEQUANTIZE, &[0], &[1]), op(code::NEG, &[1], &[2])],
        &[],
        &[2],
    );
    assert!(matches!(
        tflite_to_onnx(&deq),
        Err(ConvertError::Unsupported(_))
    ));
    // Non-constant convolution weights.
    let conv = model(
        &[
            activation(&[1, 2, 2, 1]),
            activation(&[1, 1, 1, 1]),
            activation(&[1, 2, 2, 1]),
        ],
        &[op_with(
            code::CONV_2D,
            &[0, 1, -1],
            &[2],
            code::OPT_CONV,
            vec![],
        )],
        &[0, 1],
        &[2],
    );
    assert!(matches!(
        tflite_to_onnx(&conv),
        Err(ConvertError::Unsupported(_))
    ));
    // A dynamic dimension.
    let dynamic = model(
        &[activation(&[-1, 4]), activation(&[-1, 4])],
        &[op(code::NEG, &[0], &[1])],
        &[0],
        &[1],
    );
    assert!(matches!(
        tflite_to_onnx(&dynamic),
        Err(ConvertError::Unsupported(_))
    ));
}

#[test]
fn test_eym4_inconsistent_graphs_are_refused() {
    // Convolution output shape that disagrees with SAME padding and stride 2.
    let weights = f32_const(&[1, 1, 1, 1], &[1.0]);
    let wrong = model(
        &[
            activation(&[1, 4, 4, 1]),
            weights,
            activation(&[1, 4, 4, 1]),
        ],
        &[op_with(
            code::CONV_2D,
            &[0, 1, -1],
            &[2],
            code::OPT_CONV,
            vec![(1, Fb::I32(2)), (2, Fb::I32(2))],
        )],
        &[0],
        &[2],
    );
    assert!(matches!(
        tflite_to_onnx(&wrong),
        Err(ConvertError::Graph(_))
    ));
    // Tensor index out of range.
    let oob = model(
        &[activation(&[2])],
        &[op(code::NEG, &[0], &[7])],
        &[0],
        &[0],
    );
    assert!(tflite_to_onnx(&oob).is_err());
    // Constant buffer whose length disagrees with its shape.
    let bad = TfTensor {
        shape: vec![4],
        kind: 0,
        data: vec![0; 3],
    };
    let short = model(
        &[bad, activation(&[4])],
        &[op(code::NEG, &[0], &[1])],
        &[],
        &[1],
    );
    assert!(matches!(
        tflite_to_onnx(&short),
        Err(ConvertError::Graph(_))
    ));
    // Option table of the wrong union type.
    let mislabelled = model(
        &[activation(&[2]), activation(&[2]), activation(&[2])],
        &[op_with(code::ADD, &[0, 1], &[2], code::OPT_CONV, vec![])],
        &[0, 1],
        &[2],
    );
    assert!(matches!(
        tflite_to_onnx(&mislabelled),
        Err(ConvertError::Graph(_))
    ));
    // Reduction axis out of range.
    let axes = model(
        &[
            activation(&[1, 3]),
            i32_const(&[1], &[5]),
            activation(&[1, 1]),
        ],
        &[op_with(
            code::MEAN,
            &[0, 1],
            &[2],
            code::OPT_REDUCER,
            vec![(0, Fb::Bool(true))],
        )],
        &[0],
        &[2],
    );
    assert!(matches!(tflite_to_onnx(&axes), Err(ConvertError::Graph(_))));
}

#[test]
fn test_eym4_oversized_input_is_refused_before_parsing() {
    let huge = vec![0u8; MAX_TFLITE_BYTES + 1];
    assert!(matches!(
        tflite_to_onnx(&huge),
        Err(ConvertError::Bounds(_))
    ));
}

#[test]
fn test_eym5_every_truncation_of_a_valid_model_is_an_error_not_a_panic() {
    let tflite = conv_model();
    for cut in 0..tflite.len() {
        assert!(tflite_to_onnx(&tflite[..cut]).is_err(), "cut at {cut}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// EYM5: arbitrary bytes never panic the parser.
    #[test]
    fn prop_eym5_arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = tflite_to_onnx(&bytes);
    }

    /// EYM5: single-byte corruptions of a valid model never panic the parser.
    #[test]
    fn prop_eym5_corrupted_models_never_panic(index in 0usize..4096, value in any::<u8>()) {
        let mut tflite = conv_model();
        let at = index % tflite.len();
        tflite[at] = value;
        let _ = tflite_to_onnx(&tflite);
    }
}
