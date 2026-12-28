# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `feat/gui-own-settings`
- **Base (merge-base)**: `8d63ee55`
- **Reviewed-Diff-Fingerprint**: `5658fe7039d89d9b22b4cd41238f4fe47a8cbfa2b7f8bc858faeee9ff6cc3443`
- **Audited Files** (all 265 files of the patch; section 3 "Not covered" says what was not read again in this round): `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/architect_spec_desktop_interface.md`, `AI/architect_spec_gnome_lock_designs.md`, `AI/architect_spec_phone_activity.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/499_desktop_interface.md`, `AI/walkthroughs/505_app_writes_own_settings.md`, `Cargo.lock`, `Cargo.toml`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/settings_catalogue_tests.rs`, `crates/gui-onboarding/build.rs`, `crates/gui-onboarding/build_support/bindir.rs`, `crates/gui-onboarding/Cargo.toml`, `crates/gui-onboarding/src/camera_mode.rs`, `crates/gui-onboarding/src/camera_source.rs`, `crates/gui-onboarding/src/daemon_control.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/hwkey_status.rs`, `crates/gui-onboarding/src/intruder_switch.rs`, `crates/gui-onboarding/src/ipc_camera.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/lock_eyes_switch.rs`, `crates/gui-onboarding/src/onboarding.rs`, `crates/gui-onboarding/src/own_settings.rs`, `crates/gui-onboarding/src/phone_link.rs`, `crates/gui-onboarding/src/phones.rs`, `crates/gui-onboarding/src/preferences.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui-onboarding/src/proximity_status.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui-onboarding/src/sonar_status.rs`, `crates/gui/build.rs`, `crates/gui/build_support/bindir.rs`, `crates/gui/Cargo.toml`, `crates/gui/fonts/Geist-Medium.ttf`, `crates/gui/fonts/Geist-Regular.ttf`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/camera_mode.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/daemon_control.rs`, `crates/gui/src/daemon_pause.rs`, `crates/gui/src/enrollment_target.rs`, `crates/gui/src/feature_control.rs`, `crates/gui/src/header.rs`, `crates/gui/src/hwkey_status.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/camera.rs`, `crates/gui/src/interface/controls.rs`, `crates/gui/src/interface/dialogs.rs`, `crates/gui/src/interface/enrollment.rs`, `crates/gui/src/interface/feed.rs`, `crates/gui/src/interface/glass.rs`, `crates/gui/src/interface/grid.rs`, `crates/gui/src/interface/head.rs`, `crates/gui/src/interface/icons.rs`, `crates/gui/src/interface/live.rs`, `crates/gui/src/interface/phone.rs`, `crates/gui/src/interface/profiles.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/interface/shell.rs`, `crates/gui/src/interface/stage.rs`, `crates/gui/src/interface/tour.rs`, `crates/gui/src/intruder_switch.rs`, `crates/gui/src/ipc_camera.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/local_time.rs`, `crates/gui/src/lock_eyes_switch.rs`, `crates/gui/src/main.rs`, `crates/gui/src/motion.rs`, `crates/gui/src/onboarding.rs`, `crates/gui/src/onboarding_view.rs`, `crates/gui/src/overlay.rs`, `crates/gui/src/privileged.rs`, `crates/gui/src/profiles_load.rs`, `crates/gui/src/proximity_status.rs`, `crates/gui/src/reveal.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`, `crates/gui/src/store_tasks.rs`, `crates/gui/src/theme.rs`, `crates/gui/src/thresholds.rs`, `crates/gui/src/widgets.rs`, `crates/gui/src/worker.rs`, `crates/gui/tests/camera_status_tests.rs`, `crates/gui/tests/common/companion.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/common/own_edit.rs`, `crates/gui/tests/common/page_bench.rs`, `crates/gui/tests/common/reading.rs`, `crates/gui/tests/common/sources.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/hwkey_status_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/interface_enrollment_tests.rs`, `crates/gui/tests/it/interface_grid_tests.rs`, `crates/gui/tests/it/interface_live_tests.rs`, `crates/gui/tests/it/interface_opening_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/interface_stage_tests.rs`, `crates/gui/tests/it/interface_tour_tests.rs`, `crates/gui/tests/it/interface_worker_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/lock_design_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_feature_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/own_settings_tests.rs`, `crates/gui/tests/it/phone_link_tests.rs`, `crates/gui/tests/it/phones_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/remote_android_edit_tests.rs`, `crates/gui/tests/it/remote_pending_restart_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/thresholds_tests.rs`, `crates/gui/tests/phone_code.txt`, `crates/gui/tests/readme_capture/mod.rs`, `crates/gui/tests/readme_snapshots.rs`, `crates/lights/tests/settings_catalogue_tests.rs`, `crates/lock-eyes/src/lib.rs`, `crates/remote/assets/app.js`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/phone_command_tests.rs`, `crates/remote/tests/it/settings_catalogue_tests.rs`, `crates/remote/tests/it/setup_render_tests.rs`, `crates/scene/assets/head.bin`, `crates/scene/Cargo.toml`, `crates/scene/src/avatar.rs`, `crates/scene/src/bands.rs`, `crates/scene/src/glass.rs`, `crates/scene/src/horizon.rs`, `crates/scene/src/lib.rs`, `crates/scene/src/opening.rs`, `crates/scene/src/paint.rs`, `crates/scene/src/pipes.rs`, `crates/scene/tests/avatar_tests.rs`, `crates/scene/tests/bands_tests.rs`, `crates/scene/tests/common/mod.rs`, `crates/scene/tests/glass_tests.rs`, `crates/scene/tests/horizon_tests.rs`, `crates/scene/tests/opening_tests.rs`, `crates/scene/tests/pipes_tests.rs`, `crates/scene/tools/head.mjs`, `crates/settings/Cargo.toml`, `crates/settings/src/catalogue.rs`, `crates/settings/src/change.rs`, `crates/settings/src/edit.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/read.rs`, `crates/settings/src/search.rs`, `crates/settings/src/sections/about.rs`, `crates/settings/src/sections/advanced.rs`, `crates/settings/src/sections/alerts.rs`, `crates/settings/src/sections/auto_lock.rs`, `crates/settings/src/sections/camera.rs`, `crates/settings/src/sections/key.rs`, `crates/settings/src/sections/lock_screen.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/src/sections/phone.rs`, `crates/settings/src/sections/protection.rs`, `crates/settings/src/sections/this_app.rs`, `crates/settings/src/sections/unlocking.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/catalogue_tests.rs`, `crates/settings/tests/it/change_tests.rs`, `crates/settings/tests/it/edit_tests.rs`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/parser_text_tests.rs`, `crates/settings/tests/it/read_tests.rs`, `crates/settings/tests/it/search_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `crates/settings/tests/it/text_tests.rs`, `crates/settings/tests/parsers/daemon.txt`, `crates/settings/tests/parsers/lights.txt`, `crates/settings/tests/parsers/remote.txt`, `deny.toml`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-guided-enrollment.png`, `Docs/assets/screenshots/gui-live-inspection.png`, `Docs/assets/screenshots/gui-profiles.png`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/INTRUDER_CRATE.md`, `Docs/LOCK_EYES_CRATE.md`, `Docs/LOCKSCREEN_WIDGET.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/prototypes/desktop_interface_prototype.html`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SCENE_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, `LICENSES/Geist-OFL.txt`, `nix/package.nix`, `README.md`, `scripts/build_fonts.py`, `scripts/candid_review.sh`, `scripts/install.sh`, `scripts/setup.sh`, `tests/fixtures/setup/remote_carried_app.toml`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/candid_review_contract.rs`, `tests/invariants/src/companion_wording_contract.rs`, `tests/invariants/src/crate_split_contract.rs`, `tests/invariants/src/desktop_design_contract.rs`, `tests/invariants/src/diagnostics_parity_contract.rs`, `tests/invariants/src/embedding_model_docs_contract.rs`, `tests/invariants/src/gcv_review_contract.rs`, `tests/invariants/src/gui_motion_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_contract.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/presence_defaults_contract.rs`, `tests/invariants/src/proximity_crate_contract.rs`, `tests/invariants/src/remote_tour_contract.rs`, `tests/invariants/src/scene_crate_contract.rs`, `tests/invariants/src/settings_catalogue_contract.rs`, `tests/invariants/src/settings_crate_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/setup_deps_contract.rs`, `tests/invariants/src/sonar_switch_contract.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`, `tests/invariants/src/vision_threshold_contract.rs`

