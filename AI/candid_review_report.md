# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `feat/gui-interface-rework`
- **Base (merge-base)**: `535ef1fc`
- **Reviewed-Diff-Fingerprint**: `5394e621cea7009b9b3e6436388260effdb0215b8ce8b9b0b8b3b7304c8df6e1`
- **Audited Files** (all 242 files of the patch; section 3 "Not covered" says what was not read again in this round): `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/architect_spec_desktop_interface.md`, `AI/architect_spec_gnome_lock_designs.md`, `AI/architect_spec_phone_activity.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/499_desktop_interface.md`, `Cargo.lock`, `Cargo.toml`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/settings_catalogue_tests.rs`, `crates/gui-onboarding/build.rs`, `crates/gui-onboarding/build_support/bindir.rs`, `crates/gui-onboarding/Cargo.toml`, `crates/gui-onboarding/src/daemon_control.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/hwkey_status.rs`, `crates/gui-onboarding/src/intruder_switch.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/lock_eyes_switch.rs`, `crates/gui-onboarding/src/onboarding.rs`, `crates/gui-onboarding/src/phone_link.rs`, `crates/gui-onboarding/src/phones.rs`, `crates/gui-onboarding/src/preferences.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui-onboarding/src/proximity_status.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui-onboarding/src/sonar_status.rs`, `crates/gui/build.rs`, `crates/gui/build_support/bindir.rs`, `crates/gui/Cargo.toml`, `crates/gui/fonts/Geist-Medium.ttf`, `crates/gui/fonts/Geist-Regular.ttf`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/daemon_control.rs`, `crates/gui/src/daemon_pause.rs`, `crates/gui/src/enrollment_target.rs`, `crates/gui/src/feature_control.rs`, `crates/gui/src/header.rs`, `crates/gui/src/hwkey_status.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/camera.rs`, `crates/gui/src/interface/controls.rs`, `crates/gui/src/interface/dialogs.rs`, `crates/gui/src/interface/enrollment.rs`, `crates/gui/src/interface/feed.rs`, `crates/gui/src/interface/glass.rs`, `crates/gui/src/interface/grid.rs`, `crates/gui/src/interface/head.rs`, `crates/gui/src/interface/icons.rs`, `crates/gui/src/interface/live.rs`, `crates/gui/src/interface/phone.rs`, `crates/gui/src/interface/profiles.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/interface/shell.rs`, `crates/gui/src/interface/stage.rs`, `crates/gui/src/interface/tour.rs`, `crates/gui/src/intruder_switch.rs`, `crates/gui/src/ipc_camera.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/local_time.rs`, `crates/gui/src/lock_eyes_switch.rs`, `crates/gui/src/main.rs`, `crates/gui/src/motion.rs`, `crates/gui/src/onboarding.rs`, `crates/gui/src/onboarding_view.rs`, `crates/gui/src/overlay.rs`, `crates/gui/src/privileged.rs`, `crates/gui/src/profiles_load.rs`, `crates/gui/src/proximity_status.rs`, `crates/gui/src/reveal.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`, `crates/gui/src/store_tasks.rs`, `crates/gui/src/theme.rs`, `crates/gui/src/thresholds.rs`, `crates/gui/src/widgets.rs`, `crates/gui/src/worker.rs`, `crates/gui/tests/camera_status_tests.rs`, `crates/gui/tests/common/companion.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/common/page_bench.rs`, `crates/gui/tests/common/reading.rs`, `crates/gui/tests/common/sources.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/hwkey_status_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/interface_enrollment_tests.rs`, `crates/gui/tests/it/interface_grid_tests.rs`, `crates/gui/tests/it/interface_live_tests.rs`, `crates/gui/tests/it/interface_opening_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/interface_stage_tests.rs`, `crates/gui/tests/it/interface_tour_tests.rs`, `crates/gui/tests/it/interface_worker_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/lock_design_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/phone_link_tests.rs`, `crates/gui/tests/it/phones_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/thresholds_tests.rs`, `crates/gui/tests/phone_code.txt`, `crates/gui/tests/readme_capture/mod.rs`, `crates/gui/tests/readme_snapshots.rs`, `crates/lights/tests/settings_catalogue_tests.rs`, `crates/remote/assets/app.js`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/phone_command_tests.rs`, `crates/remote/tests/it/settings_catalogue_tests.rs`, `crates/scene/assets/head.bin`, `crates/scene/Cargo.toml`, `crates/scene/src/avatar.rs`, `crates/scene/src/bands.rs`, `crates/scene/src/glass.rs`, `crates/scene/src/horizon.rs`, `crates/scene/src/lib.rs`, `crates/scene/src/opening.rs`, `crates/scene/src/paint.rs`, `crates/scene/src/pipes.rs`, `crates/scene/tests/avatar_tests.rs`, `crates/scene/tests/bands_tests.rs`, `crates/scene/tests/common/mod.rs`, `crates/scene/tests/glass_tests.rs`, `crates/scene/tests/horizon_tests.rs`, `crates/scene/tests/opening_tests.rs`, `crates/scene/tests/pipes_tests.rs`, `crates/scene/tools/head.mjs`, `crates/settings/Cargo.toml`, `crates/settings/src/catalogue.rs`, `crates/settings/src/change.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/read.rs`, `crates/settings/src/search.rs`, `crates/settings/src/sections/about.rs`, `crates/settings/src/sections/advanced.rs`, `crates/settings/src/sections/alerts.rs`, `crates/settings/src/sections/auto_lock.rs`, `crates/settings/src/sections/camera.rs`, `crates/settings/src/sections/key.rs`, `crates/settings/src/sections/lock_screen.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/src/sections/phone.rs`, `crates/settings/src/sections/protection.rs`, `crates/settings/src/sections/this_app.rs`, `crates/settings/src/sections/unlocking.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/catalogue_tests.rs`, `crates/settings/tests/it/change_tests.rs`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/parser_text_tests.rs`, `crates/settings/tests/it/read_tests.rs`, `crates/settings/tests/it/search_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `crates/settings/tests/it/text_tests.rs`, `crates/settings/tests/parsers/daemon.txt`, `crates/settings/tests/parsers/lights.txt`, `crates/settings/tests/parsers/remote.txt`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-guided-enrollment.png`, `Docs/assets/screenshots/gui-live-inspection.png`, `Docs/assets/screenshots/gui-profiles.png`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/INTRUDER_CRATE.md`, `Docs/LOCKSCREEN_WIDGET.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/prototypes/desktop_interface_prototype.html`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SCENE_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, `LICENSES/Geist-OFL.txt`, `nix/package.nix`, `README.md`, `scripts/build_fonts.py`, `scripts/candid_review.sh`, `scripts/install.sh`, `scripts/setup.sh`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/candid_review_contract.rs`, `tests/invariants/src/companion_wording_contract.rs`, `tests/invariants/src/desktop_design_contract.rs`, `tests/invariants/src/embedding_model_docs_contract.rs`, `tests/invariants/src/gcv_review_contract.rs`, `tests/invariants/src/gui_motion_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_contract.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/presence_defaults_contract.rs`, `tests/invariants/src/proximity_crate_contract.rs`, `tests/invariants/src/remote_tour_contract.rs`, `tests/invariants/src/scene_crate_contract.rs`, `tests/invariants/src/settings_catalogue_contract.rs`, `tests/invariants/src/settings_crate_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/sonar_switch_contract.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`, `tests/invariants/src/vision_threshold_contract.rs`

