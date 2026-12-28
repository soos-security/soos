# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `feat/gui-one-save`
- **Base (merge-base)**: `8d63ee55`
- **Reviewed-Diff-Fingerprint**: `fd96a38710064ad074593ada93b51acb4f4e053cff80e813a21bc01d36cf64dd`
- **Audited Files** (all 283 files of the patch; section 3 "Not covered" says what was not read again): `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/architect_spec_desktop_interface.md`, `AI/architect_spec_gnome_lock_designs.md`, `AI/architect_spec_phone_activity.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/499_desktop_interface.md`, `AI/walkthroughs/505_app_writes_own_settings.md`, `AI/walkthroughs/506_one_save_for_the_pc.md`, `Cargo.lock`, `Cargo.toml`, `crates/admin-cli/Cargo.toml`, `crates/admin-cli/src/args.rs`, `crates/admin-cli/src/config_write.rs`, `crates/admin-cli/src/error.rs`, `crates/admin-cli/src/lib.rs`, `crates/admin-cli/src/main.rs`, `crates/admin-cli/src/programs.rs`, `crates/admin-cli/src/settings_apply.rs`, `crates/admin-cli/src/settings_text.rs`, `crates/admin-cli/tests/it/main.rs`, `crates/admin-cli/tests/it/settings_apply_tests.rs`, `crates/admin-cli/tests/it/settings_text_tests.rs`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/settings_catalogue_tests.rs`, `crates/gui-onboarding/build.rs`, `crates/gui-onboarding/build_support/bindir.rs`, `crates/gui-onboarding/Cargo.toml`, `crates/gui-onboarding/src/camera_mode.rs`, `crates/gui-onboarding/src/camera_source.rs`, `crates/gui-onboarding/src/daemon_control.rs`, `crates/gui-onboarding/src/draft.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/hwkey_status.rs`, `crates/gui-onboarding/src/intruder_switch.rs`, `crates/gui-onboarding/src/ipc_camera.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/lock_eyes_switch.rs`, `crates/gui-onboarding/src/onboarding.rs`, `crates/gui-onboarding/src/own_settings.rs`, `crates/gui-onboarding/src/phone_link.rs`, `crates/gui-onboarding/src/phones.rs`, `crates/gui-onboarding/src/preferences.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui-onboarding/src/proximity_status.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui-onboarding/src/sonar_status.rs`, `crates/gui/build.rs`, `crates/gui/build_support/bindir.rs`, `crates/gui/Cargo.toml`, `crates/gui/fonts/Geist-Medium.ttf`, `crates/gui/fonts/Geist-Regular.ttf`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/camera_mode.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/daemon_control.rs`, `crates/gui/src/daemon_pause.rs`, `crates/gui/src/enrollment_target.rs`, `crates/gui/src/feature_control.rs`, `crates/gui/src/header.rs`, `crates/gui/src/hwkey_status.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/camera.rs`, `crates/gui/src/interface/controls.rs`, `crates/gui/src/interface/dialogs.rs`, `crates/gui/src/interface/enrollment.rs`, `crates/gui/src/interface/feed.rs`, `crates/gui/src/interface/glass.rs`, `crates/gui/src/interface/grid.rs`, `crates/gui/src/interface/head.rs`, `crates/gui/src/interface/icons.rs`, `crates/gui/src/interface/live.rs`, `crates/gui/src/interface/phone.rs`, `crates/gui/src/interface/profiles.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/interface/shell.rs`, `crates/gui/src/interface/stage.rs`, `crates/gui/src/interface/tour.rs`, `crates/gui/src/intruder_switch.rs`, `crates/gui/src/ipc_camera.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/local_time.rs`, `crates/gui/src/lock_eyes_switch.rs`, `crates/gui/src/main.rs`, `crates/gui/src/motion.rs`, `crates/gui/src/onboarding.rs`, `crates/gui/src/onboarding_view.rs`, `crates/gui/src/overlay.rs`, `crates/gui/src/privileged.rs`, `crates/gui/src/profiles_load.rs`, `crates/gui/src/proximity_status.rs`, `crates/gui/src/reveal.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`, `crates/gui/src/store_tasks.rs`, `crates/gui/src/theme.rs`, `crates/gui/src/thresholds.rs`, `crates/gui/src/widgets.rs`, `crates/gui/src/worker.rs`, `crates/gui/tests/camera_status_tests.rs`, `crates/gui/tests/common/companion.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/common/own_edit.rs`, `crates/gui/tests/common/page_bench.rs`, `crates/gui/tests/common/reading.rs`, `crates/gui/tests/common/sources.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/draft_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/hwkey_status_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/interface_enrollment_tests.rs`, `crates/gui/tests/it/interface_grid_tests.rs`, `crates/gui/tests/it/interface_live_tests.rs`, `crates/gui/tests/it/interface_opening_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/interface_stage_tests.rs`, `crates/gui/tests/it/interface_tour_tests.rs`, `crates/gui/tests/it/interface_worker_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/lock_design_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_feature_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/own_settings_tests.rs`, `crates/gui/tests/it/phone_link_tests.rs`, `crates/gui/tests/it/phones_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/remote_android_edit_tests.rs`, `crates/gui/tests/it/remote_pending_restart_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/thresholds_tests.rs`, `crates/gui/tests/phone_code.txt`, `crates/gui/tests/readme_capture/mod.rs`, `crates/gui/tests/readme_snapshots.rs`, `crates/lights/tests/settings_catalogue_tests.rs`, `crates/lock-eyes/src/lib.rs`, `crates/remote/assets/app.js`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/phone_command_tests.rs`, `crates/remote/tests/it/settings_catalogue_tests.rs`, `crates/remote/tests/it/setup_render_tests.rs`, `crates/scene/assets/head.bin`, `crates/scene/Cargo.toml`, `crates/scene/src/avatar.rs`, `crates/scene/src/bands.rs`, `crates/scene/src/glass.rs`, `crates/scene/src/horizon.rs`, `crates/scene/src/lib.rs`, `crates/scene/src/opening.rs`, `crates/scene/src/paint.rs`, `crates/scene/src/pipes.rs`, `crates/scene/tests/avatar_tests.rs`, `crates/scene/tests/bands_tests.rs`, `crates/scene/tests/common/mod.rs`, `crates/scene/tests/glass_tests.rs`, `crates/scene/tests/horizon_tests.rs`, `crates/scene/tests/opening_tests.rs`, `crates/scene/tests/pipes_tests.rs`, `crates/scene/tools/head.mjs`, `crates/settings/Cargo.toml`, `crates/settings/src/catalogue.rs`, `crates/settings/src/change.rs`, `crates/settings/src/edit.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/read.rs`, `crates/settings/src/request.rs`, `crates/settings/src/search.rs`, `crates/settings/src/sections/about.rs`, `crates/settings/src/sections/advanced.rs`, `crates/settings/src/sections/alerts.rs`, `crates/settings/src/sections/auto_lock.rs`, `crates/settings/src/sections/camera.rs`, `crates/settings/src/sections/key.rs`, `crates/settings/src/sections/lock_screen.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/src/sections/phone.rs`, `crates/settings/src/sections/protection.rs`, `crates/settings/src/sections/this_app.rs`, `crates/settings/src/sections/unlocking.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/catalogue_tests.rs`, `crates/settings/tests/it/change_tests.rs`, `crates/settings/tests/it/edit_tests.rs`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/parser_text_tests.rs`, `crates/settings/tests/it/read_tests.rs`, `crates/settings/tests/it/request_tests.rs`, `crates/settings/tests/it/search_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `crates/settings/tests/it/text_tests.rs`, `crates/settings/tests/parsers/daemon.txt`, `crates/settings/tests/parsers/lights.txt`, `crates/settings/tests/parsers/remote.txt`, `deny.toml`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-guided-enrollment.png`, `Docs/assets/screenshots/gui-live-inspection.png`, `Docs/assets/screenshots/gui-profiles.png`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/INTRUDER_CRATE.md`, `Docs/LOCK_EYES_CRATE.md`, `Docs/LOCKSCREEN_WIDGET.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/prototypes/desktop_interface_prototype.html`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SCENE_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, `LICENSES/Geist-OFL.txt`, `nix/package.nix`, `packaging/polkit/org.soos.policy`, `README.md`, `scripts/build_fonts.py`, `scripts/candid_review.sh`, `scripts/install.sh`, `scripts/setup.sh`, `tests/fixtures/setup/remote_carried_app.toml`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/candid_review_contract.rs`, `tests/invariants/src/companion_wording_contract.rs`, `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/desktop_design_contract.rs`, `tests/invariants/src/diagnostics_parity_contract.rs`, `tests/invariants/src/embedding_model_docs_contract.rs`, `tests/invariants/src/gcv_review_contract.rs`, `tests/invariants/src/gui_motion_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_contract.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/presence_defaults_contract.rs`, `tests/invariants/src/proximity_crate_contract.rs`, `tests/invariants/src/remote_tour_contract.rs`, `tests/invariants/src/scene_crate_contract.rs`, `tests/invariants/src/settings_catalogue_contract.rs`, `tests/invariants/src/settings_crate_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_deps_contract.rs`, `tests/invariants/src/sonar_switch_contract.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`, `tests/invariants/src/vision_threshold_contract.rs`

