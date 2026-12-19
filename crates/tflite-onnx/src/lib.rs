//! `soos-tflite-onnx` — pure, bounded, in-memory conversion of the TFLite graphs of the
//! MediaPipe Face Landmarker bundle into ONNX (GitHub #680, ADR 2026-12-19 "Eye-State Model for
//! the Double-Blink Intent Signal").
//!
//! The eye-state model of the presence intent gesture is Google's official
//! `face_landmarker.task` (Apache-2.0), a stored ZIP archive of TFLite flatbuffers. soos runs
//! models with ONNX Runtime only, and no official ONNX export exists, so the SHA-256-attested
//! bundle is converted in memory when the backend loads it: no third-party ONNX file is trusted,
//! no Python runs at install time, and the converted bytes are themselves pinned by SHA-256 in
//! `soos-inference-ort`, so any change of this converter is a reviewed change of the graph.
//!
//! Scope is deliberately closed: one subgraph, static shapes, float32 activations, float32 or
//! float16 constants, and the 21 builtin operators the two graphs use (`ADD`, `CONCATENATION`,
//! `CONV_2D`, `DEPTHWISE_CONV_2D`, `DEQUANTIZE`, `DIV`, `LOGISTIC`, `MAX_POOL_2D`, `MEAN`,
//! `MUL`, `NEG`, `PAD`, `PRELU`, `RESHAPE`, `RSQRT`, `SQRT`, `SQUARED_DIFFERENCE`,
//! `STRIDED_SLICE`, `SUB`, `SUM`, `TRANSPOSE`). Anything else is refused. Every read is bounds
//! checked; the crate has no dependency, no I/O, no logging and never panics on any input.

#![forbid(unsafe_code)]

mod bundle;
mod convert;
mod error;
mod flatbuffer;
mod model;
mod onnx;

pub use bundle::bundle_member;
pub use error::ConvertError;

/// Largest accepted `.task` bundle (the attested one is 3,758,596 bytes).
pub const MAX_BUNDLE_BYTES: usize = 16 * 1024 * 1024;
/// Most members a bundle may list (the attested one has 4).
pub const MAX_BUNDLE_MEMBERS: usize = 64;
/// Largest accepted TFLite flatbuffer.
pub const MAX_TFLITE_BYTES: usize = 16 * 1024 * 1024;
/// Most tensors (and buffers) of one graph (the attested graphs have at most 727).
pub const MAX_TENSORS: usize = 4096;
/// Most operators of one graph (the attested graphs have at most 471).
pub const MAX_OPERATORS: usize = 4096;
/// Most inputs or outputs of one operator or of the graph.
pub const MAX_OP_IO: usize = 64;
/// Highest tensor rank.
pub const MAX_RANK: usize = 6;
/// Most elements of one tensor.
pub const MAX_TENSOR_ELEMENTS: usize = 1 << 24;
/// Most float constant elements of one graph after dequantisation (the attested graphs have
/// about 1.3 million and 0.5 million).
pub const MAX_CONSTANT_ELEMENTS: usize = 1 << 23;
/// Most initializer elements of one emitted ONNX graph, all initializers together (the attested
/// graphs emit about 1.3 million and 0.5 million). Bounds the output whatever the operators reuse.
pub const MAX_EMITTED_ELEMENTS: usize = 1 << 24;

/// Converts one TFLite flatbuffer into the bytes of an ONNX `ModelProto` (IR 7, opset 13).
///
/// Graph inputs are named `input_0`, `input_1`, … and outputs `output_0`, `output_1`, … in the
/// TFLite order, with the TFLite static shapes. The output is deterministic: the same input
/// always gives the same bytes.
///
/// # Errors
/// [`ConvertError`] for an input larger than [`MAX_TFLITE_BYTES`], a malformed flatbuffer, an
/// unsupported construct, an exceeded bound or an inconsistent graph.
pub fn tflite_to_onnx(tflite: &[u8]) -> Result<Vec<u8>, ConvertError> {
    if tflite.len() > MAX_TFLITE_BYTES {
        return Err(ConvertError::Bounds(
            "TFLite model larger than MAX_TFLITE_BYTES",
        ));
    }
    let graph = model::parse(tflite)?;
    convert::to_onnx(&graph)
}
