//! Pure JPEG path of the live camera view of the soos remote companion (GitHub #671, PR 2 of
//! the split of the companion; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and 5;
//! ADR 2026-12-10 "Split of `soos-remote` Into Domain Crates"; ADR 2026-10-07 "Live Camera View
//! in `soos-remote` Through the Daemon Preview Channel").
//!
//! - [`camera_jpeg`]: validation, conversion and bounded baseline JPEG encoding of one daemon
//!   preview frame (Grey, YUYV or RGB24 only);
//! - [`CameraWidth`]: the output width mode of the live view.
//!
//! No I/O, no clock, no logging, no Tokio, no image decoder. This file is the single source of
//! the constants of the JPEG path; the companion re-exports them at its crate root and
//! re-exports [`CameraWidth`] from its `config` module.

#![forbid(unsafe_code)]

pub mod camera_jpeg;

/// Output width of the live view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraWidth {
    /// Source size (at most 640x480).
    #[default]
    Full,
    /// 2x2 box downscale when the source is wider than `CAMERA_HALF_WIDTH`.
    Half,
}

// ---------------------------------------------------------------------------------------
// Live camera view (ADR 2026-10-07, architect spec `AI/architect_spec_remote_live_camera.md`).
// ---------------------------------------------------------------------------------------

/// `camera_width` of the full source size.
pub const CAMERA_FULL_WIDTH: u32 = 640;
/// `camera_width` of the 2x downscale.
pub const CAMERA_HALF_WIDTH: u32 = 320;
/// Smallest accepted source width and height.
pub const CAMERA_MIN_SOURCE_DIM: u32 = 16;
/// Largest accepted source width.
pub const CAMERA_MAX_SOURCE_WIDTH: u32 = 640;
/// Largest accepted source height.
pub const CAMERA_MAX_SOURCE_HEIGHT: u32 = 480;
/// Largest converted pixel buffer (640 x 480 x 3).
pub const CAMERA_MAX_SCRATCH_BYTES: usize = 921_600;
/// JPEG sink capacity; the sink never grows.
pub const MAX_CAMERA_JPEG_BYTES: usize = 524_288;
