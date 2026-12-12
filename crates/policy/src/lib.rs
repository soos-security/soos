//! # soos-policy
//!
//! Pure authorization logic and per-UID rate limiting (Zero I/O) for `soos`.
//!
//! ## Architectural Invariants
//!
//! - **Zero I/O**: Contains zero file, network, or asynchronous dependencies.
//! - **Deterministic Clockless Evaluation**: Rate limiting accepts caller-supplied monotonic timestamps.
//! - **Memory Safe**: `#![forbid(unsafe_code)]` is strictly enforced.
//! - **Fail Closed**: All invalid contexts degrade to non-authorizing verdicts (`Deny` or `ProtocolError`).

#![forbid(unsafe_code)]
#![deny(clippy::all, clippy::pedantic)]
#![allow(
    clippy::module_name_repetitions,
    reason = "Idiomatic policy type naming"
)]

pub mod attention;
pub mod attention_calibration;
pub mod decision;
pub mod error;
pub mod face_backoff;
pub mod pad_consensus;
pub mod rate_limit;
pub mod release_floor;
pub mod threshold;
pub mod threshold_file;

pub use attention::{
    AttentionConfig, AttentionPose, AttentionRefusal, AttentionSample, AttentionState,
    AttentionTracker, ATTENTION_PITCH_LIMIT_DEG, DEFAULT_ATTENTION_DWELL_MS,
    DEFAULT_ATTENTION_MAX_PITCH_DEG, DEFAULT_ATTENTION_MAX_YAW_DEG,
    DEFAULT_ATTENTION_MIN_PITCH_DEG, MAX_ATTENTION_DWELL_MS, MAX_ATTENTION_SAMPLE_GAP_MS,
    MAX_ATTENTION_YAW_DEG, MIN_ATTENTION_DWELL_MS, MIN_ATTENTION_YAW_DEG,
};
pub use attention_calibration::{
    suggest_attention_window, AttentionCalibration, AttentionCalibrationError,
    ATTENTION_CALIBRATION_BASE_MARGIN_DEG, ATTENTION_CALIBRATION_SPREAD_FACTOR,
    MAX_ATTENTION_CALIBRATION_SAMPLES, MAX_ATTENTION_CALIBRATION_SPREAD_DEG,
    MIN_ATTENTION_CALIBRATION_SAMPLES,
};
pub use decision::{evaluate_decision, AuthContext, AuthorizationEngine};
pub use error::PolicyError;
pub use face_backoff::{BackoffDecision, FaceBackoff, FaceBackoffConfig, FaceBackoffEntry};
pub use pad_consensus::{
    ConsensusDecision, FrameClass, FrameEvaluation, PadAggregator, PadConsensusConfig,
    DEFAULT_PAD_CONSENSUS_REQUIRED, DEFAULT_PAD_CONSENSUS_WINDOW, MAX_PAD_CONSENSUS_WINDOW,
};
pub use rate_limit::{RateLimitConfig, RateLimiter};
pub use release_floor::{verdict_release_ns, verdict_waits_for_floor};
pub use threshold::{ThresholdConfig, ThresholdConfigBuilder};
pub use threshold_file::{pipeline_thresholds_from_toml, ThresholdConfigFile, ThresholdFileError};
