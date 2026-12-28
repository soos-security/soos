//! The consolidated integration test target of `soos-remote` (GitHub #671, spec
//! `AI/architect_spec_split_remote_daemon.md` section 4, PR 7, matrix SPL16).
//!
//! Every integration test suite of the crate is one module of this single test binary, so the
//! test build links the `soos-remote` library and its dependency graph (tokio, zbus, the
//! RustCrypto stack) once instead of once per file. Each module keeps the stem of the file it
//! was (`server_tests.rs` is `mod server_tests`), so a test is named
//! `<old_file_stem>::<test name>` and filters such as `cargo test -p soos-remote --test it
//! server_tests::` select one suite.
//!
//! Three suites stay separate binaries (the closed allow-list of the spec, pinned by
//! `soos-invariants::crate_split_contract::test_spl16_test_binaries_match_the_allow_list`):
//! `process_guard_tests` (lowers `RLIMIT_CORE` and clears the dumpable flag of the process),
//! `log_filter_tests` (sets `RUST_LOG` in the process environment) and `ring_server_tests`
//! (drives real `RingSupervisor` threads polled in wall-clock time).

#[path = "../common/mod.rs"]
mod common;

mod activity_push_tests;
mod alerts_server_tests;
mod alerts_tests;
mod android_app_tests;
mod android_assets_tests;
mod android_push_tests;
mod auth_capacity_tests;
mod auth_server_tests;
mod auth_store_tests;
mod battery_config_tests;
mod battery_routes_tests;
mod battery_server_tests;
mod camera_challenge_tests;
mod camera_config_tests;
mod camera_ipc_tests;
mod camera_routes_tests;
mod camera_server_tests;
mod camera_slot_tests;
mod config_permission_tests;
mod config_tests;
mod credentials_tests;
mod device_bound_tests;
mod direct_biometric_tests;
mod enroll_tests;
mod intruder_challenge_tests;
mod intruder_config_tests;
mod intruder_engine_tests;
mod intruder_followup_tests;
mod intruder_light_tests;
mod intruder_phone_tests;
mod intruder_push_tests;
mod intruder_status_tests;
mod intruder_threshold_engine_tests;
mod intruder_threshold_tests;
mod journal_process_tests;
mod journal_resolver_tests;
mod journal_scope_tests;
mod journal_tests;
mod locate_server_tests;
mod lock_screen_reresolve_tests;
mod lock_screen_typo_fixture_tests;
mod logind_error_name_tests;
mod lost_mode_ipc_tests;
mod lost_mode_other_routes_tests;
mod lost_mode_server_tests;
mod lost_mode_unlock_refusal_tests;
mod offline_server_tests;
mod offline_tests;
mod owner_reachability_tests;
mod passkey_visibility_server_tests;
mod passkey_watch_tests;
mod phone_command_tests;
mod phone_interface_tests;
mod push_padding_tests;
mod push_receipt_tests;
mod push_server_tests;
mod push_system_socket_tests;
mod push_tests;
mod remote_reach_tests;
mod ring_config_tests;
mod ring_routes_tests;
mod routes_tests;
mod scene_asset_tests;
mod self_origin_tests;
mod server_tests;
mod session_cap_tests;
mod session_tests;
mod settings_catalogue_tests;
mod setup_render_tests;
mod socket_tests;
mod tailnet_caller_tests;
mod tailnet_session_tests;
mod tap_notice_tests;
mod unlock_gate_tests;
mod unlock_history_tests;
mod unlock_permit_ipc_tests;
mod unlock_permit_server_tests;
mod websession_suspend_tests;
