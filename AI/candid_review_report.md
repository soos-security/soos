# Candid Review Report

- **Date**: 2026-12-25
- **Target Branch**: `feat/gui-interface-rework`
- **Base (merge-base)**: `309fc5b8`
- **Reviewed-Diff-Fingerprint**: `8cb3d0fefdd9a7787884d9309d6529c283e8708ea42003aba300e89caba82bf2`
- **Audited Files** (every file of the patch; section 3 "Not covered" says which were only sampled or not read): `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_desktop_interface.md`, `AI/walkthroughs/481_desktop_interface.md`, `Cargo.lock`, `Cargo.toml`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/INTRUDER_CRATE.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SCENE_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-guided-enrollment.png`, `Docs/assets/screenshots/gui-live-inspection.png`, `Docs/assets/screenshots/gui-profiles.png`, `Docs/prototypes/desktop_interface_prototype.html`, `README.md`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/settings_catalogue_tests.rs`, `crates/gui-onboarding/Cargo.toml`, `crates/gui-onboarding/build.rs`, `crates/gui-onboarding/build_support/bindir.rs`, `crates/gui-onboarding/src/daemon_control.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/intruder_switch.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/lock_eyes_switch.rs`, `crates/gui-onboarding/src/onboarding.rs`, `crates/gui-onboarding/src/preferences.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui/Cargo.toml`, `crates/gui/build.rs`, `crates/gui/build_support/bindir.rs`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/daemon_control.rs`, `crates/gui/src/daemon_pause.rs`, `crates/gui/src/enrollment_target.rs`, `crates/gui/src/feature_control.rs`, `crates/gui/src/header.rs`, `crates/gui/src/hwkey_status.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/camera.rs`, `crates/gui/src/interface/controls.rs`, `crates/gui/src/interface/dialogs.rs`, `crates/gui/src/interface/enrollment.rs`, `crates/gui/src/interface/feed.rs`, `crates/gui/src/interface/glass.rs`, `crates/gui/src/interface/grid.rs`, `crates/gui/src/interface/head.rs`, `crates/gui/src/interface/icons.rs`, `crates/gui/src/interface/live.rs`, `crates/gui/src/interface/profiles.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/interface/shell.rs`, `crates/gui/src/interface/stage.rs`, `crates/gui/src/interface/tour.rs`, `crates/gui/src/intruder_switch.rs`, `crates/gui/src/ipc_camera.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/local_time.rs`, `crates/gui/src/lock_eyes_switch.rs`, `crates/gui/src/main.rs`, `crates/gui/src/motion.rs`, `crates/gui/src/onboarding.rs`, `crates/gui/src/onboarding_view.rs`, `crates/gui/src/overlay.rs`, `crates/gui/src/privileged.rs`, `crates/gui/src/profiles_load.rs`, `crates/gui/src/proximity_status.rs`, `crates/gui/src/reveal.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`, `crates/gui/src/store_tasks.rs`, `crates/gui/src/theme.rs`, `crates/gui/src/thresholds.rs`, `crates/gui/src/widgets.rs`, `crates/gui/src/worker.rs`, `crates/gui/tests/camera_status_tests.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/common/page_bench.rs`, `crates/gui/tests/common/reading.rs`, `crates/gui/tests/common/sources.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/hwkey_status_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/interface_enrollment_tests.rs`, `crates/gui/tests/it/interface_grid_tests.rs`, `crates/gui/tests/it/interface_live_tests.rs`, `crates/gui/tests/it/interface_opening_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/interface_stage_tests.rs`, `crates/gui/tests/it/interface_tour_tests.rs`, `crates/gui/tests/it/interface_worker_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/thresholds_tests.rs`, `crates/gui/tests/readme_capture/mod.rs`, `crates/gui/tests/readme_snapshots.rs`, `crates/lights/tests/settings_catalogue_tests.rs`, `crates/remote/assets/app.js`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/settings_catalogue_tests.rs`, `crates/scene/Cargo.toml`, `crates/scene/assets/head.bin`, `crates/scene/src/avatar.rs`, `crates/scene/src/bands.rs`, `crates/scene/src/glass.rs`, `crates/scene/src/horizon.rs`, `crates/scene/src/lib.rs`, `crates/scene/src/opening.rs`, `crates/scene/src/paint.rs`, `crates/scene/src/pipes.rs`, `crates/scene/tests/avatar_tests.rs`, `crates/scene/tests/bands_tests.rs`, `crates/scene/tests/common/mod.rs`, `crates/scene/tests/glass_tests.rs`, `crates/scene/tests/horizon_tests.rs`, `crates/scene/tests/opening_tests.rs`, `crates/scene/tests/pipes_tests.rs`, `crates/scene/tools/head.mjs`, `crates/settings/Cargo.toml`, `crates/settings/src/catalogue.rs`, `crates/settings/src/change.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/read.rs`, `crates/settings/src/search.rs`, `crates/settings/src/sections/about.rs`, `crates/settings/src/sections/advanced.rs`, `crates/settings/src/sections/alerts.rs`, `crates/settings/src/sections/auto_lock.rs`, `crates/settings/src/sections/camera.rs`, `crates/settings/src/sections/key.rs`, `crates/settings/src/sections/lock_screen.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/src/sections/phone.rs`, `crates/settings/src/sections/protection.rs`, `crates/settings/src/sections/this_app.rs`, `crates/settings/src/sections/unlocking.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/catalogue_tests.rs`, `crates/settings/tests/it/change_tests.rs`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/parser_text_tests.rs`, `crates/settings/tests/it/read_tests.rs`, `crates/settings/tests/it/search_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `crates/settings/tests/it/text_tests.rs`, `crates/settings/tests/parsers/daemon.txt`, `crates/settings/tests/parsers/lights.txt`, `crates/settings/tests/parsers/remote.txt`, `nix/package.nix`, `scripts/candid_review.sh`, `scripts/install.sh`, `scripts/setup.sh`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/candid_review_contract.rs`, `tests/invariants/src/companion_wording_contract.rs`, `tests/invariants/src/desktop_design_contract.rs`, `tests/invariants/src/embedding_model_docs_contract.rs`, `tests/invariants/src/gcv_review_contract.rs`, `tests/invariants/src/gui_motion_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_contract.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/presence_defaults_contract.rs`, `tests/invariants/src/remote_tour_contract.rs`, `tests/invariants/src/scene_crate_contract.rs`, `tests/invariants/src/settings_catalogue_contract.rs`, `tests/invariants/src/settings_crate_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`, `tests/invariants/src/vision_threshold_contract.rs`

## 1. Executive Summary

Third review of the new interface of the desktop app (GitHub #920), at `8463aaa7`, without the context of the author. The
report covers the whole diff; the earlier rounds were at `1fd168b1` (changes requested: F1 to F7) and at `ccf4cad7`
(approved, with F7 and F8 left).

- F1 to F8 are gone. The last commit changes two sheets of commands, one test, and the records of the migrated contracts.
- No CRITICAL, MAJOR or MINOR finding is left. Three suggestions follow (F9 to F11).

**This verdict is about the code. It does not replace the approval by the owner of the rows "Added" in section 11 of #920,
which is still needed before the merge.** The ticket, the walkthrough and the ADR now all say so.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

2535 tests at the merge-base and 2882 now in the crates concerned; 23 test names gone, each with a replacement; about 65
tests changed, each compared side by side with its old text. No `#[ignore]`, no `should_panic`, no tolerance added to an
existing test, no weakened test. Since `ccf4cad7`: one test added, none changed, none removed.

