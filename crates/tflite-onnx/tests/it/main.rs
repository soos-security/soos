//! Integration tests of `soos-tflite-onnx` (GitHub #680; matrix rows EYM1-EYM5). Numerical
//! equivalence of the emitted graphs is tested with ONNX Runtime in `soos-inference-ort`
//! (`eye_state_model_tests`), since this crate has no runtime dependency.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Test assertions"
)]

#[path = "../../../../tests/fixtures/tflite_builder.rs"]
mod tflite_builder;

mod bundle_tests;
mod convert_tests;
