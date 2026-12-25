//! `soos-gui` — Native Linux Biometric PAM live camera visualizer and guided enrollment manager.
//!
//! Provides:
//! - Real-time V4L2 camera streaming with authentic ONNX model overlays (SCRFD, MiniFASNetV2, SFace)
//! - Apple FaceID-style multi-angle guided enrollment flow
//! - Interactive biometric profile consultation and deletion (best-effort in-place
//!   overwrite; the guarantee against recovery is encryption at rest plus master-key
//!   destruction, ADR 2026-09-30 "Biometric Template Erasure Model")

#![forbid(unsafe_code)]

pub mod app;
pub mod args;
pub mod brand;
pub mod camera_mode;
pub mod camera_source;
pub mod camera_status;
pub mod daemon_pause;
pub mod enrollment_target;
pub mod entry_point;
pub mod hwkey_status;
pub mod interface;
pub mod ipc_camera;
pub mod local_time;
pub mod logging;
pub mod motion;
pub mod onboarding_view;
pub mod overlay;
pub mod process_guard;
pub mod profiles_load;
pub mod proximity_status;
pub mod remote_view;
pub mod reveal;
pub mod sonar_status;
pub mod state;
pub mod store_mode;
pub mod store_tasks;
pub mod theme;
pub mod thresholds;
pub mod widgets;
pub mod worker;

pub use app::SoosApp;
pub use args::GuiArgs;
pub use camera_mode::{CameraBlockReason, CameraMode};
pub use ipc_camera::{IpcCameraManager, IpcPreviewError};
// What the app reads and changes on this PC, in its own crate (GitHub #920).
pub use soos_gui_onboarding::{
    daemon_control, feature_control, intruder_switch, lock_eyes_switch, onboarding, preferences,
    privileged, settings_state,
};
