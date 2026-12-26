//! `soos-vision` — Local facial verification preprocessing, affine alignment,
//! and cosine matching pipeline for Linux Biometric PAM.
//!
//! Provides:
//! - Pure Rust color conversions for V4L2 frames (`YUYV 4:2:2`, `Grey`, `RGB24`, `MJPEG`)
//! - Standard 5-point facial landmark affine alignment to 112x112 crops (ArcFace / InsightFace)
//! - Cosine similarity matcher with zero-norm and dimension protections
//! - `VisionPipeline` orchestrator enforcing the single-face security invariant
//! - Format-aware PAD policy: fail-closed IR gate and stricter threshold for `Grey` frames
//! - Active-illumination lit/unlit differential cues for IR frames (veto only, uncalibrated)
//! - Pre-PAD face quality gate: minimum face size and optional PAD crop sharpness floor
//! - Preparation of the camera preview frames served by `soos-daemon` (bounded, no I/O)

#![forbid(unsafe_code)]

pub mod align;
pub mod color;
pub mod crop;
pub mod distance;
pub mod error;
pub mod ir_active;
pub mod ir_liveness;
pub mod letterbox;
pub mod matcher;
pub mod pad_fusion;
pub mod pipeline;
pub mod pose;
pub mod preview_image;
pub mod quality;
pub mod scene;

pub use align::{align_face_112, TARGET_LANDMARKS_112};
pub use color::{convert_to_rgb, convert_to_rgb_cow};
pub use crop::{
    crop_and_resize, crop_pad_context, effective_pad_scale, expand_bbox_for_pad, pad_crop_window,
    PadCropWindow,
};
pub use distance::{face_frame_ratio, FaceDistanceBand, MIN_FACE_RATIO_OFF};
pub use error::VisionError;
pub use ir_active::{
    evaluate_ir_active_cues, ir_active_statistics, IrActiveConfig, IrActiveConfigError,
    IrActiveCuesClear, IrActiveRejection, IrActiveStatistics,
};
pub use ir_liveness::{
    evaluate_ir_gate, ir_crop_statistics, rgb_is_achromatic, rgb_is_uniform, IrCropStatistics,
    IrGateRejection, PadInputModality, ACHROMATIC_CHANNEL_TOLERANCE, DEFAULT_IR_PAD_THRESHOLD,
    IR_MAX_MEAN_LUMA, IR_MIN_LUMA_STDDEV, IR_MIN_MEAN_LUMA, IR_MIN_TEXTURE_ENERGY,
    MAX_ACHROMATIC_SAMPLES,
};
pub use letterbox::{letterbox_params, letterbox_resize, LetterboxParams};
pub use matcher::{cosine_similarity, match_embeddings, MatchResult};
pub use pad_fusion::fuse_pad_results;
pub use pipeline::{
    PipelineOutput, VerificationOutcome, VisionAnalysis, VisionPipeline, VisionPipelineConfig,
    DEFAULT_MATCH_THRESHOLD, DEFAULT_MIN_FACE_CONFIDENCE, DEFAULT_NMS_IOU_THRESHOLD,
    DEFAULT_PAD_THRESHOLD, MAX_PAD_ENSEMBLE_MODELS,
};
pub use pose::{compute_face_geometry, estimate_head_pose, FaceGeometry, HeadPose};
pub use quality::{
    laplacian_variance, FaceQualityRejection, DEFAULT_MIN_FACE_WIDTH_PX,
    DEFAULT_MIN_PAD_CONTEXT_SCALE, DEFAULT_MIN_PAD_CROP_SHARPNESS,
};
pub use scene::{
    frame_scene_usable, scene_stats, SceneStats, MAX_SCENE_MEAN_LUMA, MIN_SCENE_BLOCK_SPREAD,
    MIN_SCENE_MEAN_LUMA, SCENE_GRID,
};
