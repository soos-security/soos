# Candid Review Report

- **Date**: 2026-12-27
- **Target Branch**: `feat/gui-interface-rework`
- **Base (merge-base)**: `8d63ee55`
- **Reviewed-Diff-Fingerprint**: `8a1c6c02e1be786243b034dd2de9351b8673025bc46193a194d9ea404d2e6ff2`
- **Audited Files** (all 222 files of the patch; section 3 "Not covered" says what was not read again in this round): `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_desktop_interface.md`, `AI/architect_spec_phone_activity.md`, `AI/walkthroughs/499_desktop_interface.md`, `Cargo.lock`, `Cargo.toml`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/INTRUDER_CRATE.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SCENE_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-guided-enrollment.png`, `Docs/assets/screenshots/gui-live-inspection.png`, `Docs/assets/screenshots/gui-profiles.png`, `Docs/prototypes/desktop_interface_prototype.html`, `LICENSES/Geist-OFL.txt`, `README.md`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/settings_catalogue_tests.rs`, `crates/gui-onboarding/Cargo.toml`, `crates/gui-onboarding/build.rs`, `crates/gui-onboarding/build_support/bindir.rs`, `crates/gui-onboarding/src/daemon_control.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/intruder_switch.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/lock_eyes_switch.rs`, `crates/gui-onboarding/src/onboarding.rs`, `crates/gui-onboarding/src/phone_link.rs`, `crates/gui-onboarding/src/preferences.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui/Cargo.toml`, `crates/gui/fonts/Geist-Medium.ttf`, `crates/gui/fonts/Geist-Regular.ttf`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/daemon_pause.rs`, `crates/gui/src/enrollment_target.rs`, `crates/gui/src/header.rs`, `crates/gui/src/hwkey_status.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/camera.rs`, `crates/gui/src/interface/controls.rs`, `crates/gui/src/interface/dialogs.rs`, `crates/gui/src/interface/enrollment.rs`, `crates/gui/src/interface/feed.rs`, `crates/gui/src/interface/glass.rs`, `crates/gui/src/interface/grid.rs`, `crates/gui/src/interface/head.rs`, `crates/gui/src/interface/icons.rs`, `crates/gui/src/interface/live.rs`, `crates/gui/src/interface/profiles.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/interface/shell.rs`, `crates/gui/src/interface/stage.rs`, `crates/gui/src/interface/tour.rs`, `crates/gui/src/ipc_camera.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/local_time.rs`, `crates/gui/src/main.rs`, `crates/gui/src/motion.rs`, `crates/gui/src/onboarding_view.rs`, `crates/gui/src/overlay.rs`, `crates/gui/src/profiles_load.rs`, `crates/gui/src/proximity_status.rs`, `crates/gui/src/reveal.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`, `crates/gui/src/store_tasks.rs`, `crates/gui/src/theme.rs`, `crates/gui/src/thresholds.rs`, `crates/gui/src/widgets.rs`, `crates/gui/src/worker.rs`, `crates/gui/tests/camera_status_tests.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/common/page_bench.rs`, `crates/gui/tests/common/reading.rs`, `crates/gui/tests/common/sources.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/hwkey_status_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/interface_enrollment_tests.rs`, `crates/gui/tests/it/interface_grid_tests.rs`, `crates/gui/tests/it/interface_live_tests.rs`, `crates/gui/tests/it/interface_opening_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/interface_stage_tests.rs`, `crates/gui/tests/it/interface_tour_tests.rs`, `crates/gui/tests/it/interface_worker_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/phone_link_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/thresholds_tests.rs`, `crates/gui/tests/phone_code.txt`, `crates/gui/tests/readme_capture/mod.rs`, `crates/gui/tests/readme_snapshots.rs`, `crates/lights/tests/settings_catalogue_tests.rs`, `crates/remote/assets/app.js`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/phone_command_tests.rs`, `crates/remote/tests/it/settings_catalogue_tests.rs`, `crates/scene/Cargo.toml`, `crates/scene/assets/head.bin`, `crates/scene/src/avatar.rs`, `crates/scene/src/bands.rs`, `crates/scene/src/glass.rs`, `crates/scene/src/horizon.rs`, `crates/scene/src/lib.rs`, `crates/scene/src/opening.rs`, `crates/scene/src/paint.rs`, `crates/scene/src/pipes.rs`, `crates/scene/tests/avatar_tests.rs`, `crates/scene/tests/bands_tests.rs`, `crates/scene/tests/common/mod.rs`, `crates/scene/tests/glass_tests.rs`, `crates/scene/tests/horizon_tests.rs`, `crates/scene/tests/opening_tests.rs`, `crates/scene/tests/pipes_tests.rs`, `crates/scene/tools/head.mjs`, `crates/settings/Cargo.toml`, `crates/settings/src/catalogue.rs`, `crates/settings/src/change.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/read.rs`, `crates/settings/src/search.rs`, `crates/settings/src/sections/about.rs`, `crates/settings/src/sections/advanced.rs`, `crates/settings/src/sections/alerts.rs`, `crates/settings/src/sections/auto_lock.rs`, `crates/settings/src/sections/camera.rs`, `crates/settings/src/sections/key.rs`, `crates/settings/src/sections/lock_screen.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/src/sections/phone.rs`, `crates/settings/src/sections/protection.rs`, `crates/settings/src/sections/this_app.rs`, `crates/settings/src/sections/unlocking.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/catalogue_tests.rs`, `crates/settings/tests/it/change_tests.rs`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/parser_text_tests.rs`, `crates/settings/tests/it/read_tests.rs`, `crates/settings/tests/it/search_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `crates/settings/tests/it/text_tests.rs`, `crates/settings/tests/parsers/daemon.txt`, `crates/settings/tests/parsers/lights.txt`, `crates/settings/tests/parsers/remote.txt`, `nix/package.nix`, `scripts/build_fonts.py`, `scripts/candid_review.sh`, `scripts/install.sh`, `scripts/setup.sh`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/candid_review_contract.rs`, `tests/invariants/src/companion_wording_contract.rs`, `tests/invariants/src/desktop_design_contract.rs`, `tests/invariants/src/embedding_model_docs_contract.rs`, `tests/invariants/src/gcv_review_contract.rs`, `tests/invariants/src/gui_motion_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_contract.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/presence_defaults_contract.rs`, `tests/invariants/src/remote_tour_contract.rs`, `tests/invariants/src/scene_crate_contract.rs`, `tests/invariants/src/settings_catalogue_contract.rs`, `tests/invariants/src/settings_crate_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`, `tests/invariants/src/vision_threshold_contract.rs`

## 1. Executive Summary

Review of the new interface of the desktop app (GitHub #920) at `cfb66398`, without the context of the author. The verdict
covers the whole diff of the branch. Earlier rounds approved it at `f4187c04` (base `309fc5b8`), at `eba119a9` after the merge
of `main` (`8d63ee55`), and at `c76750b1` after the work on the speed budgets. This round covers what came after, read in full:

- `668443b8`: Settings, Phone, shows the one-time code that links a phone, as a symbol read from the output of
  `soos-remote phone`, and gives "Bluetooth pairing" its row. The first pass asked for changes: a code was still made for a
  dialog that had been closed (F38), and three rules had no test (F39).
- `d8045115`, the answer to F38 to F43.
- `cfb66398`, the answer to F44: one test file, no production code.

The code travels only through the output of the child and stays in memory that is wiped. No CRITICAL, MAJOR or MINOR finding
is open. Six SUGGESTIONS remain, none of which must be done now.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Against `main`: 23 test names gone and 409 new ones. One `#[test]` line and 177 lines with an assertion are removed. No
  `#[ignore]`, no `should_panic` and no `cfg(any())` is added.
