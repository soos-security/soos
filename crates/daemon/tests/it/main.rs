//! The consolidated integration test target of `soos-daemon` (GitHub #671, spec
//! `AI/architect_spec_split_remote_daemon.md` section 4, PR 6, matrix SPL16).
//!
//! Every integration test suite of the crate is one module of this single test binary, so the
//! test build links the `soos-daemon` library and its dependency graph (tokio, zbus, ONNX
//! Runtime, the camera stack and both stores) once instead of once per file. Each module keeps
//! the stem of the file it was (`dispatcher_tests.rs` is `mod dispatcher_tests`), so a test is
//! named `<old_file_stem>::<test name>` and filters such as `cargo test -p soos-daemon --test it
//! dispatcher_tests::` select one suite.
//!
//! The suites that stay separate binaries form the closed allow-list pinned by
//! `soos-invariants::crate_split_contract::test_spl16_daemon_test_binaries_match_the_allow_list`
//! (reasons in `Docs/DAEMON.md`, section "Integration test binaries"): they change or depend on
//! process-global state (memory locking, `RLIMIT_CORE` and the dumpable flag, the panic hook,
//! a global `tracing` subscriber, `tracing` callsite interest, the process-wide account lookup
//! cap, ONNX Runtime sessions next to timing-sensitive tests), or scripts and docs name them as
//! `--test` targets.

#[macro_use]
#[path = "../common/mod.rs"]
mod common;

mod admission_limits_tests;
mod auth_elevation_config_tests;
mod backoff_clock_failure_tests;
mod backoff_password_required_store_tests;
mod backoff_store_tests;
mod camera_health_tests;
mod camera_resolution_tests;
mod camera_trust_tests;
mod check_config_tests;
mod colour_camera_only_tests;
mod config_guard_rail_tests;
mod config_known_keys_913_tests;
mod config_tests;
mod config_validation_tests;
mod connection_timeout_default_tests;
mod consensus_face_too_close_tests;
mod consensus_suspend_gap_tests;
mod daemon_followups_tests;
mod daemon_review_minor_tests;
mod dead_man_presence_tests;
mod dead_man_rule_tests;
mod denial_release_cutoff_tests;
mod denial_timing_oracle_tests;
mod dispatcher_tests;
mod event_camera_order_tests;
mod evidence_global_cap_config_tests;
mod evidence_key_opt_in_tests;
mod evidence_retention_tests;
mod eye_state_backend_tests;
mod face_backoff_password_required_config_tests;
mod face_quality_gate_tests;
mod face_service_scope_tests;
mod graceful_shutdown_tests;
mod health_tests;
mod hwkey_removal_tests;
mod hwkey_unlock_tests;
mod inference_budget_tests;
mod inference_priority_tests;
mod inference_threads_config_tests;
mod inference_warmup_tests;
mod ir_emitter_daemon_config_tests;
mod key_rotation_guard_tests;
mod key_sealing_guard_tests;
mod last_unlock_tests;
mod lock_state_board_tests;
mod lock_state_dispatcher_tests;
mod lock_state_face_board_tests;
mod lock_state_face_dispatcher_tests;
mod lock_state_presence_tests;
mod log_flood_tests;
mod log_throttle_tests;
mod logging_audit_test;
mod lost_mode_guard_tests;
mod lost_mode_sign_tests;
mod model_deployment_tests;
mod pad_live_camera_check_tests;
mod password_failed_evidence_offload_tests;
mod password_succeeded_reset_tests;
mod peer_limits_tests;
mod peercred_tests;
mod pipeline_init_tests;
mod policy_concurrency_tests;
mod presence_absence_arm_tests;
mod presence_absence_lock_tests;
mod presence_account_binding_tests;
mod presence_attention_tests;
mod presence_candid_review_tests;
mod presence_config_tests;
mod presence_consensus_tests;
mod presence_face_distance_tests;
mod presence_followups_connect_tests;
mod presence_followups_tests;
mod presence_intent_tests;
mod presence_key_mode_tests;
mod presence_logind_error_name_tests;
mod presence_logind_mapping_tests;
mod presence_period_tests;
mod presence_sonar_tests;
mod presence_stream_settle_tests;
mod presence_tracker_tests;
mod presence_wake_settle_consensus_tests;
mod presence_wake_settle_tests;
mod presence_worker_tests;
mod preview_authorization_tests;
mod preview_downscale_tests;
mod preview_ir_sensor_tests;
mod preview_placement_tests;
mod preview_remote_view_tests;
mod proximity_gate_tests;
mod proximity_tap_phone_vector_tests;
mod proximity_tap_unlock_tests;
mod proximity_tests;
mod rate_limit_reservation_tests;
mod reason_disclosure_tests;
mod remote_unlock_gate_tests;
mod remote_unlock_permit_tests;
mod request_id_logging_tests;
mod response_timestamp_tests;
mod root_first_frame_regression_tests;
mod root_invoker_cap_tests;
mod sd_notify_stamp_tests;
mod sd_notify_tests;
mod session_policy_tests;
mod session_scope_tests;
mod settings_catalogue_tests;
mod sface_template_binding_tests;
mod shutdown_exit_bound_tests;
mod socket_dir_mode_tests;
mod socket_hardening_tests;
mod socket_tests;
mod sonar_intake_tests;
mod stalled_conversation_tests;
mod store_temp_sweep_tests;
mod systemd_hardening_tests;
mod systemd_readiness_tests;
mod systemd_test;
mod tap_unlock_notice_tests;
mod template_check_order_tests;
mod template_model_binding_tests;
mod test_mode_warning_tests;
mod threshold_config_tests;
mod virtual_camera_optin_tests;
mod vision_threshold_parity_tests;
mod warmup_default_tests;
mod wire_discriminator_tests;