## 1. Executive Summary

Review of the new interface of the desktop app (GitHub #920) at `cbff3b12`, without the context of the author. The verdict
covers the whole diff of the branch. Earlier rounds approved it at `f4187c04`, `eba119a9`, `c76750b1` and `cfb66398`, and
asked for changes at `cee5457e`. This round covers what came after `cfb66398`:

- `cee5457e`: the list of the linked phones and of the devices that receive the alerts, with their removal; the drawn phone;
  the design of the lock screen; three rows that waited for a command (section 10 of the specification, DUI129 to DUI133,
  LKD13).
- `cbff3b12`: the corrections of F45 to F53. All nine are corrected, and no new fault was found in the code.

No way was found to take away another phone than the one that was asked for, beyond the race of some milliseconds that the
specification accepts. Nothing runs as root or on the interface thread. The one-time code keeps its rules.

**Last round, at `70908173`**: only `main` was merged in (`535ef1fc`, #1041, the GNOME lock screen, reviewed on its own). Compared
file by file: the 238 files that only this branch changed and the 5 that only `main` changed are the same as on their side; the
four that both changed (`AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_gnome_lock_designs.md`,
`Docs/LOCKSCREEN_WIDGET.md`) keep every line of both. Without this report, the lines that the branch adds to and removes from `main`
are the ones approved at `dd328ddf`. The two sides agree: the design is read at every lock, as the row of the app says, and
LKD13 (the choice in the app) and LKD14 (the update) are two rows. The rest of this report is the one of the round
before, whose verdict stands.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Against `main`: 23 test names gone and 431 new ones. One `#[test]` line and 177 lines with an assertion are removed. No
  `#[ignore]`, no `should_panic` and no `cfg(any())` is added. What is gone is the same as in the round before: `cee5457e`
  removes no test and adds 22, `cbff3b12` neither removes nor adds one.

| Contract that changed in `cee5457e` | Judgment |
|---|---|
| DUI64, words that must not show | "Lost mode" and "Sign out" leave the list because both work now. "Unlink" stays in it, and two placeholders of the catalogue join. No protection is lost |
| `settings_state_tests`, the fake programs | they accept the two lists only for a companion that runs, and the check that every run has a limit now comes first: stricter |
| PXY14, who may depend on `soos-proximity` | `soos-gui-onboarding` takes the place of `soos-gui`, which no longer depends on it. Still three crates |
| `sonar_switch_contract`, path of `sonar_status.rs` | the file moved without a change; the assertion is the same |
| DUI128, the status file | written as text instead of by the encoder: a change of the format now makes the test fail |

- In `cbff3b12` the test of DUI131 runs in both orders with the same assertions, DUI130 gains a renewed device, DUI132 the word
  "Paused", and DUI133 asks for "at most": stricter. DUI132
  now reads the edge at rest before the phone is raised, and DUI130 compares the text of two errors (F53).
- The author reports 18 deliberate breakages, all caught. This review did not repeat them.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **Removal** (`crates/gui-onboarding/src/phones.rs`):

| Attempt | What the code does | |
|---|---|---|
| the numbers changed since the list was shown | the phone is found again by its fingerprint, just before the removal | PASS |
| two entries with the same fingerprint or date | refused | PASS |
| a line that is not understood | the whole list is unknown | PASS |
| `soos-remote` says yes and removes nothing | the list, read again, says that it is still there | PASS |
| no answer, or killed after 3 s | said; when the removal did work, the list is what counts | PASS |
| a device whose registration was renewed meanwhile | refused: "The list has changed. Nothing was removed.", and the list is read again | PASS (F47 corrected) |
| the second list cannot be read | the app says that there was no answer and to look at the list | PASS (F48 corrected) |

- **The question** names the fingerprint when there are several phones, and "Unlink" of the drawn phone asks the same one:
  PASS. Its text no
  longer promises a lock from the tailnet: PASS (F45 corrected).
- **The switches of the drawn phone** go through the same function as those of Settings, questions included: PASS. A switch
  that is on and cannot work says "Paused", in the ink of a warning: PASS (F49 corrected, seen on a picture).
- **The list after a phone was linked**: one method, `follow_link`, serves `logic()` and the dialog. The list is read once,
  whichever sees the news first, and the end of a code still shows: PASS (F46 corrected).
- **The code**: it leaves with the phone, on a change of page, on Escape, on a click elsewhere and at its end. While it is on the
  phone the dialog does not show it, except in the one frame where a code that is too small goes from one to the other. The
  longer sentence and the clock fit inside the phone (seen on a picture): PASS.
- **The edge at rest** covers no word of Live, Enrollment, Profiles and the eleven sections of Settings, scrolled to their
  end, in windows of 760 x 560, 900 x 600, 1280 x 725 and 1920 x 1040 (measured in this review): PASS.
- **Lock screen design**: four words in the order of the file, a file that is refused marks no choice, never by root. What the row
  says of each locker agrees with `Docs/LOCKSCREEN_WIDGET.md` section 17: PASS.
- **Commands**: `soos-admin lost-mode arm` and `clear`, `soos-admin key list` and `key revoke`, and
  `soos-daemon --check-config` exist with these names, as does `extra_face_services` under `[auth]`. The two latch files of
  lost mode are those of the service: PASS.
- Lines in `src/`: `gui` 19,766, `gui-onboarding` 5,953, `settings` 4,393, under the 20,000 of BL7: PASS. `gui` has about 230 left.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff. Of `crates/daemon`, only a test is: PASS.
- The lists are read and changed on the worker of the settings, each run within 3 s: PASS.

### Panic Safety & Fail-Closed

- The code of this round has no `unwrap`, `expect` or indexing outside tests: PASS.
- Nothing here reaches an authentication decision. Taking an access away is done by the companion, whose code is unchanged: PASS.

### Test Integrity & Anti-Weakening

- See section 2: PASS. The old words of the edge, the old message of F48 and the old arm of F47 were put back one at a time in
  this review: one test fails each time.

### Memory, Bounds & Secrets

- The lists hold no secret: a fingerprint, a date, the host of a push service. A host with another sign than letters, digits,
  dot, hyphen and colon makes the list unknown: PASS.
- At most 16 KiB of an answer is read: PASS.
- The code stays in one place, `PhoneLink`; the drawn phone only borrows it: PASS.
- `forbid(unsafe_code)` is in `gui`, `gui-onboarding`, `scene` and `settings`: PASS.

### Supply Chain & Automation

- No crate from outside the workspace is added. `soos-proximity` moves from `soos-gui` to `soos-gui-onboarding`, which also uses
  `tempfile` in its tests: PASS.
- `.github/` and `deny.toml` are those of `main`: PASS.

### English-Only Policy

- PASS on the files read. No personal data was found.

### Not covered

- In the last round nothing was built or run, and the code of #1041 was read only where it meets this branch. The 1,824 invariants
  that pass after the merge are a statement of the author.
- Of the code of the branch that these two commits do not touch, only the parts around it were read again. For the rest this report
  relies on the earlier rounds.
- At `cee5457e` this review ran 105 tests of `soos-gui` and four probes. At `cbff3b12` it ran 78 tests that concern the change
  (all pass) and three deliberate breakages, all caught; the sources were restored. The probes of F46 and F47 were not repeated: the
  tests of the author now cover both cases. The full gate is that of the author, given before F53 was
  corrected in two test files: format and clippy clean, 8,929 tests pass, one fails, `test_camera_device_path_uses_stable_by_id`, attributed to the machine (GitHub #1027). `cargo deny` is left to CI.
- The app and `soos-remote` were not started. No real phone was unlinked, and no real lock screen was looked at.

## 4. Detailed Findings & Action Items

- Corrected by `cbff3b12`:

| Finding | Severity | Correction |
|---|---|---|
| F45, the question before unlinking | MINOR | the sentence of `app.rs` and the table of `Docs/REMOTE_COMPANION.md` say what is so |
| F46, the list after a phone was linked | MINOR | `follow_link`, tested in both orders |
| F47, a renewed device called removed | MINOR | an error, tested |
| F48, a list that cannot be read after the removal | SUGGESTION | its own sentence, tested |
| F49, a switch that is on and paused | SUGGESTION | "Paused", tested |
| F50, the edge when nothing is known | SUGGESTION | "Your phone", tested |
| F51, "at most" and Tailscale | SUGGESTION | both are said; "at most" is tested |
| F52, the walkthrough | SUGGESTION | corrected |
| F53, an assertion that was always true and two messages without a test | SUGGESTION | `phones_tests.rs` checks both |

- **[SUGGESTION]** F9, F11, F20, F22, F26, F37 — kept from the earlier rounds and not examined again.

## 5. Final Verdict

**VERDICT: APPROVED**
