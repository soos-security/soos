//! Error types for the vision preprocessing and matching pipeline.

use thiserror::Error;

use soos_frame::PixelFormat;
use soos_inference_ort::InferenceError;

use crate::ir_liveness::IrGateRejection;

/// Errors that can occur during image preprocessing, alignment, and facial matching.
#[derive(Debug, Error)]
pub enum VisionError {
    /// The input camera pixel format is not supported for color conversion.
    #[error("Unsupported camera pixel format: {0:?}")]
    UnsupportedPixelFormat(PixelFormat),

    /// Color conversion failed due to malformed or corrupt buffer data.
    #[error("Color conversion failed: {0}")]
    ColorConversionFailed(String),

    /// Image dimensions are zero or would cause an arithmetic overflow.
    #[error("Invalid image dimensions: width={width}, height={height}")]
    InvalidDimensions { width: u32, height: u32 },

    /// The compressed MJPEG frame exceeds the decoder input bound (`MAX_MJPEG_COMPRESSED_BYTES`).
    #[error("MJPEG frame too large: {actual} bytes exceeds the {max}-byte limit")]
    MjpegInputTooLarge { max: usize, actual: usize },

    /// The MJPEG frame header (SOF) declares dimensions that differ from the negotiated frame.
    #[error(
        "MJPEG header declares {actual_width}x{actual_height}, frame is {expected_width}x{expected_height}"
    )]
    MjpegFrameMismatch {
        expected_width: u32,
        expected_height: u32,
        actual_width: u32,
        actual_height: u32,
    },

    /// Buffer size does not match the expected byte count for dimensions and format.
    #[error("Invalid buffer size: expected {expected} bytes, got {actual} bytes")]
    InvalidBufferSize { expected: usize, actual: usize },

    /// Face detector found zero faces in the input frame.
    #[error("No face detected in frame")]
    NoFaceDetected,

    /// Face detector found multiple faces in the input frame (security invariant violation).
    #[error("Multiple faces detected in frame ({count} faces)")]
    MultipleFacesDetected { count: usize },

    /// Detected face confidence score is below the required threshold.
    #[error("Face detection confidence {confidence} is below required threshold {min_confidence}")]
    FaceBelowConfidence {
        confidence: f32,
        min_confidence: f32,
    },

    /// Face bounding box (smaller side) is below the minimum face size (GitHub #218).
    ///
    /// The PAD crop would be upsampled and its liveness score is unreliable; the capture
    /// is treated as unusable (no usable face), never as a pass.
    #[error("Face size {width_px:.1} px is below the required minimum {min_width_px:.1} px")]
    FaceTooSmall { width_px: f32, min_width_px: f32 },

    /// PAD crop sharpness (variance of the Laplacian) is below the minimum (GitHub #218).
    #[error("PAD crop sharpness {sharpness:.2} is below the required minimum {min_sharpness:.2}")]
    FaceBlurred { sharpness: f32, min_sharpness: f32 },

    /// The effective PAD context scale is below the minimum (GitHub #632).
    #[error("Effective PAD context scale {scale:.2} is below the required minimum {min_scale:.2}")]
    FaceTooClose { scale: f32, min_scale: f32 },

    /// The face is below the presence minimum face ratio (GitHub #685): the person is too
    /// far from the screen for presence unlock, or the geometry or the threshold is invalid.
    ///
    /// Carries no value on purpose: no face size or ratio may reach a log line. An unusable
    /// capture, never a pass or a veto.
    #[error("Face is too far from the screen for presence unlock")]
    FaceTooFar,

    /// The keypoints do not belong to the detection box (GitHub #508): PAD and the
    /// embedding would score different faces. An unusable capture, never a pass or a veto.
    #[error("Face keypoints are inconsistent with the face box: {reason}")]
    InconsistentFaceGeometry { reason: &'static str },

    /// The frame holds a face but no colour: an infrared camera, or a colour camera in so little
    /// light that its picture is grey (ADR 2026-12-26 "Colour Cameras Only Until Infrared Is
    /// Proven"). No liveness or recognition model runs. An unusable capture, never a pass or a
    /// veto.
    #[error("The picture has no colour (infrared camera, or too little light)")]
    NoColour,

    /// Face detection is missing required 5-point facial landmarks.
    #[error("Face detection is missing required 5-point landmarks")]
    MissingLandmarks,

    /// 5-point facial landmark alignment transformation failed.
    #[error("Landmark alignment failed: {0}")]
    AlignmentFailed(String),

    /// Presentation attack detected (spoof attempt: printed photo, screen replay, or mask).
    #[error(
        "Presentation attack detected: liveness score {score:.3} is below threshold {threshold:.3}"
    )]
    PadFailed { score: f32, threshold: f32 },

    /// Monochrome (IR) PAD crop rejected by the fail-closed IR liveness gate (GitHub #169).
    ///
    /// Treated as a presentation attack: the RGB-trained PAD model is never consulted.
    #[error("IR liveness gate rejected the PAD crop: {reason}")]
    IrLivenessGateFailed { reason: IrGateRejection },

    /// Invalid multi-scale PAD ensemble configuration (GitHub #212).
    #[error("Invalid PAD ensemble: {reason}")]
    InvalidPadEnsemble { reason: &'static str },

    /// Embedding dimension mismatch during cosine similarity matching.
    #[error("Embedding dimension mismatch: expected {expected}, actual {actual}")]
    DimensionMismatch { expected: usize, actual: usize },

    /// Degenerate embedding vector with near-zero Euclidean norm.
    #[error("Degenerate embedding vector: {0}")]
    DegenerateEmbedding(String),

    /// Error propagated from underlying ONNX Runtime neural inference.
    #[error("Inference failure: {0}")]
    Inference(#[from] InferenceError),
}
