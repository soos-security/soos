//! Typed errors for the `soos-inference-ort` crate.

use std::path::PathBuf;
use thiserror::Error;

/// Domain errors encountered during model manifest verification, loading, or inference.
#[derive(Debug, Error)]
pub enum InferenceError {
    #[error("I/O error reading manifest at {path:?}: {source}")]
    ManifestIo {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("Failed to parse manifest TOML: {0}")]
    ManifestParse(#[from] toml::de::Error),

    /// A manifest entry is not covered by the model hashes compiled into this binary, or the
    /// compiled allow-list itself is malformed (GitHub #555; fail closed before any model read).
    #[error("Model '{id}' is not attested by the compiled model hashes: {detail}")]
    ManifestNotPinned { id: String, detail: String },

    /// A root process found the models directory, the manifest or a model file not owned by
    /// root, group- or world-writable, a symbolic link, missing, or named by a `filename` that
    /// is not one plain file name (GitHub #555; fail closed before any model read).
    #[error("Model store entry {path:?} is not trusted: {detail}")]
    ModelStoreNotTrusted { path: PathBuf, detail: String },

    /// The ONNX graph's I/O tensor shapes disagree with the manifest entry (fail closed).
    #[error("Model '{id}' tensor shapes do not match the manifest: {detail}")]
    ModelShapeMismatch { id: String, detail: String },

    #[error("Model '{id}' not found at path {path:?}")]
    ModelNotFound { id: String, path: PathBuf },

    #[error("I/O error accessing model '{id}' at {path:?}: {source}")]
    ModelIo {
        id: String,
        path: PathBuf,
        source: std::io::Error,
    },

    #[error(
        "SHA-256 checksum mismatch for model '{id}': expected {expected}, calculated {actual}"
    )]
    ChecksumMismatch {
        id: String,
        expected: String,
        actual: String,
    },

    #[error("Model '{id}' is corrupted or unreadable: {message}")]
    ModelCorrupted { id: String, message: String },

    #[error("ONNX Runtime error: {0}")]
    Ort(String),

    /// The linked ONNX Runtime failed the start-up check (GitHub #375): it did not answer the C
    /// API handshake or does not list the CPU execution provider. Fail closed: the daemon,
    /// `soos-enroll` and `soos-gui` refuse to start.
    #[error("ONNX Runtime CPU execution provider unavailable: {0}")]
    CpuExecutionProviderUnavailable(String),

    #[error("Invalid image input dimensions: expected {expected:?}, got {actual:?}")]
    InvalidDimensions {
        expected: (u32, u32),
        actual: (u32, u32),
    },

    #[error("Invalid raw pixel buffer size: expected {expected} bytes, got {actual} bytes")]
    InvalidBufferSize { expected: usize, actual: usize },

    #[error("Invalid input data: {0}")]
    InvalidInput(String),

    #[error("Face detection failed: {0}")]
    DetectionFailed(String),

    #[error("Landmark extraction failed: {0}")]
    LandmarkFailed(String),

    #[error("Embedding extraction failed: {0}")]
    EmbeddingFailed(String),

    #[error("Presentation attack detection failed: {0}")]
    PadFailed(String),

    /// The eye-state backend of the presence intent gesture failed (GitHub #680). The message
    /// never carries a crop or a score.
    #[error("Eye-state estimation failed: {0}")]
    EyeStateFailed(String),

    #[error("Vector dimension mismatch: expected {expected}, got {actual}")]
    DimensionMismatch { expected: usize, actual: usize },

    #[error("Tensor shape or layout error: {0}")]
    TensorError(String),
}
