//! Contract tests of `soos-setup-tui` (GitHub #707 first slice, spec
//! `AI/architect_spec_setup_wizard.md`, matrix STW1–STW11; second slice
//! `AI/architect_spec_setup_tui_screen.md`, STW13–STW17; third slice
//! `AI/architect_spec_setup_phase_retry.md`, STW18–STW20; #707.8
//! `AI/architect_spec_setup_phase_model.md`, STW21–STW22, and
//! `AI/architect_spec_setup_root_phase_retry.md`, STW23–STW25). One test binary for the crate
//! (AGENTS.md "Crate Granularity").

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "contract tests assert directly and panic on failure"
)]

mod absence_lock_tests;
mod answers_tests;
mod cli_tests;
mod command_tests;
mod decisions_tests;
mod eye_model_tests;
mod flow_tests;
mod input_tests;
mod key_unlock_tests;
mod phase_retry_tests;
mod platform_tests;
mod progress_tests;
mod sonar_tests;
mod ui_tests;
mod wizard_tests;
