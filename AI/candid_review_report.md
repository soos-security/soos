# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/colour-camera-only`
- **Base (merge-base)**: `b9847b5e`
- **Review round**: 4 (round 1: `80942b49…` and round 2: `cbf0cec0…`, changes requested; round 3: `8e59326d…`, approved)
- **Reviewed-Diff-Fingerprint**: `2e6b230b58d6f9ca2fd8b47b602e1f0b7acf0811b132848a572d9ec6be1e0089`
- **Audited Files**: `.github/workflows/ci.yml`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_colour_camera_only.md`, `AI/walkthroughs/492_colour_camera_only.md`, `Docs/BIOMETRIC_STORE_CRATE.md`, `Docs/CAMERA_V4L_CRATE.md`, `Docs/DAEMON.md`, `Docs/ENROLLMENT_CLI.md`, `Docs/GUI_APPLICATION.md`, `Docs/VISION_CRATE.md`, `README.md`, `crates/admin-cli/Cargo.toml`, `crates/admin-cli/src/args.rs`, `crates/admin-cli/src/camera.rs`, `crates/admin-cli/src/daemon_config.rs`, `crates/admin-cli/src/main.rs`, `crates/admin-cli/tests/it/camera_config_shared_reader_tests.rs`, `crates/admin-cli/tests/it/camera_config_tests.rs`, `crates/admin-cli/tests/it/colour_camera_only_tests.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/biometric-store/src/store.rs`, `crates/biometric-store/src/template.rs`, `crates/biometric-store/tests/colour_camera_flag_tests.rs`, `crates/camera-v4l/Cargo.toml`, `crates/camera-v4l/src/config.rs`, `crates/camera-v4l/src/daemon_config.rs`, `crates/camera-v4l/src/diagnostics.rs`, `crates/camera-v4l/src/error.rs`, `crates/camera-v4l/src/lib.rs`, `crates/camera-v4l/src/resolver.rs`, `crates/camera-v4l/src/sensor.rs`, `crates/camera-v4l/src/status.rs`, `crates/camera-v4l/src/v4l_impl.rs`, `crates/camera-v4l/src/v4l_impl/supervisor_tests.rs`, `crates/camera-v4l/tests/colour_camera_only_tests.rs`, `crates/camera-v4l/tests/dual_sensor_tests.rs`, `crates/camera-v4l/tests/enumeration_tests.rs`, `crates/camera-v4l/tests/resolver_tests.rs`, `crates/daemon/Cargo.toml`, `crates/daemon/src/config.rs`, `crates/daemon/src/consensus.rs`, `crates/daemon/src/intent_burst.rs`, `crates/daemon/src/main.rs`, `crates/daemon/src/pipeline.rs`, `crates/daemon/src/presence/worker.rs`, `crates/daemon/src/presence/worker/absence_lock.rs`, `crates/daemon/tests/it/camera_resolution_tests.rs`, `crates/daemon/tests/it/colour_camera_only_tests.rs`, `crates/daemon/tests/it/config_tests.rs`, `crates/daemon/tests/it/daemon_review_minor_tests.rs`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/pipeline_integration_tests.rs`, `crates/enrollment-cli/Cargo.toml`, `crates/enrollment-cli/src/error.rs`, `crates/enrollment-cli/src/main.rs`, `crates/enrollment-cli/src/service.rs`, `crates/enrollment-cli/tests/camera_resolver_parity_tests.rs`, `crates/enrollment-cli/tests/colour_camera_only_tests.rs`, `crates/enrollment-cli/tests/daemon_config_shared_reader_tests.rs`, `crates/enrollment-cli/tests/device_resolution_hermetic_tests.rs`, `crates/enrollment-cli/tests/verify_pad_report_tests.rs`, `crates/gui/src/app.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/main.rs`, `crates/gui/tests/it/colour_camera_only_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/vision/src/error.rs`, `crates/vision/src/ir_liveness.rs`, `crates/vision/src/pipeline.rs`, `crates/vision/src/quality.rs`, `crates/vision/tests/colour_only_policy_tests.rs`, `crates/vision/tests/content_modality_tests.rs`, `crates/vision/tests/ir_pad_policy_tests.rs`, `crates/vision/tests/ir_sensor_policy_tests.rs`, `crates/vision/tests/pad_ensemble_tests.rs`, `scripts/camera_report.sh`, `tests/invariants/src/colour_camera_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

No critical or major finding remains. Both major findings of round 2 are fixed, with a test for each. No path was found by which an infrared picture becomes an unlock, an enrolment or a presence match in an installed build, and every failure ends in the password.

The minor finding of round 3 (a warning that could stay hidden) is fixed. Two known suggestions remain; neither blocks the merge.

Scope of this round: one line of code. The commit whose diff has the round 3 fingerprint (`043162bb`) and the one with this fingerprint (`0277eb57`) differ only by `absence_logged = None` in `supervise` and, outside the fingerprint, by this report. Everything else was read in rounds 1 to 3.

By reading only: this review ran no build, test or camera. Gate results reported by the coordinator, not verified here: fmt, clippy, the installed-configuration tests and the doctests pass. The full test run had one failure, `denial_timing_oracle_tests::test_vpad01_spoof_and_non_match_denials_are_latency_indistinguishable`, a wall-clock test reported to fail as often on unmodified `origin/main` (1 run in 12 on each side, same medians). `cargo deny` was not run (not installed); CI runs it. CCO19 and CCO20 still wait for the owner's hardware.

| Round 2 finding | Result |
|---|---|
| 1 MAJOR, a camera that worked before the first unlocked sample was forgotten | Resolved: `note_working_camera` runs on every tick, before the session is looked at |
| 2 MAJOR, check without a time limit | Resolved: 1 s limit, one check in flight, a late or failed check does not hold the lock |
| 3 MINOR, repeated warning on an infrared-only machine | Resolved; its side effect, found in round 3, is fixed in round 4 |
| 4 MINOR, the module exception could hide a plain colour camera | Resolved in the first choice and in re-resolution; constraint 1 reworded |
| 5 SUGGESTION, wording of the `camera list` note | Left as is: finding 1 |
| 6 SUGGESTION, extra camera listing at each wake | Not fixed, recorded in walkthrough 492 section 7: finding 2 |

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Same 18 changed assertions as in rounds 1 and 2; none removed without a replacement of equal strength; no threshold in a test changed. Round 3 only adds tests; round 4 changes none, so the one-line fix has no test of its own (it affects a log level only).

- Default `PreferIr` becomes `RgbOnly`, and the infrared alias becomes the colour alias: `dual_sensor_tests`, `config_tests`, `camera_resolution_tests`, `camera_config_tests`, `camera_config_shared_reader_tests`, `camera_resolver_parity_tests`, `daemon_config_shared_reader_tests`, `device_resolution_hermetic_tests`. Justified by the owner decision (new default).
- Explicit opt-in to `PreferIr` or `allow_monochrome: true`: `resolver_tests`, `enumeration_tests`, `supervisor_tests`, `ir_pad_policy_tests`, `ir_sensor_policy_tests`, `content_modality_tests`, `pad_ensemble_tests`, `pipeline_integration_tests`, `verify_pad_report_tests`. Assertions untouched.
- `test_drm_known_sensor_preference_has_no_warning`: "no warning" becomes an exact count and "never `not recognized`". Justified by CCO4.
- New escape hatches: three `cfg_attr(not(feature = "infrared-lab"), ignore)` in `supervisor_tests`; they still run in the `--all-features` gate. Accepted.
- New in round 3: `test_cco8_a_plain_colour_camera_goes_first`, `test_cco14_unplugging_before_login_or_a_stuck_check_still_locks`. Both fail against the round 2 code.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Webcam works at the login screen, then is unplugged before the session opens: the check is dropped at the next tick, even with no session, no enrolled face or logind unavailable: PASS. A camera in standby still counts as working, so a short stream is not missed: PASS.
- `RgbOnly` choice with no node, no colour node, a plain colour node after a module half, a module half alone: right node and right reason: PASS. The other preferences keep their order: PASS.
- Real loss of a camera after an earlier "not found" at boot: the mark is now cleared when a stream ends in standby as well as in error, so the loss is logged as a warning: PASS. Standby is reached only through an accepted stream, so a refused or missing camera cannot clear the mark and fill the log again: PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is unchanged. The worker waits 1 s at most for the check and is aborted at shutdown if needed: PASS.

### Panic Safety & Fail-Closed

- Check that panics, is late, or is still running: "not refused", so the session can lock: PASS. The in-flight mark is released when the blocking job ends, also after a panic: PASS.
- One late check on an infrared-only machine counts as one missed sample; with the default delay of 8 s a single one does not lock: PASS.

### Test Integrity & Anti-Weakening

- The stuck check of the new test lasts longer than the limit at every attempt, so the test cannot pass through a normal answer: PASS.

### Memory, Bounds & Secrets

- At most one blocking thread is held by a stuck driver: PASS. No new data in logs: PASS.

### Supply Chain & Automation

- Unchanged since round 2: PASS.

### English-Only Policy

- PASS.

## 4. Detailed Findings & Action Items

1. **[SUGGESTION]** `crates/admin-cli/src/camera.rs:380` — the note "by-id IR token ignored (stem shared by several capture nodes)" is also printed when the card name is what is shared.
2. **[SUGGESTION]** `crates/camera-v4l/src/v4l_impl.rs:979` — on modules with `IR` in their shared name, each camera wake lists all cameras again; not measured against the 1000 ms PAM budget. Accepted for now and recorded in the walkthrough.

## 5. Final Verdict

**VERDICT: APPROVED**