## 1. Executive Summary

The app now writes `remote.toml` and `lights.toml` itself (GitHub #920.6, step 1). The verdict covers the whole diff against
`main`, in four parts:

- up to `dd328ddf`: the earlier review of `feat/gui-interface-rework`, APPROVED, taken over and not repeated;
- `dd328ddf..ddee8a56`: reviewed in depth in the first round of this branch, CHANGES_REQUESTED for F54 and F55;
- `ddee8a56..5e0e8112` (15 files): the corrections, reviewed in the second round, APPROVED;
- `e0d1dd9c` (one test file, no production code): reviewed in this round. `a3abd333` before it holds only this report.

F54 to F58, F61 and F62 are corrected. F60 is corrected in the code, and two texts still give the old number (F63). F59 stays by
decision: it is rule O6, and the message says that everything was put back. No new fault was found in the code.

The writer is sound: nothing was found that writes as root, through a link or in the folder of someone else, that loses a
change of another program beyond the accepted microseconds, or that repeats a value of a file.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- `dd328ddf..5e0e8112`: 13 test names gone, 46 new ones, 73 lines with an assertion or a `panic!` removed. No `#[ignore]`,
  no `should_panic`, no `cfg(any())` added. For the part before, see the counts of the earlier review: 23 names gone, 431
  new ones.

| Contract that changed | Judgment |
|---|---|
| OBT editor cases, GAK2, GAK3, GAK5 | same assertions on the new editor. `allow_unlock=true` keeps its missing spaces: stricter |
| GAK4, another table refused | now left byte for byte; `check-config` decides. The test asserts the whole text |
| `test_obt_keys_to_clear_cascade_dependent_keys` | now asks `Known::follows`, the production rule. Not weakened |
| `test_obt_turn_on_commands_name_their_prerequisites` | the command is gone; the test reads the needs of the row. Its new name no longer says that all of them close it |
| the two "off" command tests, GAK6, GRR7, GRR9 | follow from the owner decision (no command left). Root and an unreadable file are covered by DUI62 and DUI143 |
| `test_dui62_the_file_is_not_written_while_the_position_over_the_internet_is_on` | both keys go off in one write. The refusal of a file with only one of them rests on `check-config`, tested with a stand-in in the app and with the real program in `soos-remote` |
| CWD2, CWD3, DUI59, SPL13, DGP2 and the reader rule | follow from the new switches, the new dependencies and the moved files |
| Fixtures: account 1000 becomes the account that runs the tests | needed, the writer checks the owner |

- `e0d1dd9c`: `test_obt_probe_reads_flags_rule_unit_and_config_without_writing` writes the account of its fixture in
  `allowed_uids` in place of 1000, which the fixture no longer uses. All its assertions are the same, and the camera view is still
  expected to be allowed: as strong as before. That another account is refused stays asserted, with fixed numbers, by the test of
  `parse_daemon_keys` (1000 and 1001).
- `ddee8a56..5e0e8112` removes no assertion. It adds three tests, extends two, and renames one. Read against the
  old code, each of the four tests of F54 to F57 would fail on it; this was not run.

## 3. Deep Reasoning Audit

### Logic & Architecture

| Attempt | What the code does | |
|---|---|---|
| the file changed since the page read it, or while it is checked | refused, nothing written | PASS |
| two windows | one lock, then the value shown | PASS |
| the companion stops after a change that opens something | the previous text is put back, unless another program wrote since | PASS |
| it stops after a change that only closes | the new file stays | PASS |
| it stops after a write that closes one thing and opens another | the old file is put back whole; specified and said | F59, kept |
| the companion did not run | it is not started | PASS |
| an older `soos-remote` | nothing written, "Update soos" | PASS |
| the edit | parsed again, only the asked keys moved; inline and dotted tables, quoted keys, `[android]` | PASS |
| a line with 90 or 40 written by hand | nothing is asked by itself; a click and the arrow keys still move it, onto its range | PASS (F54 corrected) |
| "Make it ring" off with `intruder_alarm = true` | asks, and names the alarm; without that key it asks nothing | PASS (F55 corrected) |
| "Show wrong passwords" off | the question names the notifications and the alarm | PASS (F55 corrected) |
| a question asked too often because of F55 | "Notify my phone", "See the camera" and "Reach this PC from anywhere" still go off without one | PASS |
| a list put back to its old value while the new one is written | asks | PASS (F56 corrected) |
| a change asked during a write that then fails | the value to compare with goes back to the one of the file. What went off with the failed write is not asked again; the companion then refuses the file and nothing is written | PASS |
| a second click on close at the moment the write ends | the question about the paused service is asked | PASS (F57 corrected) |
| closing while a change is on its way | waits, at most 15 s; stays open after a failure; the loop of F54 is gone | PASS |
| the public address: "Set up", then "Turn on" | the text of the question is on the sheet of commands | PASS |
| the tour and the drawn phone | same function as Settings, closed while a change is on its way | PASS |

- 3 s between two writes and at least 2 s for a way back that works make at most 5 starts in 10 s (calculated): PASS.
- Lines in `src/`: `gui` 18,796, `gui-onboarding` 7,743, `settings` 4,513, `remote` 18,275, under the 20,000 of BL7: PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff: PASS.
- Every program that the writer runs has a limit, and it runs on the worker of the features; the lock is tried for 1 s: PASS.

### Panic Safety & Fail-Closed

- No `unwrap`, `expect`, indexing or `panic!` in the new production code: PASS.
- A worker that dies gives an error, and the row shows what the file holds: PASS.
- Only the exact line `accepted` together with exit code 0 lets a file through: PASS.

### Test Integrity & Anti-Weakening

- See section 2: PASS.

- Read for what a runner with the account 1001 does not have: the other numbers 1000 in the tests of the app are data given to
  both sides of the test, not the account of the process. No test of this change writes in the real home folder; the
  program of the companion is a stand-in there. The writer needs an entry of the account in the password database, which a
  runner has. Four suites need a umask without write for the group, as the runner has: F65.

### Memory, Bounds & Secrets

- The file is read up to 16 KiB on a descriptor whose owner, mode and type are checked; the candidate is 0600, created with
  `O_EXCL`, renamed in the same folder, removed on every error: PASS.
- `check-config` returns before any store or socket. Its reason goes to its standard error, which the app closes: PASS.
- The messages are fixed sentences, and the reason for a file that cannot be opened is now the right one: PASS (F61 corrected).
- `forbid(unsafe_code)` holds in the crates touched: PASS.

### Supply Chain & Automation

- `toml_edit` 0.22.27 was already in the lock file. No other crate from outside: PASS.
- `scripts/setup.sh`: the ten keys are carried in the exact spelling of the app, with the bounds of `soos-remote`. It adds none,
  and `locate_funnel` goes off with what it needs. Both pages now name the keys: PASS (F58 corrected).

### English-Only Policy

- PASS on the files read. No personal data was found.

### Not covered

- The code up to `dd328ddf`, except around what this change touches.
- The app, `soos-remote` and the setup were not started; no real restart, phone or Tailscale. `scripts/setup.sh` was read, its
  harness was not run by this review.
- The full gate is the one of the author at `5e0e8112`, read from its output: format and clippy clean, 8,962 tests pass, one fails,
  `test_camera_device_path_uses_stable_by_id`, attributed to the machine (GitHub #1027). `cargo deny` is left to CI.
- Nothing was built or run in the last round (`e0d1dd9c`): the commit was judged by reading, and CI is what runs it on another
  account.
- In the second round the tests of `soos-gui` that concern the change were run in a copy outside the tree: all pass. The temporary
  tests that had shown F54 to F57 were run again there, with others for the clicks and the keys of the line.
- The deliberate breakages of the author were not repeated.

## 4. Detailed Findings & Action Items

- History of this branch:

| Finding | Severity | State at `5e0e8112` |
|---|---|---|
| F54, a line whose number is outside its range asked for a change on every frame, and with a file that is refused the window could not be closed from that page | MAJOR | corrected in `slider`, tested |
| F55, "Make it ring" off turned the intruder alarm off without a question, and the app cannot turn it on again | MAJOR | corrected in `question_to` and `Weaker::Off`, tested |
| F56, a question compared with the value read, not with the one being written | MINOR | corrected by `reading_to_come`, tested |
| F57, a press on close in one exact frame passed the question about the paused service | MINOR | corrected in `finishes_first`, tested |
| F58, two pages did not name the ten keys that setup keeps | MINOR | corrected |
| F59, a write that closes and opens is put back or refused whole | SUGGESTION | kept on purpose (O6) |
| F60, 2.5 s did not give what O1 said | SUGGESTION | 3 s, and O1 reworded; see F63 |
| F61, a wrong reason for a file that is too large or cannot be opened | SUGGESTION | corrected, tested |
| F62, a sentence of the walkthrough | SUGGESTION | corrected |

- Correction of the first round: under F55 this report said that disarming the alarm by its own row asks. It does not (see F64).
  The finding stood without it: disarming is undone by a click, the lost key is not.
- **[SUGGESTION]** F63 `Docs/GUI_ONBOARDING_CRATE.md:73`, `AI/DECISIONS.md:343` item (5) — both still say 2.5 s between two writes; the
  code and rule O1 say 3 s.
- **[SUGGESTION]** F64 `AI/architect_spec_desktop_interface.md` O10 — "every change for which `Entry::lowers` is true asks first" is not
  so for "Arm the alarm": turned off, it asks nothing, as `test_dui62_questions` asserts. It was so before this branch. Name the
  exception in O10, or ask.
- F63 and F64 are said to be corrected on the next branch; they stand here as they are.
- **[SUGGESTION]** F65 `crates/gui/tests/it/feature_control_tests.rs:578`, `feature_restart_check_tests.rs:130`,
  `remote_pending_restart_tests.rs:153`, `remote_android_edit_tests.rs:381` — these fixtures create the folder or `remote.toml` with the
  umask of the shell. Since the writer refuses what the group can write, they fail with a umask of 002, the usual one of some
  desktops, and pass on a runner (022). Set 0700 and 0600 as `own_settings_tests.rs` does.
- **[SUGGESTION]** F9, F11, F20, F22, F26, F37 — kept from the earlier rounds and not examined again.

## 5. Final Verdict

**VERDICT: APPROVED**
