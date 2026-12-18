# Candid Review Report

- **Date**: 2026-12-18
- **Target Branch**: `chore/gui-admin-test-binaries`
- **Base (merge-base)**: `f55919da`
- **Reviewed-Diff-Fingerprint**: `b87d5472c9be3da0aabd1b9c04b7764454f363fe4021764d96eb14585c463b96`
- **Audited Files**: `AGENTS.md`, `AI/DECISIONS.md`, `AI/MOCK_STRATEGY.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/435_gui_admin_cli_test_binaries.md`, `Docs/BLUEZ_PAIRING_CRATE.md`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/DEVELOPMENT_WORKFLOW.md`, `Docs/GUI_APPLICATION.md`, `Docs/HWKEY_ADAPTER_CRATE.md`, `Docs/NETWORK_LOCK.md`, `Docs/UI_MOTION.md`, `crates/admin-cli/tests/common/mod.rs`, `crates/admin-cli/tests/it/absolute_program_tests.rs`, `crates/admin-cli/tests/it/add_user_tests.rs`, `crates/admin-cli/tests/it/camera_command_tests.rs`, `crates/admin-cli/tests/it/camera_config_shared_reader_tests.rs`, `crates/admin-cli/tests/it/camera_config_tests.rs`, `crates/admin-cli/tests/it/cli_deadline_json_tests.rs`, `crates/admin-cli/tests/it/feature_switch_tests.rs`, `crates/admin-cli/tests/it/gdm_commented_rule_tests.rs`, `crates/admin-cli/tests/it/gdm_flag_path_tests.rs`, `crates/admin-cli/tests/it/gdm_followup_tests.rs`, `crates/admin-cli/tests/it/gdm_hardening_tests.rs`, `crates/admin-cli/tests/it/gdm_restore_stale_backup_tests.rs`, `crates/admin-cli/tests/it/gdm_shared_rule_tests.rs`, `crates/admin-cli/tests/it/gdm_shared_status_tests.rs`, `crates/admin-cli/tests/it/gdm_stack_order_tests.rs`, `crates/admin-cli/tests/it/gdm_tests.rs`, `crates/admin-cli/tests/it/ir_emitter_command_tests.rs`, `crates/admin-cli/tests/it/key_command_tests.rs`, `crates/admin-cli/tests/it/logs_bounded_file_tests.rs`, `crates/admin-cli/tests/it/logs_tests.rs`, `crates/admin-cli/tests/it/lost_mode_cli_tests.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/admin-cli/tests/it/network_lock_hardening_tests.rs`, `crates/admin-cli/tests/it/network_lock_install_tests.rs`, `crates/admin-cli/tests/it/network_lock_shell_tests.rs`, `crates/admin-cli/tests/it/network_lock_status_tests.rs`, `crates/admin-cli/tests/it/pam_success_done_tests.rs`, `crates/admin-cli/tests/it/proximity_pair_tests.rs`, `crates/admin-cli/tests/it/proximity_status_tests.rs`, `crates/admin-cli/tests/it/redact_shapes_tests.rs`, `crates/admin-cli/tests/it/redact_tests.rs`, `crates/admin-cli/tests/it/redact_utf8_offset_tests.rs`, `crates/admin-cli/tests/it/scaffold_tests.rs`, `crates/admin-cli/tests/it/status_memory_locked_tests.rs`, `crates/admin-cli/tests/it/status_tests.rs`, `crates/admin-cli/tests/it/test_pam_acceptance_tests.rs`, `crates/admin-cli/tests/it/test_pam_exit_deadline_tests.rs`, `crates/admin-cli/tests/it/test_pam_freshness_tests.rs`, `crates/admin-cli/tests/it/test_pam_request_id_tests.rs`, `crates/admin-cli/tests/it/test_pam_tests.rs`, `crates/admin-cli/tests/it/wire_tag_tests.rs`, `crates/admin-cli/tests/network_lock_install_test.sh`, `crates/admin-cli/tests/network_lock_uninstall_script_test.sh`, `crates/daemon/tests/it/face_service_scope_tests.rs`, `crates/gui/build_support/bindir.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_mode_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/camera_status_retry_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/enrollment_target_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/guided_liveness_feed_tests.rs`, `crates/gui/tests/it/guided_spoof_without_embedding_tests.rs`, `crates/gui/tests/it/import_json_presize_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_failure_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/ipc_preview_cadence_tests.rs`, `crates/gui/tests/it/ipc_preview_freshness_tests.rs`, `crates/gui/tests/it/layout_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/match_reference_selection_tests.rs`, `crates/gui/tests/it/match_reference_zeroize_tests.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_feature_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/program_path_tests.rs`, `crates/gui/tests/it/remote_android_edit_tests.rs`, `crates/gui/tests/it/remote_pending_restart_tests.rs`, `crates/gui/tests/it/remote_view_indicator_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/wire_tag_tests.rs`, `crates/gui/tests/it/worker_pacing_tests.rs`, `tests/invariants/src/arch_faillock_ci_contract.rs`, `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/gdm_hardening_flaky_tests_contract.rs`, `tests/invariants/src/lib.rs` (renames are listed at their new path; 106 files, +581 / -166 with rename detection)

## 1. Executive Summary

The change groups the per-file integration test binaries of `soos-gui` (45 files: 42 move to
`tests/it`, 3 stay separate) and `soos-admin-cli` (41 files: 40 move, 1 stays separate) into one
`tests/it` target each, extends the SPL16 layout contract to both crates, relaxes the SPL16 helper
check for `#[path = "../../…"]` includes in `tests/common/mod.rs`, and re-points documentation,
matrix rows and invariant paths. No production code changes (only a doc comment of
`crates/gui/build_support/bindir.rs`). The review found no CRITICAL or MAJOR defect; one
SUGGESTION on the precision of the SPL16 relaxation.

