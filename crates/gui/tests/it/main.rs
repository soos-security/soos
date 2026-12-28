//! The consolidated integration test target of `soos-gui` (GitHub #671, ADR 2026-12-18
//! "Consolidation of the `soos-gui` and `soos-admin-cli` Integration Test Binaries", the next
//! step named by ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`, `soos-gui` and
//! `soos-admin-cli`"; matrix SPL16).
//!
//! Every integration test suite of the crate is one module of this single test binary, so the
//! test build links the `soos-gui` library and its dependency graph (`eframe`, ONNX Runtime,
//! the camera stack and both stores) once instead of once per file. Each module keeps the stem
//! of the file it was (`theme_tests.rs` is `mod theme_tests`), so a test is named
//! `<old_file_stem>::<test name>` and filters such as `cargo test -p soos-gui --test it
//! theme_tests::` select one suite.
//!
//! Three suites stay separate binaries (the closed allow-list pinned by
//! `soos-invariants::crate_split_contract::test_spl16_gui_test_binaries_match_the_allow_list`):
//! `process_guard_tests` (lowers `RLIMIT_CORE` and clears the dumpable flag of its own process),
//! `camera_status_tests` (`soos_gui::logging::init` installs the process-global `tracing`
//! subscriber, and the suite asserts that the first call does) and `readme_snapshots` (the
//! README capture harness behind the `readme-capture` feature, run by
//! `scripts/capture_readme_assets.sh` as `--test readme_snapshots`).

#[path = "../common/mod.rs"]
mod common;

mod bounded_output_tests;
mod brand_layout_tests;
mod camera_mode_tests;
mod camera_source_tests;
mod camera_status_retry_tests;
mod card_id_stability_tests;
mod colour_camera_only_tests;
mod daemon_pause_lifetime_tests;
mod draft_tests;
mod enrollment_target_tests;
mod entry_point_tests;
mod feature_control_tests;
mod feature_restart_check_tests;
mod gcv_review_tests;
mod guided_liveness_feed_tests;
mod guided_spoof_without_embedding_tests;
mod hwkey_status_tests;
mod import_json_presize_tests;
mod import_privacy_tests;
mod interface_enrollment_tests;
mod interface_grid_tests;
mod interface_live_tests;
mod interface_opening_tests;
mod interface_profiles_tests;
mod interface_settings_tests;
mod interface_stage_tests;
mod interface_tour_tests;
mod interface_worker_tests;
mod intruder_switch_tests;
mod ipc_camera_failure_tests;
mod ipc_camera_tests;
mod ipc_preview_cadence_tests;
mod ipc_preview_freshness_tests;
mod layout_tests;
mod lock_design_tests;
mod lock_eyes_row_tests;
mod lock_eyes_switch_tests;
mod match_reference_selection_tests;
mod match_reference_zeroize_tests;
mod motion_flicker_tests;
mod motion_tests;
mod onboarding_audit_tests;
mod onboarding_feature_tests;
mod onboarding_state_tests;
mod onboarding_view_tests;
mod own_settings_tests;
mod password_window_tests;
mod phone_link_tests;
mod phones_tests;
mod profiles_lazy_load_tests;
mod program_path_tests;
mod remote_android_edit_tests;
mod remote_pending_restart_tests;
mod remote_view_indicator_tests;
mod responsiveness_tests;
mod reveal_tests;
mod settings_state_tests;
mod sonar_status_tests;
mod store_task_tests;
mod theme_tests;
mod thresholds_tests;
mod wire_tag_tests;
mod worker_pacing_tests;

/// A file of the person's own settings, that nobody else can write whatever the mask of the shell.
#[allow(clippy::unwrap_used, reason = "a fixture of the tests")]
fn write_own(path: &std::path::Path, text: impl AsRef<[u8]>) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
}

/// The folder of such a file.
#[allow(clippy::unwrap_used, reason = "a fixture of the tests")]
fn own_folder(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir(path).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
}