- What is gone is the same as at `c76750b1`: the commits of this round remove no test. The rounds before compared each
  name that is gone with its replacement. The migrated contracts are the list of section 11 of #920, recorded in walkthrough
  499 section 3. That the owner approved them is taken from the walkthrough and cannot be checked here.
- One word left a list of this branch: "Show the code" was among what DUI64 forbids, because nothing stood behind it. It works
  now, and DUI127 checks when it is offered and when it is not. Walkthrough 499 section 9 records it.
- 20 tests are new since `c76750b1`: DUI125 to DUI128 and two of `soos-remote` (ATW6), which fail when its output, the life
  of a code or the number of passkeys is no longer what the app expects.

Tests that this review saw fail with the code broken on purpose, then pass on the restored code:

| Broken on purpose | Test that fails |
|---|---|
| the look at a closed dialog before the code is asked | `test_dui126_no_code_for_a_dialog_that_has_gone` |
| the clock of the wall in the time that is left | `test_dui126_a_pc_that_slept_does_not_keep_the_code` |
| the refusal to run the program as root | `test_dui126_the_program_of_the_account` |
| the state of the nearby phone given to the page | `test_dui128_the_state_comes_from_the_service` |
| the end of the code while the window is not drawn | `test_dui127_the_code_leaves_a_window_that_is_not_drawn` |

The author reports four more: the lock, the change of page, the light edge of the symbol and the four passkeys. The first of
these five tests was rewritten after that (`cfb66398`): the fake companion now holds its answers until the test lets them go,
with the same assertions. The author reports that it still fails without the look at the closed dialog and without the lock.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **The life of a code** (`crates/gui-onboarding/src/phone_link.rs`):

| Attempt | What the code does | |
|---|---|---|
| the dialog is closed before the code is asked | no code is made | PASS |
| two dialogs in a row on a slow PC | the codes are made one after the other, so the one on screen is the one that the companion keeps | PASS |
| the dialog is closed while the code is being made | an unseen code lives until its end; only its hash is stored. Accepted in the spec | PASS |
| no passkey was ever stored | the real output still starts with "Configuration:", so a code is asked | PASS |
| four passkeys already | no code is asked, and two commands say how to make room | PASS |
| the PC sleeps, or its clock is set back | the shorter of the two clocks counts | PASS |
| a phone is linked at the last moment | the app looks for six seconds more | PASS |
| the thread cannot start or fails | "The code could not be made" | PASS |