| Rows | State |
|---|---|
| GUX3, GUX8, GUX11, GUX12, GMO7, GMO9, GMO11, GMO13, GMO21, BRV2, BRV6 (parts), OBT1, GLP2, GLP3, GLP6, PXY45, HWG3, SSW8, ITA17, ITA70, LEY5 (words), PTR-S5, CWD, PFP1, `gcv_review_tests` (times), `vision_threshold_contract` | In the list of the ticket |
| GUX4, GUX9, GUX10, GFP3, GRE6, GMO8, GMO22, BRV6 (frame counts) and `TourView`, LEY5 and review 6 of #840, ITA34, paths moved to `gui-onboarding`, `store_task_tests`, `gcv_review_tests` (two faces), RAC3, `test_app_ui_code_spawns_no_process`, LEF10, SORT-S1, the check of `candid_review.sh` | Marked "Added" in section 11: they wait for the owner. None is weaker than before |
| Five tests of the tour and of the interface thread | No line of their own in section 11, see F10. None is weaker |

## 3. Deep Reasoning Audit

### Logic & Architecture

- Score after another page, after another comparison, with two passes in one frame, after a hidden window: no frame shows
  the number of before: PASS.
- Settings, all sections, three states of the kill switch and of `remote.toml`: the only amber words that arrive with the
  page are the notes of closed rows, which `Docs/UI_MOTION.md` 13.1 exempts: PASS.
- One prompt at a time, "Try again", delete, replace, save, resume that fails while the question before closing is open:
  PASS.
- Something to copy: the app writes to the clipboard in three places. The sheets of commands (every step read, F8 gone);
  the card of the camera, one command; the address of the documentation. The lines that the code itself adds to a sheet
  hold only the command, the line of the file is in the sentence. The phone page copies nothing: PASS.