Verification run (shared build lock, `CARGO_TARGET_DIR=/home/willi363/projet/soos-wf/target`,
built from this worktree):
- `cargo test --locked -p soos-gui --all-features`: lib 10, `camera_status_tests` 10, `it` 418,
  `process_guard_tests` 4, `readme_snapshots` 9 — all pass (441 integration tests).
- `cargo test --locked -p soos-admin-cli --all-features`: lib 72, `it` 382,
  `remote_serve_check_tests` 10 — all pass (392 integration tests).
- `cargo test --locked -p soos-invariants --all-features --lib spl16`: 5 pass; the whole
  `soos-invariants` lib (1516 tests) also passes, so every path contract that reads a moved file
  was re-pointed.

## 2. Test Changes

Mechanical listing on the `-M` diff (`git diff -M origin/main...HEAD`):
- Removed/changed check lines (`^-.*(assert|#[test]|…)`): only an `AI/VERIFICATION_MATRIX.md`
  row (path re-pointed, text otherwise identical) and the doc comment of
  `crates/gui/tests/common/mod.rs` (reworded, same content). No assertion line removed.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- 54 of the 82 moved suites are 100 % similarity renames. The others change only: `include_str!`
  paths gaining one `../` (motion_tests also reflowed by rustfmt), `mod common;` →
  `use crate::common;`, `#[path = "…stamps.rs"] mod stamps;` / `#[path = "…bindir.rs"] mod
  bindir;` → `use crate::common::{stamps,bindir};`, and in `gcv_review_tests.rs` the removal of
  an unused `stamps` include (no `stamps::` use in the file before or after).
- Test-name parity, checked mechanically against `origin/main`: the sorted list of `fn` names
  under `#[test]` in `crates/gui/tests` (441) and `crates/admin-cli/tests` (392) is identical
  before and after; the run counts above add up to the same totals.
- Invariants: `crate_split_contract` gains `GUI_SEPARATE_TEST_BINARIES`,
  `ADMIN_CLI_SEPARATE_TEST_BINARIES`, two SPL16 tests and a planted-departure case for the
  relaxation; three contracts change only a file path (`gdm_hardening_flaky_tests_contract`,
  `lib.rs` gdm matrix resolver, a module doc of `arch_faillock_ci_contract`). No assertion
  weakened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Tried: an undeclared suite in `tests/it` silently not compiling → `it/main.rs` declares
  exactly the 42 / 40 stems on disk, enforced by SPL16 (`declared != on_disk`). PASS.
- Tried: a stale `--test <old_name>` in scripts, CI or docs → none found outside historical
  specs/walkthroughs; `scripts/capture_readme_assets.sh` still targets `readme_snapshots`, which
  stays separate. PASS.
