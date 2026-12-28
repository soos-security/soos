//! The consolidated integration test target of `soos-admin-cli` (GitHub #671, ADR 2026-12-18
//! "Consolidation of the `soos-gui` and `soos-admin-cli` Integration Test Binaries", the next
//! step named by ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`, `soos-gui` and
//! `soos-admin-cli`"; matrix SPL16).
//!
//! Every integration test suite of the crate is one module of this single test binary, so the
//! test build links the `soos-admin-cli` library and its dependencies once instead of once per
//! file. Each module keeps the stem of the file it was (`gdm_tests.rs` is `mod gdm_tests`), so a
//! test is named `<old_file_stem>::<test name>` and filters such as `cargo test -p
//! soos-admin-cli --test it gdm_tests::` select one suite. `env!("CARGO_BIN_EXE_soos-admin")`
//! still names the built `soos-admin` binary, and the two shell scripts of `tests/` are run by
//! `network_lock_shell_tests` from the crate directory as before.
//!
//! One suite stays a separate binary (the closed allow-list pinned by
//! `soos-invariants::crate_split_contract::test_spl16_admin_cli_test_binaries_match_the_allow_list`):
//! `remote_serve_check_tests` writes executable `tailscale` stubs and runs them; a stub still
//! open for writing is inherited by any child forked meanwhile, so a concurrent spawn of another
//! suite in the same process could make its exec fail with `ETXTBSY`. Its own `SPAWN_LOCK`
//! serializes only its own tests.

#[path = "../common/mod.rs"]
mod common;

mod absence_lock_config_tests;
mod absolute_program_tests;
mod add_user_tests;
mod camera_command_tests;
mod camera_config_shared_reader_tests;
mod camera_config_tests;
mod cli_deadline_json_tests;
mod colour_camera_only_tests;
mod feature_switch_tests;
mod gdm_commented_rule_tests;
mod gdm_flag_path_tests;
mod gdm_followup_tests;
mod gdm_hardening_tests;
mod gdm_restore_stale_backup_tests;
mod gdm_shared_rule_tests;
mod gdm_shared_status_tests;
mod gdm_stack_order_tests;
mod gdm_tests;
mod ir_emitter_command_tests;
mod key_command_tests;
mod key_unlock_config_tests;
mod logs_bounded_file_tests;
mod logs_tests;
mod lost_mode_cli_tests;
mod lost_mode_persistence_cli_tests;
mod network_lock_hardening_tests;
mod network_lock_install_tests;
mod network_lock_shell_tests;
mod network_lock_status_tests;
mod pam_success_done_tests;
mod presence_intent_status_tests;
mod proximity_findings_913_tests;
mod proximity_pair_tests;
mod proximity_status_tests;
mod redact_shapes_tests;
mod redact_tests;
mod redact_utf8_offset_tests;
mod scaffold_tests;
mod settings_apply_tests;
mod settings_text_tests;
mod sonar_config_tests;
mod status_memory_locked_tests;
mod status_tests;
mod test_pam_acceptance_tests;
mod test_pam_exit_deadline_tests;
mod test_pam_freshness_tests;
mod test_pam_request_id_tests;
mod test_pam_tests;
mod wire_tag_tests;