- `gui-onboarding` against the files of the merge-base: the guards of the writes and of the privileged commands are still
  there: PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff. No process nor file read was found on the interface thread: PASS.

### Panic Safety & Fail-Closed

- Drawing crate: strange numbers, zero sizes, a cut or damaged `head.bin`: bounded values or a refusal, no panic: PASS.
- An unknown or stopped service never looks active: PASS. No finding reaches an authentication decision.

### Test Integrity & Anti-Weakening

- `test_dui110_no_step_mixes_a_file_and_commands` reads the steps of every row and of every need. With each of the two old
  sheets put back in a copy, it fails and names the row: PASS. Its limit is F9.
- The 53 tests of `soos-settings` were run here at `8463aaa7` and pass; the 22 tests DUI14, DUI37, DUI87 and DUI116 of
  `soos-gui` were run at `ccf4cad7`, and `crates/gui` has not changed since.

### Memory, Bounds & Secrets

- No biometric value, credential or frame found in a log, an argument, a file or the clipboard: PASS.
- The drawing functions called per frame allocate nothing after the first frame (tested): PASS.

### Supply Chain & Automation

- `crates/scene/tools/head.mjs` gives `head.bin` byte for byte; it reads nothing and writes one file: PASS.
- `scripts/candid_review.sh` reads the programs of `src/bin` too: PASS.

### English-Only Policy

- PASS on the files read.

### Not covered

- `crates/settings/tests/catalogue.txt` was read. Of `crates/settings/tests/parsers/`, `lights.txt` was read; of `daemon.txt`
  and `remote.txt` the list of the cases with their expected answers, and only the first texts of `daemon.txt`. The tests that
  give them to the real parsers were read, not run here.
- Not examined: the prototype and the pictures of the README. Documents sampled.
- Nothing was run with a real camera, a real administrator prompt or a real service.
- The full gate was not run here, and the performance figures of the walkthrough were not measured again.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** F9 `crates/settings/tests/it/catalogue_tests.rs:244` — the new test knows a command by five beginnings
  (`sudo `, `systemctl `, `soos-`, `tailscale `, `./scripts/`). Any other line counts as a line of a file.
  - Checked in a copy: a step with `[Service]`, `Environment=...`, `mkdir -p ~/.config` and `loginctl lock-session` passes. No
    step of today is wrong: all were read.
  - The steps of a row are also in `catalogue.txt`, where a reader sees them; the steps of a need are not.
  - Correction, if wanted: name the six steps that are for a file, and ask that every line of the others begins with a known
    program. A new program then fails the test instead of passing.
- **[SUGGESTION]** F10 `AI/walkthroughs/481_desktop_interface.md:103` — five changed tests have no line of their own in
  section 11, while the walkthrough says that every row without a mark was approved with it.
  - `test_obt_closed_tour_renders_nothing`, `test_obt_escape_closes_only_when_idle` (fields of the new `TourView`),
    `test_obt_view_code_performs_no_io` (path), `test_obt_app_ui_code_still_spawns_no_process` and
    `test_obt_every_task_submission_goes_through_submit_task` (they also read every page now). Section 11 names only one test
    of `onboarding_view_tests.rs`, and the "Added" row of `TourView` names only `reveal_tests.rs`.
  - Correction: name them in the "Added" rows of `TourView` and of the process rule, so that the owner approves a whole list.
    The tests need no change.
- **[SUGGESTION]** F11 `crates/settings/src/sections/needs.rs:230` — the step for a lock screen that is not watched says to add
  `lock_screen_programs` to `remote.toml` and stops there. `soos-remote` reads its file when it starts, and
  `Docs/REMOTE_COMPANION.md` asks for a restart as the next step.
  - Nobody can see it today: no code sets `Fact::LockScreenWatched`, so the sheet never opens.
  - Correction: add the restart to the sentence before that fact is read.

State of the findings of the earlier rounds:

- F1 (was MAJOR) gone: `Score::follow` (`crates/gui/src/interface/live.rs:222`) starts again when Live was not drawn in the
  frame before and when the comparison changes.
- F2 (was MINOR) gone: `crates/gui/src/daemon_pause.rs` keeps the error in the phase `Asking` too.
- F3 (was MAJOR) gone: page, section, search and tour draw a group that warns whole and at its place.
- F4, F5, F6 (were suggestions) gone.
- F7 (was MINOR) gone: every "Added" row of section 11 has its mark in the walkthrough, and the ticket, the walkthrough and
  item (10) of the ADR say that these rows wait for the owner.
- F8 (was MINOR) gone: the lines for `geoclue.conf` are alone in their step, with the command to run in the sentence; the
  lines of the drop-in of the lights and the two commands are two steps, in the right order.

## 5. Final Verdict

**VERDICT: APPROVED**