- **What is on screen**: the symbol goes with Close, Escape, a click outside, a change of page, a new passkey and its end, also
  while the window is not drawn. The question before closing the window comes first: PASS.
- **Sentences**: "at most" beside the time, "a new passkey was registered" and "four passkeys" say only what the app knows: PASS.
- **`feature_control.rs`**: the wait with its limit moved to a function of its own. Same limits, messages, kill and reap: PASS.
- **Speed budgets** (`c76750b1`), the merge of `main`, the colour-only rule and the wait of 5 s in `ipc_camera.rs` did not
  change since the rounds that approved them: PASS.
- DUI1 to DUI128 and the figures of `AGENTS.md` for `gui` and `gui-onboarding`: PASS.
- Lines in `src/`: `gui` 19,511, `daemon` 19,678, `remote` 18,256, all under the 20,000 of BL7: PASS. `gui` has about 490 left
  and `daemon` about 320: the next page of the app needs an extraction first.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff. Of `crates/daemon`, only a test is: PASS.
- `soos-remote` runs on a thread of its own, never on the one of the window. Each run is killed and reaped after ten seconds.
  A dialog may wait for the code of the one before, on that thread only: PASS.

### Panic Safety & Fail-Closed

- The code of this round has no `unwrap`, `expect` or indexing outside tests, and a poisoned lock is recovered: PASS.
- Anything that is not a whole symbol followed by its address is not drawn: PASS.
- Nothing here reaches an authentication decision. Who may register a passkey is still decided by the companion, whose code
  is unchanged: PASS.

### Test Integrity & Anti-Weakening

- See section 2: PASS.

### Memory, Bounds & Secrets

| Where the code could leak or stay | What was found | |
|---|---|---|
| arguments, environment, files, log | never there; the errors of the child are not read | PASS |
| texts, name of the control, clipboard, `Debug` | they say nothing of it | PASS |
| copies left by a buffer that grows | both buffers are reserved whole, by reading | PASS |
| a picture still on its way to a closed window | it is wiped when it is dropped | PASS |
| the output of the child | at most 16 KiB is read | PASS |
| what the graphics library copied | not wiped; accepted in the spec, as for every text on screen | PASS |

- **The program**: absolute path from the password database and not from `HOME`, no shell, no `PATH`, never as root: PASS.
- The drawing of a camera picture (GitHub #552) is unchanged since `c76750b1`: PASS.
- `forbid(unsafe_code)` is in `gui`, `gui-onboarding`, `scene` and `settings`: PASS.

### Supply Chain & Automation

- The commits of this round change no dependency and no script. `Cargo.lock` differs from `main` only by the three crates of
  the workspace and the dependencies that moved with them: PASS.
- `.github/` and `deny.toml` are those of `main`: PASS.

### English-Only Policy

- PASS on the files read. No personal data was found; the code and the address in `phone_code.txt` are false.

### Not covered

- Of the code of the branch that this round does not touch, only the parts around it were read again. For the rest this report
  relies on the earlier rounds.
- This review ran the tests of `soos-gui`, `soos-gui-onboarding` and the ATW6 tests of `soos-remote`: all pass. On `cfb66398`
  it ran the tests of `phone_link` again, three times.
- The full gate is that of the author, on `d8045115`: format and clippy clean, 8,907 tests passed, 7 ignored, one failed
  (`test_camera_device_path_uses_stable_by_id`), attributed to the machine (GitHub #1027); this review did not check the
  cause. For `cfb66398` the author reports format and clippy of `soos-gui` clean. `cargo deny` is not in this report: CI
  runs it.
- The app and `soos-remote` were not started, no phone scanned the symbol and no PC was suspended (DUI109).

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** F37 `crates/gui/src/worker.rs` — no test covers the two calls of the worker that let go of the camera drawing,
  after a failed analysis and when the source is withdrawn. A wrong picture could still not be shown.
- **[SUGGESTION]** F20 `crates/gui/src/ipc_camera.rs` — `UnixStream::connect` has no deadline when the queue of a hung service is
  full. Known limit, with its comment; the pages stop reading the picture after 1 s.
- **[SUGGESTION]** F9, F11, F22, F26 — kept from the earlier rounds and not examined again: the commands known to a test of the
  catalogue, the restart missing from a step that nobody can see yet, the licence of Geist not installed by the packages, and
  a comment of `scripts/build_fonts.py` about a file of another branch.

F38 to F43 are corrected by `d8045115`, F44 by `cfb66398`. F35 of the round before stands for the owner: without hinting the letters are slightly
softer, and the glass takes its light ten times per second.

## 5. Final Verdict

**VERDICT: APPROVED**
