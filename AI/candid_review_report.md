# Candid Review Report

- **Date**: 2026-12-27
- **Target Branch**: `feat/gui-interface-rework`
- **Base (merge-base)**: `8d63ee55`
- **Reviewed-Diff-Fingerprint**: `122bbaa2040d6a0c83174e419f0915f8072176f6c85fef5bd2765ddf139c60c5`
- **Audited Files** (all 218 files of the patch; section 3 "Not covered" says what was not read again in this round): `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_desktop_interface.md`, `AI/architect_spec_phone_activity.md`, `AI/walkthroughs/499_desktop_interface.md`, `Cargo.lock`, `Cargo.toml`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/INTRUDER_CRATE.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SCENE_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-guided-enrollment.png`, `Docs/assets/screenshots/gui-live-inspection.png`, `Docs/assets/screenshots/gui-profiles.png`, `Docs/prototypes/desktop_interface_prototype.html`, `LICENSES/Geist-OFL.txt`, `README.md`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/settings_catalogue_tests.rs`, `crates/gui-onboarding/Cargo.toml`, `crates/gui-onboarding/build.rs`, `crates/gui-onboarding/build_support/bindir.rs`, `crates/gui-onboarding/src/daemon_control.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/intruder_switch.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/lock_eyes_switch.rs`, `crates/gui-onboarding/src/onboarding.rs`, `crates/gui-onboarding/src/preferences.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui/Cargo.toml`, `crates/gui/fonts/Geist-Medium.ttf`, `crates/gui/fonts/Geist-Regular.ttf`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/daemon_pause.rs`, `crates/gui/src/enrollment_target.rs`, `crates/gui/src/header.rs`, `crates/gui/src/hwkey_status.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/camera.rs`, `crates/gui/src/interface/controls.rs`, `crates/gui/src/interface/dialogs.rs`, `crates/gui/src/interface/enrollment.rs`, `crates/gui/src/interface/feed.rs`, `crates/gui/src/interface/glass.rs`, `crates/gui/src/interface/grid.rs`, `crates/gui/src/interface/head.rs`, `crates/gui/src/interface/icons.rs`, `crates/gui/src/interface/live.rs`, `crates/gui/src/interface/profiles.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/interface/shell.rs`, `crates/gui/src/interface/stage.rs`, `crates/gui/src/interface/tour.rs`, `crates/gui/src/ipc_camera.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/local_time.rs`, `crates/gui/src/main.rs`, `crates/gui/src/motion.rs`, `crates/gui/src/onboarding_view.rs`, `crates/gui/src/overlay.rs`, `crates/gui/src/profiles_load.rs`, `crates/gui/src/proximity_status.rs`, `crates/gui/src/reveal.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`, `crates/gui/src/store_tasks.rs`, `crates/gui/src/theme.rs`, `crates/gui/src/thresholds.rs`, `crates/gui/src/widgets.rs`, `crates/gui/src/worker.rs`, `crates/gui/tests/camera_status_tests.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/common/page_bench.rs`, `crates/gui/tests/common/reading.rs`, `crates/gui/tests/common/sources.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/hwkey_status_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/interface_enrollment_tests.rs`, `crates/gui/tests/it/interface_grid_tests.rs`, `crates/gui/tests/it/interface_live_tests.rs`, `crates/gui/tests/it/interface_opening_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/interface_stage_tests.rs`, `crates/gui/tests/it/interface_tour_tests.rs`, `crates/gui/tests/it/interface_worker_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/thresholds_tests.rs`, `crates/gui/tests/readme_capture/mod.rs`, `crates/gui/tests/readme_snapshots.rs`, `crates/lights/tests/settings_catalogue_tests.rs`, `crates/remote/assets/app.js`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/settings_catalogue_tests.rs`, `crates/scene/Cargo.toml`, `crates/scene/assets/head.bin`, `crates/scene/src/avatar.rs`, `crates/scene/src/bands.rs`, `crates/scene/src/glass.rs`, `crates/scene/src/horizon.rs`, `crates/scene/src/lib.rs`, `crates/scene/src/opening.rs`, `crates/scene/src/paint.rs`, `crates/scene/src/pipes.rs`, `crates/scene/tests/avatar_tests.rs`, `crates/scene/tests/bands_tests.rs`, `crates/scene/tests/common/mod.rs`, `crates/scene/tests/glass_tests.rs`, `crates/scene/tests/horizon_tests.rs`, `crates/scene/tests/opening_tests.rs`, `crates/scene/tests/pipes_tests.rs`, `crates/scene/tools/head.mjs`, `crates/settings/Cargo.toml`, `crates/settings/src/catalogue.rs`, `crates/settings/src/change.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/read.rs`, `crates/settings/src/search.rs`, `crates/settings/src/sections/about.rs`, `crates/settings/src/sections/advanced.rs`, `crates/settings/src/sections/alerts.rs`, `crates/settings/src/sections/auto_lock.rs`, `crates/settings/src/sections/camera.rs`, `crates/settings/src/sections/key.rs`, `crates/settings/src/sections/lock_screen.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/src/sections/phone.rs`, `crates/settings/src/sections/protection.rs`, `crates/settings/src/sections/this_app.rs`, `crates/settings/src/sections/unlocking.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/catalogue_tests.rs`, `crates/settings/tests/it/change_tests.rs`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/parser_text_tests.rs`, `crates/settings/tests/it/read_tests.rs`, `crates/settings/tests/it/search_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `crates/settings/tests/it/text_tests.rs`, `crates/settings/tests/parsers/daemon.txt`, `crates/settings/tests/parsers/lights.txt`, `crates/settings/tests/parsers/remote.txt`, `nix/package.nix`, `scripts/build_fonts.py`, `scripts/candid_review.sh`, `scripts/install.sh`, `scripts/setup.sh`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/candid_review_contract.rs`, `tests/invariants/src/companion_wording_contract.rs`, `tests/invariants/src/desktop_design_contract.rs`, `tests/invariants/src/embedding_model_docs_contract.rs`, `tests/invariants/src/gcv_review_contract.rs`, `tests/invariants/src/gui_motion_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_contract.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/presence_defaults_contract.rs`, `tests/invariants/src/remote_tour_contract.rs`, `tests/invariants/src/scene_crate_contract.rs`, `tests/invariants/src/settings_catalogue_contract.rs`, `tests/invariants/src/settings_crate_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`, `tests/invariants/src/vision_threshold_contract.rs`

## 1. Executive Summary

Review of the new interface of the desktop app (GitHub #920) at `eba119a9`, without the context of the author. The verdict
covers the whole diff of the branch. An earlier round approved the branch at `f4187c04`, on the base `309fc5b8`. This round
covers what came after:

- `0ce57a71`, the merge of `main` (`8d63ee55`): 16 conflicts, and the adaptations to the colour-only rule. The first pass
  asked for changes, because one card told the owner of a PC without a usable camera that soos "works normally".
- `ec082ff4`, the answer to the eight findings of that pass, read in full. It gave F27 and F28.
- `eba119a9`, the answer to F27 and F28 (six lines), read in full.

Nothing of either parent was lost. The colour-only rule fails closed in the app. No CRITICAL, MAJOR or MINOR finding is open.
Five SUGGESTIONS of the earlier round remain, none of which must be done now.

This review read the code. It ran no build, no test and no program; the results of the gate are those of the author.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Against `main`: 23 test names gone and 384 new ones. One `#[test]` line and 177 lines with an assertion are removed. No
  `#[ignore]`, no `should_panic` and no `cfg(any())` is added. The word `tolerance` in the patch belongs to a spring and to a
  helper that compares colours.