- Tried: matrix / Docs citations of `crates/{gui,admin-cli}/tests/…rs::fn` that no longer
  resolve → scripted check of every citation in `AI/VERIFICATION_MATRIX.md`, `Docs/*.md`,
  `AI/MOCK_STRATEGY.md`: every file exists and every function is defined in it. PASS.
- `include_str!` relative paths: each moved file gains exactly one `../`; the build compiles,
  so every target exists. PASS.

### Shared-Process Safety of the Consolidated Suites
Hunted every suite moved into `it` for process-global state:
- Environment / cwd: no `set_var`, `remove_var`, `set_current_dir` in any moved suite. PASS.
- Signal masks: `ir_emitter` uses `pthread_sigmask` (per thread) and `hwkey`
  `restore_echo_on_interrupt` (`thread_block` + exiting helper thread) is not called by any
  test; Rust `Command` resets the child's mask anyway. PASS.
- rlimits / dumpable / tracing subscriber: `process_guard_tests` and `camera_status_tests` stay
  separate; no moved suite calls `logging::init`, `setrlimit` or `prctl`. PASS.
- Write-then-exec (`ETXTBSY`): the only stubs written with an exec bit in `it`
  (`lock_eyes_row_tests`) are never executed; `import_privacy_tests` runs its written script via
  `/bin/sh <path>` (no exec of the written file); admin-cli suites spawn only
  `CARGO_BIN_EXE_soos-admin`, `bash <repo script>` and `mkfifo`. `remote_serve_check_tests`
  (the one suite that execs written stubs) stays separate. PASS.
- PID-keyed temp paths now share one PID: `camera_mode_tests` (`soos_gui_mode_{missing,stale,
  reachable}_PID.sock`), `ipc_camera_tests` (`soos_gui_{unauthorized,ratelimit,probe_*}_PID`) and
  `layout_tests` (`gui_test_PID.sock`) have pairwise distinct names; `import_privacy_tests` only
  looks for the `.soos_gui_import_` prefix, which no other suite creates; the admin-cli
  stale-temp test keys on the PID inside a per-test tempdir. PASS.
- Library statics: the only `static` with state in `gui`/`admin-cli` sources is a test-only
  `OnceLock` tempdir in `admin-cli/src/status.rs`. PASS.
- CI runs the test phase with nextest (process per test), so the shared-process risk is local
  `cargo test` only; concurrency per binary is unchanged (the harness thread count).

### SPL16 Relaxation
- `external_includes` exempts only module names declared right after a `#[path` attribute that
  starts with `"../../"`, only in `tests/common/mod.rs`; suites under `it/` are still forbidden
  any `#[path`. Tried: `#[path = "../../tests/common/helper.rs"] pub mod helper;` (sneaking a
  helper copy) → the helper name is filtered out of `declared` and the on-disk helper is then
  reported as undeclared. Tried: `#[path = "outside_copy.rs"]` → still a mismatch (pinned by the
  new planted case). The guarantee "every `tests/common` helper declared once, suites reach it only
  through `common`" holds. See SUGGESTION below for a residual corner.

### PAM Concurrency & Deadlines
No change to `crates/pam` or any production path. PASS (not applicable).

### Panic Safety & Fail-Closed
No production code change; `unwrap`/`expect` remain only in test code under the existing
`allow` with reasons. PASS.

### Test Integrity & Anti-Weakening
See section 2: identical test names and counts, no assertion changed, no escape hatch, the
shared `#![allow(dead_code, reason = …)]` in `gui/tests/common/mod.rs` covers only helper
items. PASS.

### Memory, Bounds & Secrets
No change. PASS.

### Supply Chain & Automation
No `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.github/` or `.githooks/` change; manifests keep
automatic test discovery (pinned by SPL16). Two shell test scripts change only a comment. PASS.

### English-Only Policy
All added code, comments, ADR, walkthrough 435 and doc text are English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/crate_split_contract.rs` `external_includes` — the
  exemption keys on the textual prefix `"../../"`, so a `common/mod.rs` entry such as
  `#[path = "../../tests/it/x_tests.rs"] pub mod x;` (a path that climbs out and back into
  `tests/`) would be exempt and compile a suite twice without an SPL16 report. Not exploitable for
  helpers (caught by the helper-set comparison) and not present today; optionally reject exempt
  paths whose normalized target lies under the crate's `tests/` directory.

## 5. Final Verdict

**VERDICT: APPROVED**
