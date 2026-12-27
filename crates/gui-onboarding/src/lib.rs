//! # soos-gui-onboarding
//!
//! What the soos desktop app reads and changes on this PC, without drawing anything (GitHub #920,
//! ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`, `soos-gui` and `soos-admin-cli`"): the
//! features and their switches, the state of the service, the administrator actions, the settings
//! and the preferences of the app. Its page is `Docs/GUI_ONBOARDING_CRATE.md`. Only `soos-gui`
//! depends on it, and shows its modules under its own name.

#![forbid(unsafe_code)]

pub mod daemon_control;
pub mod feature_control;
pub mod intruder_switch;
pub mod lock_eyes_switch;
pub mod onboarding;
pub mod phone_link;
pub mod preferences;
pub mod privileged;
pub mod settings_state;
