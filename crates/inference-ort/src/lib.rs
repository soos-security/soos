//! `soos-inference-ort` — Isolated ONNX Runtime CPU inference engine for Linux Biometric PAM.
//!
//! Provides:
//! - Cryptographic manifest attestation and model SHA-256 verification (`manifest`, `registry`)
//! - Model SHA-256 allow-list compiled into the binary from the repository manifests (`pinned`)
//! - Manifest I/O shape attestation of every loaded session (`manifest`, `registry`)
//! - SCRFD 500M KPS face detection with 5-point landmarks and deterministic Rust NMS (`detector`)
//! - 5-point facial landmark types (`landmarks`)
//! - Single bilinear letterbox implementation with integer offsets (`letterbox`)
//! - Model-aware face embedding extraction with L2-normalized embeddings (`embedding`): the
//!   shipped model is OpenCV Zoo SFace 2021dec (`sface_2021dec`, NCHW RGB raw input, 128-D)
//! - MiniFASNetV2 presentation attack detection (`pad`)
//! - Eye-state backend seam of the presence intent gesture, GitHub #680 (`eye_state`), and its
//!   ONNX Runtime backend on the MediaPipe Face Landmarker bundle converted in memory by
//!   `soos-tflite-onnx` (`eye_state_model`; attested in the opt-in models manifest, not wired
//!   into the daemon yet)
//! - Owner and mode check of the deployed model store for root processes (`store_owner`)
//! - Hardware-free deterministic simulation mocks (`mock`)
//! - In-place wiping of ORT-owned output tensors (`outputs`)
//! - Fail-closed CPU execution provider start-up check of the linked ONNX Runtime (`runtime`)

#![forbid(unsafe_code)]

pub mod detector;
pub mod embedding;
pub mod error;
pub mod eye_state;
pub mod eye_state_model;
pub mod landmarks;
pub mod letterbox;
pub mod manifest;
pub mod mock;
pub mod outputs;
pub mod pad;
pub mod pinned;
pub mod registry;
pub mod runtime;
pub mod store_owner;

pub use detector::{
    letterbox_pad, letterbox_pad_into, nms, unproject, BoundingBox, FaceDetection, FaceDetector,
    OrtScrfdDetector, ScoreActivation,
};
pub use embedding::{
    template_matches_model, BiometricEmbedding, EmbeddingExtractor, EmbeddingModelSpec,
    OrtEmbeddingExtractor, EMBEDDING_DIMENSION, SFACE_2021DEC, SHIPPED_EMBEDDING_MODEL,
};
pub use error::InferenceError;
pub use eye_state::{check_eye_state_input, EyeOpenness, EyeStateEstimator, EYE_STATE_INPUT_EDGE};
pub use eye_state_model::{
    convert_face_landmarker, ConvertedFaceLandmarker, OrtEyeStateEstimator,
    FACE_LANDMARKER_MODEL_ID,
};
pub use landmarks::{FaceLandmarks, Point2f};
pub use letterbox::{letterbox_bilinear, letterbox_geometry, LetterboxGeometry};
pub use manifest::{ManifestHeader, ModelManifest, ModelMetadata, TensorLayout};
pub use mock::{MockEmbeddingExtractor, MockEyeStateEstimator, MockFaceDetector, MockPadDetector};
pub use outputs::ZeroizingOutputs;
pub use pad::{AttackType, OrtPadDetector, PadDetector, PadResult, PadSelfTestReport};
pub use registry::{
    default_intra_threads, ModelRegistry, RegistryConfig, SharedSession, DEFAULT_MAX_INTRA_THREADS,
    MAX_INTRA_THREADS,
};
pub use runtime::{
    check_cpu_execution_provider, verify_cpu_execution_provider, CPU_EXECUTION_PROVIDER,
    MAX_RUNTIME_ERROR_DETAIL_BYTES,
};
