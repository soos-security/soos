//! # soos-gui-onboarding
//!
//! What the soos desktop app reads and changes on this PC, without drawing anything (GitHub #920,
//! ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`, `soos-gui` and `soos-admin-cli`"): the
//! features and their switches, the source of the camera pictures, the state of the service, the administrator actions, the settings
//! and the preferences of the app. Its page is `Docs/GUI_ONBOARDING_CRATE.md`. Only `soos-gui`
//! depends on it, and shows its modules under its own name.

#![forbid(unsafe_code)]

pub mod camera_mode;
pub mod camera_source;
pub mod daemon_control;
pub mod draft;
pub mod feature_control;
pub mod hwkey_status;
pub mod intruder_switch;
pub mod ipc_camera;
pub mod lock_eyes_switch;
pub mod onboarding;
pub mod own_settings;
pub mod phone_link;
pub mod phones;
pub mod preferences;
pub mod privileged;
pub mod proximity_status;
pub mod settings_state;
pub mod sonar_status;
