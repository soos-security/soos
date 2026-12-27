# Candid Review Report

- **Date**: 2026-12-27
- **Target Branch**: `feat/colour-camera-only`
- **Base (merge-base)**: `869a526f`
- **Review round**: 6 (round 4 approved the change on base `b9847b5e`; round 5, `9b076610…`, approved it after the merge of `main`, commit `e9544fe3`; this round reviews the answer to round 5, commit `3fb6136f`)
- **Reviewed-Diff-Fingerprint**: `67bcf152505feed5cb6bd9e1855a4a0d9c18bf7eb7bb1cef87a482319b060ed6`
- **Audited Files**: `.github/workflows/ci.yml`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_colour_camera_only.md`, `AI/walkthroughs/498_colour_camera_only.md`, `Docs/BIOMETRIC_STORE_CRATE.md`, `Docs/CAMERA_V4L_CRATE.md`, `Docs/DAEMON.md`, `Docs/ENROLLMENT_CLI.md`, `Docs/GUI_APPLICATION.md`, `Docs/VISION_CRATE.md`, `README.md`, `crates/admin-cli/Cargo.toml`, `crates/admin-cli/src/args.rs`, `crates/admin-cli/src/camera.rs`, `crates/admin-cli/src/daemon_config.rs`, `crates/admin-cli/src/main.rs`, `crates/admin-cli/tests/it/camera_config_shared_reader_tests.rs`, `crates/admin-cli/tests/it/camera_config_tests.rs`, `crates/admin-cli/tests/it/colour_camera_only_tests.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/biometric-store/src/store.rs`, `crates/biometric-store/src/template.rs`, `crates/biometric-store/tests/colour_camera_flag_tests.rs`, `crates/camera-v4l/Cargo.toml`, `crates/camera-v4l/src/config.rs`, `crates/camera-v4l/src/daemon_config.rs`, `crates/camera-v4l/src/diagnostics.rs`, `crates/camera-v4l/src/error.rs`, `crates/camera-v4l/src/lib.rs`, `crates/camera-v4l/src/resolver.rs`, `crates/camera-v4l/src/sensor.rs`, `crates/camera-v4l/src/status.rs`, `crates/camera-v4l/src/v4l_impl.rs`, `crates/camera-v4l/src/v4l_impl/supervisor_tests.rs`, `crates/camera-v4l/tests/colour_camera_only_tests.rs`, `crates/camera-v4l/tests/dual_sensor_tests.rs`, `crates/camera-v4l/tests/enumeration_tests.rs`, `crates/camera-v4l/tests/resolver_tests.rs`, `crates/daemon/Cargo.toml`, `crates/daemon/src/config.rs`, `crates/daemon/src/consensus.rs`, `crates/daemon/src/intent_burst.rs`, `crates/daemon/src/main.rs`, `crates/daemon/src/pipeline.rs`, `crates/daemon/src/presence/worker.rs`, `crates/daemon/src/presence/worker/absence_lock.rs`, `crates/daemon/tests/it/camera_resolution_tests.rs`, `crates/daemon/tests/it/colour_camera_only_tests.rs`, `crates/daemon/tests/it/config_tests.rs`, `crates/daemon/tests/it/daemon_review_minor_tests.rs`, `crates/daemon/tests/it/lock_state_face_dispatcher_tests.rs`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/pipeline_integration_tests.rs`, `crates/enrollment-cli/Cargo.toml`, `crates/enrollment-cli/src/error.rs`, `crates/enrollment-cli/src/main.rs`, `crates/enrollment-cli/src/service.rs`, `crates/enrollment-cli/tests/camera_resolver_parity_tests.rs`, `crates/enrollment-cli/tests/colour_camera_only_tests.rs`, `crates/enrollment-cli/tests/daemon_config_shared_reader_tests.rs`, `crates/enrollment-cli/tests/device_resolution_hermetic_tests.rs`, `crates/enrollment-cli/tests/verify_pad_report_tests.rs`, `crates/gui/src/app.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/main.rs`, `crates/gui/tests/it/colour_camera_only_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/vision/src/error.rs`, `crates/vision/src/ir_liveness.rs`, `crates/vision/src/pipeline.rs`, `crates/vision/src/quality.rs`, `crates/vision/tests/colour_only_policy_tests.rs`, `crates/vision/tests/content_modality_tests.rs`, `crates/vision/tests/ir_pad_policy_tests.rs`, `crates/vision/tests/ir_sensor_policy_tests.rs`, `crates/vision/tests/pad_ensemble_tests.rs`, `scripts/camera_report.sh`, `tests/invariants/src/colour_camera_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

No critical or major finding. One minor finding remains: a sentence added in this round says more than the code does.

**Correction of round 5.** Round 5 said that unlocking uses the daemon's own pictures "which are checked". That is not true for every camera, and the new text of the spec repeats it. The daemon prefers RGB24 when a camera offers it (`FORMAT_PRIORITY`), and the content of an RGB24 picture is never checked, at unlock either. For such a camera the picture check does nothing and only the choice of the camera protects. An infrared node would have to offer RGB24 and carry no infrared sign in its names, formats or sizes; none is known, and the colour liveness model would still run. With that one exception, no path was found by which an infrared picture becomes an unlock or a presence match in an installed build.

Scope of this round: commit `3fb6136f` (one test, one comment, four texts), read against the code. The merge and the rest of the change were read in round 5; the production code is the same except for one comment line.

| Round 5 finding | Result |
|---|---|
| 1 MINOR, RGB24 pictures are not checked | Stated as a limit, but incompletely: finding 1. Not extending the check is justified: contract CRR18 pins the RGB24 rule |
| 2 SUGGESTION, face-in-view mark not tested | Resolved: `test_cco11_a_face_without_colour_is_a_hit` |
| 3 SUGGESTION, size of `soos-daemon` in `AGENTS.md` | Resolved: 19,678 and 68,211 lines counted again; the text says ~19,680, ~68,210 and about 320 left |
| 4 SUGGESTION, denial reason follows the last capture | Exists on `main`; to be reported separately: finding 2 |
| 5 and 6 SUGGESTION, known | Left as is: findings 3 and 4 |

By reading only: this review ran no build, no test and no camera. It ran `scripts/candid_review.sh` (static checks, passed) and recomputed the fingerprint. Gate results reported by the coordinator, not verified here: after `3fb6136f`, fmt and clippy (workspace, all features) clean, and the tests of `soos-daemon`, `soos-gui` and `soos-invariants` pass (1103, 431 and 1796 in their main binaries); before it, the full workspace run gave 8519 passed and 2 failed (LKG7, LKK9, which compare the working tree with the merge base while the merge was not committed), and `soos-invariants` passed after that commit. `cargo deny` was not run (not installed); CI runs it. CCO19 and CCO20 still wait for the owner's hardware.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

18 removed assertion lines, the same as in round 4. None is lost without a replacement of equal strength, and no threshold in a test changed. The branch edits no test that `main` added or changed since `b9847b5e`, except the module list `crates/daemon/tests/it/main.rs` (one added line).

- New in this round: `test_cco11_a_face_without_colour_is_a_hit`. The helper `consensus_marks` of `lock_state_face_dispatcher_tests` now passes its format to `consensus_marks_in`; the existing LEF4 tests keep RGB24 and their assertions.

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
- Move of the preview preparation to `soos-vision` (#1031): only paths and comments changed. The infrared stamp still becomes a greyscale preview, which the app then refuses: PASS.
- New texts against the code: CRR18, the RGB24 preview above 640 pixels, the comment in `app.rs`, constraint 1 of the walkthrough, CCO11 and the figures of `AGENTS.md` are right. The last sentence of spec section 9 is not: finding 1.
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
- Infrared node in an installed build: `enforced()` in the resolver, `plan_colour_capture` before any format or stream, and `allow_monochrome` tied to the same preference in the daemon, `soos-enroll` and the app: PASS, except the content of RGB24 pictures (finding 1).

### Test Integrity & Anti-Weakening

- CCO9 counts the calls of the liveness model and fails if it runs; CCO11 uses a template that matches the scene: PASS.
- The tests of the cut-off (DRC1–DRC8) use pictures that the new rule accepts, since they reach the embedding with the default pipeline; they are not made empty by the new rule: PASS.
- The new CCO11 test uses a face that passes the size and landmark checks, so it reaches the colour refusal; no other result of that run would set the mark. The coordinator reports that it fails without the `NoColour` line: PASS.

### Memory, Bounds & Secrets

- One camera check in flight at most, 1 s limit; no new data in logs; no personal data in the documents of the branch: PASS.

### Supply Chain & Automation

- No new dependency, `Cargo.lock` unchanged. `infrared-lab` is named only by its own crate and by `[dev-dependencies]`; every shipping build found (`setup.sh`, `install.sh`, the package scripts, `nix/package.nix` with `doCheck = false`) uses `cargo build` without `--all-features` or `--all-targets`: PASS.
- `crates/daemon/src` is at 19,678 lines, under the limit of 20,000, and `AGENTS.md` now says so: PASS.

### English-Only Policy

- PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `AI/architect_spec_colour_camera_only.md:108` — "the daemon still checks its own pictures at each unlock" is false for a camera that offers RGB24: `FORMAT_PRIORITY` (`crates/camera-v4l/src/v4l_impl.rs:756`) takes RGB24 first, at any size, and `for_frame_content` (`crates/vision/src/ir_liveness.rs:161`) does not look at its content. "The default stream (640 x 480) is not concerned" is false for the same camera. Item (5) of the ADR ("the picture check refuses it") and `Docs/DAEMON.md` section 6.8 have the same exception. The behaviour follows an older accepted rule (#633), so this is a wrong statement of a limit, not a new weakness. Correction: say that a camera streaming RGB24 has only the first barrier, at enrolment and at unlock, and that the app has the same limit for uncompressed streams wider than 640 pixels.
2. **[SUGGESTION, exists on `main`, outside this change]** `crates/daemon/src/dispatcher.rs:2540` — the reason follows the last capture. Someone who shows a face and then removes it gets `NoFace` if the liveness check had passed, and `ScoreBelowThreshold` if it had failed. A non-root process that sends its own request can read this difference. A picture that turns grey now does the same as removing the face; it adds no new information. Worth its own issue.
3. **[SUGGESTION, known]** `crates/admin-cli/src/camera.rs:380` — the note "by-id IR token ignored (stem shared by several capture nodes)" is also printed when the card name is what is shared.
4. **[SUGGESTION, known]** `crates/camera-v4l/src/v4l_impl.rs:979` — on modules with `IR` in their shared name, each camera wake lists all cameras again; not measured against the 1000 ms PAM budget. Recorded in walkthrough 498 section 7.

## 5. Final Verdict

**VERDICT: APPROVED**