- The number of names gone is the one of the earlier round, which compared each with its replacement. The migrated contracts
  are the list of section 11 of #920, recorded in walkthrough 499 section 3. That the owner approved them is taken from the
  walkthrough and cannot be checked here.
- No test that `main` added since `309fc5b8` is missing. The 28 other names that left the branch with the merge were removed
  by `main` itself.

| Change since `f4187c04` | Justification |
|---|---|
| 93 rows become 92; the texts and the reading cases of `sensor_preference` go | ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven": an installed soos ignores the key |
| The case "never goes below 0.95" of DUI51 goes | The sentence left the page with the infrared rule |
| New cases for `NoColour` and `NotColour`; new words of two cards in DUI46 | The new rule, and a claim that the app could not know |
| New: DUI120 | The rule for a picture without colour comes from the file of the daemon |
| New: DUI121 | A service that never gives a picture is said to have no camera. By reading, it fails without the change and when the message comes before 3 s |

GCV3 (an empty answer before the first picture is not an error) is unchanged. The 15 contracts of `main` in
`tests/invariants` that differ, beside the list of modules, are paths of moved files, wider scans, or migrations of that list.

## 3. Deep Reasoning Audit

### Logic & Architecture

- The merge was compared line by line with both parents, for every file: only intended replacements differ. No conflict
  marker, no double row in the matrix, no double entry in the ADR register: PASS.
