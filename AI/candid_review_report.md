# Candid Review Report

- **Date**: 2026-12-27
- **Target Branch**: `feat/colour-camera-only`
- **Base (merge-base)**: `8319f75b`
- **Review round**: 10 (round 4 approved the change on base `b9847b5e`; round 5, `9b076610…`, approved it after the merge of `main`, commit `e9544fe3`; round 6, `67bcf152…`, approved the answer to round 5, commit `3fb6136f`; round 7, `5f2559e0…`, approved the corrected texts, commit `c3141e1e`; round 8, `aad50db1…`, approved the owner's trial results, commit `753793f2`; round 9, `6205ddbf…`, approved their corrected wording, commit `f35cc8e6`; this round checks the second merge of `main`, commit `c9eaccb1`)
- **Reviewed-Diff-Fingerprint**: `b12a9337efc0670f659547b1e6319148e36edeb878504c7e56ff0aa1a5433758`
- **Audited Files**: `.github/workflows/ci.yml`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_colour_camera_only.md`, `AI/walkthroughs/498_colour_camera_only.md`, `Docs/BIOMETRIC_STORE_CRATE.md`, `Docs/CAMERA_V4L_CRATE.md`, `Docs/DAEMON.md`, `Docs/ENROLLMENT_CLI.md`, `Docs/GUI_APPLICATION.md`, `Docs/VISION_CRATE.md`, `README.md`, `crates/admin-cli/Cargo.toml`, `crates/admin-cli/src/args.rs`, `crates/admin-cli/src/camera.rs`, `crates/admin-cli/src/daemon_config.rs`, `crates/admin-cli/src/main.rs`, `crates/admin-cli/tests/it/camera_config_shared_reader_tests.rs`, `crates/admin-cli/tests/it/camera_config_tests.rs`, `crates/admin-cli/tests/it/colour_camera_only_tests.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/biometric-store/src/store.rs`, `crates/biometric-store/src/template.rs`, `crates/biometric-store/tests/colour_camera_flag_tests.rs`, `crates/camera-v4l/Cargo.toml`, `crates/camera-v4l/src/config.rs`, `crates/camera-v4l/src/daemon_config.rs`, `crates/camera-v4l/src/diagnostics.rs`, `crates/camera-v4l/src/error.rs`, `crates/camera-v4l/src/lib.rs`, `crates/camera-v4l/src/resolver.rs`, `crates/camera-v4l/src/sensor.rs`, `crates/camera-v4l/src/status.rs`, `crates/camera-v4l/src/v4l_impl.rs`, `crates/camera-v4l/src/v4l_impl/supervisor_tests.rs`, `crates/camera-v4l/tests/colour_camera_only_tests.rs`, `crates/camera-v4l/tests/dual_sensor_tests.rs`, `crates/camera-v4l/tests/enumeration_tests.rs`, `crates/camera-v4l/tests/resolver_tests.rs`, `crates/daemon/Cargo.toml`, `crates/daemon/src/config.rs`, `crates/daemon/src/consensus.rs`, `crates/daemon/src/intent_burst.rs`, `crates/daemon/src/main.rs`, `crates/daemon/src/pipeline.rs`, `crates/daemon/src/presence/worker.rs`, `crates/daemon/src/presence/worker/absence_lock.rs`, `crates/daemon/tests/it/camera_resolution_tests.rs`, `crates/daemon/tests/it/colour_camera_only_tests.rs`, `crates/daemon/tests/it/config_tests.rs`, `crates/daemon/tests/it/daemon_review_minor_tests.rs`, `crates/daemon/tests/it/lock_state_face_dispatcher_tests.rs`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/pipeline_integration_tests.rs`, `crates/enrollment-cli/Cargo.toml`, `crates/enrollment-cli/src/error.rs`, `crates/enrollment-cli/src/main.rs`, `crates/enrollment-cli/src/service.rs`, `crates/enrollment-cli/tests/camera_resolver_parity_tests.rs`, `crates/enrollment-cli/tests/colour_camera_only_tests.rs`, `crates/enrollment-cli/tests/daemon_config_shared_reader_tests.rs`, `crates/enrollment-cli/tests/device_resolution_hermetic_tests.rs`, `crates/enrollment-cli/tests/verify_pad_report_tests.rs`, `crates/gui/src/app.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/main.rs`, `crates/gui/tests/it/colour_camera_only_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/vision/src/error.rs`, `crates/vision/src/ir_liveness.rs`, `crates/vision/src/pipeline.rs`, `crates/vision/src/quality.rs`, `crates/vision/tests/colour_only_policy_tests.rs`, `crates/vision/tests/content_modality_tests.rs`, `crates/vision/tests/ir_pad_policy_tests.rs`, `crates/vision/tests/ir_sensor_policy_tests.rs`, `crates/vision/tests/pad_ensemble_tests.rs`, `scripts/camera_report.sh`, `tests/invariants/src/colour_camera_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

No critical, major or minor finding remains. Four older suggestions remain; none blocks the merge.

**The trial results.** Every count of the walkthrough table agrees with the raw data given by the coordinator: 100 attack pictures, 17 without a face, 83 judged, 0 passed; 20 real pictures, 2 without a face, 18 judged, 15 passed. The five findings of round 8 on the wording are resolved, and no text claims a protection that the trials did not show. The liveness check is still not calibrated, and the documents say so.

**Known limit, now stated correctly.** The content of an RGB24 picture is never checked, at enrolment or at unlock, and the daemon prefers RGB24 when a camera offers it (`FORMAT_PRIORITY`). For such a camera only the choice of the camera protects. An infrared node would have to offer RGB24 and carry no infrared sign in its names, formats or sizes; none is known, and the colour liveness model would still run. With that one exception, no path was found by which an infrared picture becomes an unlock or a presence match in an installed build. Round 5 of this report wrongly said that the daemon's own pictures are always checked; round 6 corrected it.

Scope of this round: merge commit `c9eaccb1`, which brings `8319f75b` of `main` (zbus 6.9.0 for RUSTSEC-2026-0724).

- The added and removed lines of the branch are identical before (`869a526f` to `363f6428`) and after (`8319f75b` to `c9eaccb1`), documents included. Only the base, blob ids and line positions differ.
- The merge commit equals an automatic merge except for this report, which was the only conflict and kept the branch's version.
- `main` changed `Cargo.lock`, `deny.toml`, `AI/ARCHITECTURE.md`, `Docs/SECURITY_AND_QUALITY_GUIDELINES.md` and its own copy of this report, and no source file. `Cargo.toml`, `Cargo.lock` and `deny.toml` of the branch equal those of `main`. The dependency upgrade itself belongs to `main` and was not reviewed here.

The raw trial data, the camera choice, the new enrolment, the `sudo` check, the light, the attempt to repeat the paper position and the journal times of the lock screen tries were reported to this review, not seen by it. Everything else was read in rounds 5 to 9.

| Round 8 finding | Result |
|---|---|
| 1 MINOR, three texts said that nothing was measured | Resolved in `README.md`, the ADR and PH5: not calibrated, one small session on one PC, no APCER or BPCER |
| 2 MINOR, "at least 3" real faces judged as attacks | Resolved: 3 of the 5 refusals, cause of the other two unknown, range of 4 % to 41 % given |
| 3 SUGGESTION, bounds | Resolved: about 7 % and 8 %, per picture, independence stated |
| 4 SUGGESTION, 0.252 | Resolved |
| 5 SUGGESTION, pictures dropped by `soos-enroll verify` | Resolved: 20 against none by default, as in the code. The added sentence, that the app kept the camera running during the lock screen tries, fits the code: each preview request of the app keeps the daemon's camera awake |

| Round 5 finding | Result |
|---|---|
| 1 MINOR, RGB24 pictures are not checked | Resolved: the limit is stated in the spec, the ADR, `Docs/DAEMON.md` and the walkthrough. Not extending the check is justified: contract CRR18 pins the RGB24 rule |
| 2 SUGGESTION, face-in-view mark not tested | Resolved: `test_cco11_a_face_without_colour_is_a_hit` |
| 3 SUGGESTION, size of `soos-daemon` in `AGENTS.md` | Resolved: 19,678 and 68,211 lines counted again; the text says ~19,680, ~68,210 and about 320 left |
| 4 SUGGESTION, denial reason follows the last capture | Exists on `main`; to be reported separately: finding 1 |
| 5 and 6 SUGGESTION, known | Left as is: findings 2 and 3 |

By reading only: this review ran no build, no test and no camera. It ran `scripts/candid_review.sh` (static checks, passed) and recomputed the fingerprint. Full workspace gate after this merge: in progress, left to CI. Gate results reported by the coordinator for earlier commits, before zbus 6.9.0, not verified here: after `f35cc8e6`, `soos-invariants` passed (1796); after `3fb6136f`, fmt and clippy (workspace, all features) clean, and the tests of `soos-daemon`, `soos-gui` and `soos-invariants` passed (1103, 431 and 1796 in their main binaries); before it, the full workspace run gave 8519 passed and 2 failed (LKG7, LKK9, which compare the working tree with the merge base while the first merge was not committed), and `soos-invariants` passed after that commit. `cargo deny` was not run (not installed); CI runs it. CCO19 and CCO20 are partly done: the message for an infrared `camera_device` and the inkjet and laser comparison are open.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

18 removed assertion lines, the same as in round 4. None is lost without a replacement of equal strength, and no threshold in a test changed. The branch edits no test that `main` added or changed since `b9847b5e`, except the module list `crates/daemon/tests/it/main.rs` (one added line).

- Added in round 6: `test_cco11_a_face_without_colour_is_a_hit`. The helper `consensus_marks` of `lock_state_face_dispatcher_tests` now passes its format to `consensus_marks_in`; the existing LEF4 tests keep RGB24 and their assertions.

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
- Texts against the code: CRR18, the RGB24 limit in the spec, the ADR and `Docs/DAEMON.md`, the RGB24 preview above 640 pixels, the comment in `app.rs`, constraint 1 of the walkthrough, CCO11 and the figures of `AGENTS.md` are right: PASS.
- Conflict resolution: `AI/DECISIONS.md` is `main` plus exactly one entry. `AI/VERIFICATION_MATRIX.md` is `main` plus the CCO component; the changed rows are CAM1, ASG3, ASG4, CLP2, CSR1, CSR2, CHT3 and DHX5, all for the new default or a renamed test. No row lost, no new duplicate row identifier, no conflict marker: PASS.
- Trial figures: table, score ranges, similarity (0.836 to 0.881 for 0.50), threshold 0.85, three passing pictures in a row and veto by one attack agree with the raw data and the code: PASS.
- Bounds (one-sided, 95 %, zero passes): 46 phone pictures give 6.3 %, 37 paper pictures give 7.8 %. The text says about 7 % and 8 %: PASS.
- No document searched (`README.md`, `Docs/`, ADR, matrix, spec, walkthrough) still says that the colour path was never measured: PASS. Status "Partial" for CCO19 and CCO20, and "Pending" for PH5 and PVA9, are right.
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
- Infrared node in an installed build: `enforced()` in the resolver, `plan_colour_capture` before any format or stream, and `allow_monochrome` tied to the same preference in the daemon, `soos-enroll` and the app: PASS, with the stated limit for the content of RGB24 pictures.

### Test Integrity & Anti-Weakening

- CCO9 counts the calls of the liveness model and fails if it runs; CCO11 uses a template that matches the scene: PASS.
- The tests of the cut-off (DRC1–DRC8) use pictures that the new rule accepts, since they reach the embedding with the default pipeline; they are not made empty by the new rule: PASS.
- The new CCO11 test uses a face that passes the size and landmark checks, so it reaches the colour refusal; no other result of that run would set the mark. The coordinator reports that it fails without the `NoColour` line: PASS.

### Memory, Bounds & Secrets

- One camera check in flight at most, 1 s limit; no new data in logs; no personal data in the documents of the branch: PASS.

### Supply Chain & Automation

- The branch adds no dependency; its `Cargo.lock` and `deny.toml` equal those of `main`. `infrared-lab` is named only by its own crate and by `[dev-dependencies]`; every shipping build found (`setup.sh`, `install.sh`, the package scripts, `nix/package.nix` with `doCheck = false`) uses `cargo build` without `--all-features` or `--all-targets`: PASS.
- `crates/daemon/src` is at 19,678 lines, under the limit of 20,000, and `AGENTS.md` now says so: PASS.

### English-Only Policy

- PASS.

## 4. Detailed Findings & Action Items

1. **[SUGGESTION, exists on `main`, outside this change]** `crates/daemon/src/dispatcher.rs:2540` — the reason follows the last capture. Someone who shows a face and then removes it gets `NoFace` if the liveness check had passed, and `ScoreBelowThreshold` if it had failed. A non-root process that sends its own request can read this difference. A picture that turns grey now does the same as removing the face; it adds no new information. Worth its own issue.
2. **[SUGGESTION, known]** `crates/admin-cli/src/camera.rs:380` — the note "by-id IR token ignored (stem shared by several capture nodes)" is also printed when the card name is what is shared.
3. **[SUGGESTION, known]** `crates/camera-v4l/src/v4l_impl.rs:979` — on modules with `IR` in their shared name, each camera wake lists all cameras again; not measured against the 1000 ms PAM budget. Recorded in walkthrough 498 section 7.
4. **[SUGGESTION]** `AI/walkthroughs/498_colour_camera_only.md:16` — "Two barriers, each complete on its own" is slightly too strong for the second one, given the RGB24 exception that constraint 1 of the same document states. No need to change it for this merge.

## 5. Final Verdict

**VERDICT: APPROVED**