## 1. Executive Summary

The app changes the settings of root through one `pkexec soos-admin settings apply` (GitHub #920.6, step 2). The branch is
stacked, and the fingerprint covers the whole diff against `main`, in four parts:

- up to `c68c1a50` (`feat/gui-own-settings`): the earlier reviews, APPROVED, taken over and not repeated;
- `c68c1a50..7fb6415b` (2 commits): reviewed in depth in the first round of this branch, as `ae1c219b` before a rebase that left
  both commits the same; CHANGES_REQUESTED for F65 and F66;
- `19666d12` (23 files): the corrections of F65 to F75, reviewed in the second round, APPROVED;
- `8934ddb3` (7 files, about 50 lines): the corrections of F76 to F78, reviewed in this round.

F65 to F78 are corrected. The last corrections bring no new finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

`c68c1a50..8934ddb3`: 48 test functions added, none removed, one renamed by its new contract. No `#[ignore]`, `should_panic` or
`cfg(any())`. For the parts before, see the counts of the earlier reviews (`dd328ddf..5e0e8112`: 13 names gone, 46 new; before
that: 23 gone, 431 new; `e0d1dd9c`: one fixture).

| Removed or changed check | Judgment |
|---|---|
| DUI61, DUI62, DUI53, DUI116, `catalogue.txt` | follow from "change what you want, then one Save"; all listed in walkthrough 506 section 3. As strong as before or stricter |
| DUI147, helper `turn` moved out of its test and given a clock | no assertion changed |
| `test_dui161_a_text` (in `19666d12`) | the text is no longer an `Ask`, so the test asks `take_text`. Nothing at a letter, given once when the field is left, given up with Escape, never longer than the row: all kept. New: the text and the click are both there after a click on a row above, on a row below and on another section. Stricter |
| Fixtures of `remote.toml` in four suites (in `19666d12`) | files 0600 and folders 0700 in place of the umask of the shell. No assertion touched; the refusal of a file that others can write keeps its own tests |

`19666d12` adds six tests and extends four. They cover F65 to F71 and F73. Read against the old code, each new case would fail
on it; for F65 to F69 and F71 the temporary tests of the first round had shown it.

`8934ddb3` removes no assertion and adds no test function. It extends two tests: a service that comes up during the check is
restarted (F76), and a refused text stops "Save" and the close (F77). Both would fail on the code before. No weakening found.

## 3. Deep Reasoning Audit

### Logic & Architecture

| Attempt | What the code does | |
|---|---|---|
| a name, field, path, account or value outside the list; a name twice; a key without a row | the whole list is refused | PASS |
| the ultrasonic sensing on, a camera by name, the notice of the lock screen, lost mode, through the list | refused | PASS |
| the app lies about what protects less | the command works it out from its own reading | PASS |
| a stale page; `daemon.toml` changed between the reading and the rename | refused | PASS |
| the service dies with the new file; the last step fails after the restart | everything back in reverse, one more restart | PASS |
| the way back of the Wi-Fi rule while the airplane mode rule was there | only the file that was added goes; also when the installation stopped before it | PASS (F69 corrected) |
| the state cannot be read | nothing is written | PASS (F67 corrected) |
| `activating`, `reloading`, an unknown word | restarted | PASS (F67 corrected) |
| a paused service that is resumed while the new file is checked | the state is read after the check, right before the write: restarted | PASS (F76 corrected) |
| a number together with the end of its switch | the command refuses the list; the page has already taken it out of the draft. A number equal to the usual one, or written by hand, is not refused | PASS (F68 corrected) |
| a mode of the key with only a plain stick | refused, unless the new file accepts the stick | PASS (F70 corrected) |
| the stick no longer accepted while the key is required and no other key counts | refused; choosing "Never" at the same time is allowed, so nobody is held there | PASS |
| an answer taken for a success | only the exact line | PASS |
| a text typed, then Save, Discard, another row, another section, or the window closed | the text goes in the draft first, then the click is carried out | PASS (F66 corrected) |
| the window loses the focus, or Escape | the text stays, or is given up | PASS |
| a text that is refused, then "Save" or a close | the reason is shown, and neither goes on; the next click on "Save" or the next close works, so the window is never held | PASS (F77 corrected) |
| closing during a save | the waiting picture stays; no question before the PC was read again; after a success the window closes, after a failure the question comes | PASS (F73 corrected) |
| the draft shown as true | only rows of the administrator use it, each with "Not saved yet" or its warning | PASS |

`settling` always ends: it is cleared as soon as no reading runs, also when a reading could not start. Lines in `src/`: `gui`
19,439, `daemon` 19,678 (unchanged), `gui-onboarding` 8,217, `settings` 4,857, `admin-cli` 15,458: under the 20,000 of BL7.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff: PASS.
- `pkexec` runs on the worker of the features, never on the interface thread; the command waits at most 10 s for its list, and
  each program that it runs has a limit: PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect`, indexing or `panic!` in the new production code. No path from an error to a success: PASS.

### Test Integrity & Anti-Weakening

- See section 2: PASS.

### Memory, Bounds & Secrets

- The command sets the mask 022 before it makes anything, and the folder of every file that it writes is checked: a real
  folder, of root, not writable by others, made 0755. An open folder of drop-ins is refused and the list goes back: PASS (F65
  corrected). The test runs itself again under `umask 0` and looks at the folders and the files.
- `O_NOFOLLOW`, owner and mode checked, candidate 0600 with `O_EXCL`, taken away on every path that returns: PASS.
- The contact is in no argument and in no log, the new lines "Perhaps so now" included; those name each change and the UID when
  not everything is back: PASS (F71 corrected).
- The programs of root have fixed paths and an empty environment: PASS.

### Supply Chain & Automation

- No crate from outside; `soos-admin-cli` uses `soos-settings`. Both new paths are moved in `nix/package.nix`: PASS.

### English-Only Policy

- PASS. No personal data in the new parts.

### Not covered

- The code up to `c68c1a50`, reviewed and approved before. Only what the new parts touch was opened again.
- `soos-admin`, `pkexec`, `soos-enroll` and the app were not started; nothing ran as root. The real restart, polkit, the journal
  and the mask under a real `pkexec` are left to the trial of the owner.
- The full gate is the one of the author at `8934ddb3`, read from its output: format and clippy clean, 9,010 tests pass, one
  fails, `test_camera_device_path_uses_stable_by_id`, attributed to the machine (GitHub #1027). `cargo deny` is left to CI.
- In the second and third rounds nothing was built or run by the reviewer: the corrections were judged by reading, and their tests by the gate.
  That the tests pass with a umask of 002 is the word of the author.
- The deliberate breakages of the author were not repeated. The pictures of the pages were not looked at.

## 4. Detailed Findings & Action Items

No open finding of this branch, but those kept on purpose or from the earlier rounds in the table.

History of the branch:

| Finding | Severity | State at `8934ddb3` |
|---|---|---|
| F65, root makes the folder of the drop-ins with the umask of the caller | MAJOR | corrected twice over, in `run` and in `safe_folder`; tested under an open mask |
| F66, a typed contact is lost with a click elsewhere | MAJOR | corrected by `take_text`, tested in the page and in the window |
| F67, an unknown state counts as paused | MINOR | corrected, tested |
| F68, a number dropped and said to be saved | MINOR | corrected on both sides, tested |
| F69, the way back removes the airplane mode rule | MINOR | corrected, tested |
| F70, a plain stick counts as any key | MINOR | corrected, tested |
| F71, an incomplete way back leaves no trace of the changes | MINOR | corrected, tested |
| F72, T10 and a terminal | SUGGESTION | T10 now says it |
| F73, closing during a save | SUGGESTION | corrected, tested |
| F74, F75, a comment and a sentence | SUGGESTION | corrected |
| F76, the state of the service was read before the check and used after it | SUGGESTION | corrected, tested |
| F77, a refused contact was passed over by "Save" and by a close | SUGGESTION | corrected, tested |
| F78, the words for a missing key | SUGGESTION | corrected |
| F54 to F58, F61 to F64 | | corrected on this branch or before |
| F59, F60 | SUGGESTION | kept on purpose; 3 s |
| the other F65, of the report of `feat/gui-own-settings` (fixtures and a umask of 002) | SUGGESTION | corrected in `19666d12` |
| F9, F11, F20, F22, F26, F37 | SUGGESTION | kept from the earlier rounds and not examined again |

## 5. Final Verdict

**VERDICT: APPROVED**