- `allow_monochrome` comes from the reader and the function that the daemon uses. A file that is missing, unreadable or
  malformed gives `false`: PASS.
- When the app opens the camera itself, it passes the preference of the shared resolver, and the capture supervisor enforces
  colour only. A camera chosen by hand that is not a colour one is refused, never replaced: PASS.
- A picture without colour gives no liveness, no embedding, no score and no sample, and it breaks the live streak. The mark of
  a colour enrolment is kept in the rewritten save path: PASS.
- The wait of 5 s in `ipc_camera.rs`:

| Attempt | What the code does | |
|---|---|---|
| two threads change the state | only the worker reads and writes it | PASS |
| a camera that is only slow | counted from the first empty answer; the first picture clears the message | PASS |
| the end of a connection every 30 s | the daemon ends it between two requests; the renewal keeps the count, so the message does not flicker | PASS |
| a connection that is lost | the count starts again; the error before stays for about 5 s at most if no picture comes | PASS |
| another page is opened | the count starts again when the camera page returns | PASS |

- A refused preview is never read as a frame (GitHub #1013): the refusal logic and its test are those of `main`: PASS.
- The sentence on administrator actions agrees with the allow list of GitHub #1034: PASS.
- 92 rows, 50 business crates, DUI1 to DUI121, walkthrough 499, ADR item (13) and the three SHA-256 of the pictures: PASS.
- Lines in `src/`: `gui` 18,798, `daemon` 19,678, `remote` 18,256, all under the 20,000 of BL7: PASS. `daemon` has about 320
  left.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff. Of `crates/daemon`, only a test is: PASS.
- The commits since `f4187c04` add no thread and no wait on the interface thread: PASS.

### Panic Safety & Fail-Closed

- The code added since `f4187c04` has no `unwrap`, `expect` or indexing outside tests, and a poisoned lock is recovered: PASS.
- Nothing here reaches an authentication decision. Every failure to read the configuration gives the stricter rule: PASS.

### Test Integrity & Anti-Weakening

- See section 2. No test or contract of `main` was weakened by the merge: PASS.

### Memory, Bounds & Secrets

- The answers of the service stay bounded before the allocation, and the buffer is wiped: unchanged, PASS.
- The new messages hold no pixel, score, path or name: PASS.
- `forbid(unsafe_code)` is in `gui`, `gui-onboarding`, `scene` and `settings`: PASS.

### Supply Chain & Automation

- `Cargo.lock` differs from `main` only by the three crates of the workspace and the dependencies that moved with them. zbus is
  the version of `main`: PASS.
- `.github/` and `deny.toml` are those of `main`: PASS.

### English-Only Policy

- PASS on the files read. No personal data was found.

### Not covered

- Of the code of the branch that did not change since `f4187c04`, only the parts around the merge were read again. For the
  rest this report relies on the earlier round.
- Nothing was run and nothing was broken on purpose. The author reports for `eba119a9`: format and clippy clean, 8,882 tests
  passed, 7 ignored, one failed (`test_camera_device_path_uses_stable_by_id`), which he attributes to the machine
  (GitHub #1027); this review did not check the cause. `cargo deny` was not run: CI runs it.
- No real camera, no infrared camera, no real service, no administrator prompt.
- Of the three new pictures of the README, only Live was looked at.
- The content of an RGB24 picture is not checked for colour. This is the known limit of the specification of `main`.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** F20 `crates/gui/src/ipc_camera.rs` — `UnixStream::connect` has no deadline when the queue of a hung service is
  full. Known limit, with its comment; the pages stop reading the picture after 1 s.
- **[SUGGESTION]** F9, F11, F22, F26 — kept from the earlier round and not examined again: the commands known to a test of the
  catalogue, the restart missing from a step that nobody can see yet, the licence of Geist not installed by the packages, and
  a comment of `scripts/build_fonts.py` about a file of another branch.

The eight findings of the first pass on `0ce57a71` are corrected by `ec082ff4`, F27 and F28 by `eba119a9`.

## 5. Final Verdict

**VERDICT: APPROVED**
