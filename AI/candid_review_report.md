# Candid Review Report

- **Date**: 2026-12-27
- **Target Branch**: `feat/colour-camera-only`
- **Base (merge-base)**: `869a526f`
- **Review round**: 5 (round 4 approved the change on base `b9847b5e`; this round reviews it after the merge of `main`, commit `e9544fe3`)
- **Reviewed-Diff-Fingerprint**: `9b076610104d1960f51f1587621e28de43948c585dd49939ae7acc99edadce4c`
- **Audited Files**: `.github/workflows/ci.yml`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_colour_camera_only.md`, `AI/walkthroughs/498_colour_camera_only.md`, `Docs/BIOMETRIC_STORE_CRATE.md`, `Docs/CAMERA_V4L_CRATE.md`, `Docs/DAEMON.md`, `Docs/ENROLLMENT_CLI.md`, `Docs/GUI_APPLICATION.md`, `Docs/VISION_CRATE.md`, `README.md`, `crates/admin-cli/Cargo.toml`, `crates/admin-cli/src/args.rs`, `crates/admin-cli/src/camera.rs`, `crates/admin-cli/src/daemon_config.rs`, `crates/admin-cli/src/main.rs`, `crates/admin-cli/tests/it/camera_config_shared_reader_tests.rs`, `crates/admin-cli/tests/it/camera_config_tests.rs`, `crates/admin-cli/tests/it/colour_camera_only_tests.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/biometric-store/src/store.rs`, `crates/biometric-store/src/template.rs`, `crates/biometric-store/tests/colour_camera_flag_tests.rs`, `crates/camera-v4l/Cargo.toml`, `crates/camera-v4l/src/config.rs`, `crates/camera-v4l/src/daemon_config.rs`, `crates/camera-v4l/src/diagnostics.rs`, `crates/camera-v4l/src/error.rs`, `crates/camera-v4l/src/lib.rs`, `crates/camera-v4l/src/resolver.rs`, `crates/camera-v4l/src/sensor.rs`, `crates/camera-v4l/src/status.rs`, `crates/camera-v4l/src/v4l_impl.rs`, `crates/camera-v4l/src/v4l_impl/supervisor_tests.rs`, `crates/camera-v4l/tests/colour_camera_only_tests.rs`, `crates/camera-v4l/tests/dual_sensor_tests.rs`, `crates/camera-v4l/tests/enumeration_tests.rs`, `crates/camera-v4l/tests/resolver_tests.rs`, `crates/daemon/Cargo.toml`, `crates/daemon/src/config.rs`, `crates/daemon/src/consensus.rs`, `crates/daemon/src/intent_burst.rs`, `crates/daemon/src/main.rs`, `crates/daemon/src/pipeline.rs`, `crates/daemon/src/presence/worker.rs`, `crates/daemon/src/presence/worker/absence_lock.rs`, `crates/daemon/tests/it/camera_resolution_tests.rs`, `crates/daemon/tests/it/colour_camera_only_tests.rs`, `crates/daemon/tests/it/config_tests.rs`, `crates/daemon/tests/it/daemon_review_minor_tests.rs`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/pipeline_integration_tests.rs`, `crates/enrollment-cli/Cargo.toml`, `crates/enrollment-cli/src/error.rs`, `crates/enrollment-cli/src/main.rs`, `crates/enrollment-cli/src/service.rs`, `crates/enrollment-cli/tests/camera_resolver_parity_tests.rs`, `crates/enrollment-cli/tests/colour_camera_only_tests.rs`, `crates/enrollment-cli/tests/daemon_config_shared_reader_tests.rs`, `crates/enrollment-cli/tests/device_resolution_hermetic_tests.rs`, `crates/enrollment-cli/tests/verify_pad_report_tests.rs`, `crates/gui/src/app.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/main.rs`, `crates/gui/tests/it/colour_camera_only_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/vision/src/error.rs`, `crates/vision/src/ir_liveness.rs`, `crates/vision/src/pipeline.rs`, `crates/vision/src/quality.rs`, `crates/vision/tests/colour_only_policy_tests.rs`, `crates/vision/tests/content_modality_tests.rs`, `crates/vision/tests/ir_pad_policy_tests.rs`, `crates/vision/tests/ir_sensor_policy_tests.rs`, `crates/vision/tests/pad_ensemble_tests.rs`, `scripts/camera_report.sh`, `tests/invariants/src/colour_camera_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

No critical or major finding. The merge is correct, and no path was found by which an infrared picture becomes an unlock or a presence match in an installed build.

- **What the merge changed in this branch**: nothing in the code. Compared line by line, the change on the new base differs from the approved one only in the walkthrough number (492 to 498) and in statements about `sudo`. Compared with an automatic merge, the merge commit differs only in `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, this report and the walkthrough.
- **What it could have broken**: the cut-off of late inferences (#1036) and the refusal of a picture without colour work together without a new difference between a live face and an attack (section 3).
- **New findings**: one minor finding that earlier rounds missed (the picture rule does not look at RGB24 pictures, which the app receives from the daemon for cameras wider than 640 pixels), and five suggestions, two of them already known.

By reading only: this review ran no build, no test and no camera. It ran `scripts/candid_review.sh` (static checks, passed) and recomputed the fingerprint. Gate results reported by the coordinator, not verified here: fmt and clippy clean; full workspace run 8519 passed and 2 failed (LKG7, LKK9, which compare the working tree with the merge base while the merge was not committed), then `soos-invariants` 1796 passed after the commit; doctests pass; the installed-configuration step of CI passes. `cargo deny` was not run (not installed); CI runs it. CCO19 and CCO20 still wait for the owner's hardware.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

18 removed assertion lines, the same as in round 4. None is lost without a replacement of equal strength, and no threshold in a test changed. The branch edits no test that `main` added or changed since `b9847b5e`, except the module list `crates/daemon/tests/it/main.rs` (one added line).

- Default `PreferIr` becomes `RgbOnly`, or the infrared alias becomes the colour alias: `dual_sensor_tests` (1), `camera_config_tests` (5, with the `prefer_ir (default)` note), `camera_config_shared_reader_tests` (1), `camera_resolver_parity_tests` (2), `daemon_config_shared_reader_tests` (6), `device_resolution_hermetic_tests` (2). Justified by the owner decision and ADR 2026-12-26.
- `daemon_review_minor_tests` (1): "no warning" becomes an exact count, and never "not recognized". Justified by CCO4.
- Changed expectations without a removed `assert` line: `config_tests`, `camera_resolution_tests`. Same reason.
- Explicit opt-in to infrared, assertions untouched: `resolver_tests`, `enumeration_tests`, `supervisor_tests`, `ir_pad_policy_tests`, `ir_sensor_policy_tests`, `content_modality_tests`, `pad_ensemble_tests`, `pipeline_integration_tests`, `verify_pad_report_tests`.
- New escape hatches: three `cfg_attr(not(feature = "infrared-lab"), ignore)` in `supervisor_tests`; these tests still run in the `--all-features` gate. Accepted.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Places that match on `VisionError` after the merge: `detector_hit` and `consensus_loop` (`consensus.rs`), `judge` (`intent_burst.rs`), enrolment and verification (`service.rs`). All handle `NoColour`; none falls into the "abort the request" branch: PASS.
- Camera selection and pipeline construction added by `main` (activity history, last way of opening, preview preparation, PIN relay, face service list): none selects a camera, builds a production pipeline or reads `SensorPreference`: PASS.
- `PresenceWorker` after the merge: the unlock record of #1011 is written only after a successful `UnlockSession`; the held absence watch never reaches it. The working-camera check still runs before every early return except the kill switch: PASS.
- Move of the preview preparation to `soos-vision` (#1031): only paths and comments changed. The infrared stamp still becomes a greyscale preview, which the app then refuses: PASS. The RGB24 case is finding 1.
- Conflict resolution: `AI/DECISIONS.md` is `main` plus exactly one entry. `AI/VERIFICATION_MATRIX.md` is `main` plus the CCO component; the changed rows are CAM1, ASG3, ASG4, CLP2, CSR1, CSR2, CHT3 and DHX5, all for the new default or a renamed test. No row lost, no new duplicate row identifier, no conflict marker: PASS.
- `sudo` statement of the walkthrough and CCO19: `DEFAULT_ELEVATION_POLICY` is `Deny`, so it is right after #1034: PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not touched by the branch. A refused picture runs fewer models than a colour one, so it cannot lengthen an inference: PASS.
- Verdict: a refused picture is recorded as "no face", so the run continues to the deadline and the denial is held to the same floor as every other one: PASS.
- Cut-off after refused pictures: `inference_abandoned` is tested before the class of the last capture, so the answer is `Deny` / `ScoreBelowThreshold`, as for a veto, and never `NoFace`: PASS.
- Cut-off of a picture without colour: same answer and same face-in-view mark as for a colour one: PASS.

### Panic Safety & Fail-Closed

- `NoColour` is decided from the pixels and the sensor stamp, before the liveness model, so neither its answer, its duration nor its mark can depend on the liveness result: PASS.
- A grey picture between two passing captures breaks the run of consecutive passes; it never counts as one: PASS.
- No `unwrap`, `expect` or indexing added to production code: PASS.
- Infrared node in an installed build: `enforced()` in the resolver, `plan_colour_capture` before any format or stream, and `allow_monochrome` tied to the same preference in the daemon, `soos-enroll` and the app: PASS.

### Test Integrity & Anti-Weakening

- CCO9 counts the calls of the liveness model and fails if it runs; CCO11 uses a template that matches the scene: PASS.
- The tests of the cut-off (DRC1–DRC8) use colour pictures, since they reach the embedding with the default pipeline; they are not made empty by the new rule: PASS.
- The mark for a picture without colour has no test: finding 2.

### Memory, Bounds & Secrets

- One camera check in flight at most, 1 s limit; no new data in logs; no personal data in the documents of the branch: PASS.

### Supply Chain & Automation

- No new dependency, `Cargo.lock` unchanged. `infrared-lab` is named only by its own crate and by `[dev-dependencies]`; every shipping build found (`setup.sh`, `install.sh`, the package scripts, `nix/package.nix` with `doCheck = false`) uses `cargo build` without `--all-features` or `--all-targets`: PASS.
- `crates/daemon/src` is at 19,678 lines, under the limit of 20,000: finding 3.

### English-Only Policy

- PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `crates/vision/src/ir_liveness.rs:161` with `crates/vision/src/preview_image.rs:124` and `crates/gui/src/app.rs:2196` — the content rule covers YUYV, NV12 and MJPEG, not RGB24. The daemon turns an uncompressed colour-format picture wider than 640 pixels into RGB24 for the app, so the app can enrol from a grey picture (very dim light, or an infrared node that calls itself a colour camera) and still record "colour camera". The comment at `app.rs:2196` and constraint 1 of walkthrough 498 say this cannot happen. Not a way in: unlocking uses the daemon's own pictures, which are checked, the colour liveness model still runs, and the mark never enters a decision. It existed before the merge. Correction, now or in a follow-up: record the limit in section 9 of the spec, or apply the content rule to RGB24 pictures from the daemon.
2. **[SUGGESTION]** `crates/daemon/src/consensus.rs:65` — no test covers the face-in-view mark for a picture without colour, although walkthrough 498 section 7 states it. The `matches!` is not exhaustive, so removing the line would compile and pass. Add one case next to the LEF4 tests.
3. **[SUGGESTION]** `AGENTS.md:165` — the branch adds 163 lines to `crates/daemon/src` and leaves about 320 before the split limit, while the text says about 560. Refresh the figure and plan the extraction of `config.rs` before the next daemon change.
4. **[SUGGESTION, exists on `main`, outside this change]** `crates/daemon/src/dispatcher.rs:2540` — the reason follows the last capture. Someone who shows a face and then removes it gets `NoFace` if the liveness check had passed, and `ScoreBelowThreshold` if it had failed. A non-root process that sends its own request can read this difference. A picture that turns grey now does the same as removing the face; it adds no new information. Worth its own issue.
5. **[SUGGESTION, known]** `crates/admin-cli/src/camera.rs:380` — the note "by-id IR token ignored (stem shared by several capture nodes)" is also printed when the card name is what is shared.
6. **[SUGGESTION, known]** `crates/camera-v4l/src/v4l_impl.rs:979` — on modules with `IR` in their shared name, each camera wake lists all cameras again; not measured against the 1000 ms PAM budget. Recorded in walkthrough 498 section 7.

## 5. Final Verdict

**VERDICT: APPROVED**
