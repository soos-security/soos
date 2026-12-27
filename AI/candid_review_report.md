# Candid Review Report

- **Date**: 2026-12-27
- **Target Branch**: `feat/gui-interface-rework`
- **Base (merge-base)**: `8d63ee55`
- **Reviewed-Diff-Fingerprint**: `c9adfff3c78fd28215e24c6a13b90f444b3d96aac2edb9e4c42954083cc2cd4e`
- **Audited Files** (all 218 files of the patch; section 3 "Not covered" says what was not read again in this round): `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_desktop_interface.md`, `AI/architect_spec_phone_activity.md`, `AI/walkthroughs/499_desktop_interface.md`, `Cargo.lock`, `Cargo.toml`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/INTRUDER_CRATE.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SCENE_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-guided-enrollment.png`, `Docs/assets/screenshots/gui-live-inspection.png`, `Docs/assets/screenshots/gui-profiles.png`, `Docs/prototypes/desktop_interface_prototype.html`, `LICENSES/Geist-OFL.txt`, `README.md`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/settings_catalogue_tests.rs`, `crates/gui-onboarding/Cargo.toml`, `crates/gui-onboarding/build.rs`, `crates/gui-onboarding/build_support/bindir.rs`, `crates/gui-onboarding/src/daemon_control.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/intruder_switch.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/lock_eyes_switch.rs`, `crates/gui-onboarding/src/onboarding.rs`, `crates/gui-onboarding/src/preferences.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui/Cargo.toml`, `crates/gui/fonts/Geist-Medium.ttf`, `crates/gui/fonts/Geist-Regular.ttf`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/daemon_pause.rs`, `crates/gui/src/enrollment_target.rs`, `crates/gui/src/header.rs`, `crates/gui/src/hwkey_status.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/camera.rs`, `crates/gui/src/interface/controls.rs`, `crates/gui/src/interface/dialogs.rs`, `crates/gui/src/interface/enrollment.rs`, `crates/gui/src/interface/feed.rs`, `crates/gui/src/interface/glass.rs`, `crates/gui/src/interface/grid.rs`, `crates/gui/src/interface/head.rs`, `crates/gui/src/interface/icons.rs`, `crates/gui/src/interface/live.rs`, `crates/gui/src/interface/profiles.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/interface/shell.rs`, `crates/gui/src/interface/stage.rs`, `crates/gui/src/interface/tour.rs`, `crates/gui/src/ipc_camera.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/local_time.rs`, `crates/gui/src/main.rs`, `crates/gui/src/motion.rs`, `crates/gui/src/onboarding_view.rs`, `crates/gui/src/overlay.rs`, `crates/gui/src/profiles_load.rs`, `crates/gui/src/proximity_status.rs`, `crates/gui/src/reveal.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`, `crates/gui/src/store_tasks.rs`, `crates/gui/src/theme.rs`, `crates/gui/src/thresholds.rs`, `crates/gui/src/widgets.rs`, `crates/gui/src/worker.rs`, `crates/gui/tests/camera_status_tests.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/common/page_bench.rs`, `crates/gui/tests/common/reading.rs`, `crates/gui/tests/common/sources.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/hwkey_status_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/interface_enrollment_tests.rs`, `crates/gui/tests/it/interface_grid_tests.rs`, `crates/gui/tests/it/interface_live_tests.rs`, `crates/gui/tests/it/interface_opening_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/interface_stage_tests.rs`, `crates/gui/tests/it/interface_tour_tests.rs`, `crates/gui/tests/it/interface_worker_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/thresholds_tests.rs`, `crates/gui/tests/readme_capture/mod.rs`, `crates/gui/tests/readme_snapshots.rs`, `crates/lights/tests/settings_catalogue_tests.rs`, `crates/remote/assets/app.js`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/settings_catalogue_tests.rs`, `crates/scene/Cargo.toml`, `crates/scene/assets/head.bin`, `crates/scene/src/avatar.rs`, `crates/scene/src/bands.rs`, `crates/scene/src/glass.rs`, `crates/scene/src/horizon.rs`, `crates/scene/src/lib.rs`, `crates/scene/src/opening.rs`, `crates/scene/src/paint.rs`, `crates/scene/src/pipes.rs`, `crates/scene/tests/avatar_tests.rs`, `crates/scene/tests/bands_tests.rs`, `crates/scene/tests/common/mod.rs`, `crates/scene/tests/glass_tests.rs`, `crates/scene/tests/horizon_tests.rs`, `crates/scene/tests/opening_tests.rs`, `crates/scene/tests/pipes_tests.rs`, `crates/scene/tools/head.mjs`, `crates/settings/Cargo.toml`, `crates/settings/src/catalogue.rs`, `crates/settings/src/change.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/read.rs`, `crates/settings/src/search.rs`, `crates/settings/src/sections/about.rs`, `crates/settings/src/sections/advanced.rs`, `crates/settings/src/sections/alerts.rs`, `crates/settings/src/sections/auto_lock.rs`, `crates/settings/src/sections/camera.rs`, `crates/settings/src/sections/key.rs`, `crates/settings/src/sections/lock_screen.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/src/sections/phone.rs`, `crates/settings/src/sections/protection.rs`, `crates/settings/src/sections/this_app.rs`, `crates/settings/src/sections/unlocking.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/catalogue_tests.rs`, `crates/settings/tests/it/change_tests.rs`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/parser_text_tests.rs`, `crates/settings/tests/it/read_tests.rs`, `crates/settings/tests/it/search_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `crates/settings/tests/it/text_tests.rs`, `crates/settings/tests/parsers/daemon.txt`, `crates/settings/tests/parsers/lights.txt`, `crates/settings/tests/parsers/remote.txt`, `nix/package.nix`, `scripts/build_fonts.py`, `scripts/candid_review.sh`, `scripts/install.sh`, `scripts/setup.sh`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/candid_review_contract.rs`, `tests/invariants/src/companion_wording_contract.rs`, `tests/invariants/src/desktop_design_contract.rs`, `tests/invariants/src/embedding_model_docs_contract.rs`, `tests/invariants/src/gcv_review_contract.rs`, `tests/invariants/src/gui_motion_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_contract.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/presence_defaults_contract.rs`, `tests/invariants/src/remote_tour_contract.rs`, `tests/invariants/src/scene_crate_contract.rs`, `tests/invariants/src/settings_catalogue_contract.rs`, `tests/invariants/src/settings_crate_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`, `tests/invariants/src/vision_threshold_contract.rs`

## 1. Executive Summary

Review of the new interface of the desktop app (GitHub #920) at `c76750b1`, without the context of the author. The verdict
covers the whole diff of the branch. Earlier rounds approved it at `f4187c04` (base `309fc5b8`), then at `eba119a9`, after the
merge of `main` (`8d63ee55`) and the corrections that followed. This round covers what came after:

- `c76750b1`, the work on the three speed budgets that the first version missed (23 files), read in full. The first pass asked
  for changes: the walkthrough gave the program sizes the wrong way round (F29). F29 to F36 are answered in the commit.

What the window shows of the cascade is the same drawing. The picture of a face that the analysis thread now prepares is given
once and let go with its frame. No CRITICAL, MAJOR or MINOR finding is open. Six SUGGESTIONS remain, none of which must be
done now.

This review read the code. It ran no build, no test and no program; the results of the gate and the measures are those of the
author.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Against `main`: 23 test names gone and 389 new ones. One `#[test]` line and 177 lines with an assertion are removed. No
  `#[ignore]`, no `should_panic` and no `cfg(any())` is added.
- These three figures of what is gone are those of the round before: `c76750b1` removes no test and no assertion. The rounds
  before compared each name that is gone with its replacement. The migrated contracts are the list of section 11 of #920,
  recorded in walkthrough 499 section 3. That the owner approved them is taken from the walkthrough and cannot be checked here.
- `c76750b1` adds five tests. "Fails without" below comes from reading; the author reports to have broken the code for the two
  marked with a star.

| New test | Fails without |
|---|---|
| DUI122 `..only_what_a_tile_hides_is_left_out..` | the exact cut: a triangle too many or too few, another order or an old light |
| DUI123 `..a_drawing_is_of_its_frame..` | the comparison of the frame number, or the emptying of the slot |
| DUI123 `..no_drawing_is_kept_without_a_page..` * | the call that lets go of the drawing when no page shows the camera |
| DUI124 `..a_page_at_rest_paints_what_is_seen` | the cut on Live, Profiles and Settings, and the glass at every second step |
| DUI124 `..a_tile_that_fades_hides_nothing` * | the condition that only glass at full strength hides |

The helper `Window::paint` of `crates/gui/src/app/tests.rs` is split in two and returns the same values.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **What a tile hides** (`interface/stage.rs`, `interface/shell.rs`):

| Attempt | What the code does | |
|---|---|---|
| a triangle partly under a tile, or under two tiles | it stays: only what lies wholly inside one tile goes | PASS |
| round corners and soft edges | the tile is taken smaller by its corner first | PASS |
| a tile that fades or arrives | it hides nothing | PASS |
| a tile that goes away, or a resized window | the cascade is cut again in the same frame | PASS |
| the start-up | nothing is cut | PASS |

- **The glass at every second step**: the first picture, the end of the start-up and reduced motion from the start all make a
  new glass. When the light stops, the glass can be one step (about 50 ms) behind: PASS.
- **Tiles that are kept**: the key covers every value that the drawing of a tile reads, and a tile that is not asked for in a
  frame is dropped: PASS.
- **The blur**: same order of the sums and same borders as before, by reading: PASS.
- **Warnings** are still whole on their first frame: PASS.
- **Typeface**: egui takes the widths of the letters from their unhinted measures, so the layout does not move. The letters are
  slightly softer, which the ADR and the walkthrough say: PASS.
- The merge of `main`, the colour-only rule and the wait of 5 s in `ipc_camera.rs` did not change since the round at
  `eba119a9`, which compared the merge line by line with both parents: PASS.
- DUI1 to DUI124, ADR item (14), the figures of `AGENTS.md` for `gui` and `scene`, and the three SHA-256 of the pictures: PASS.
- Lines in `src/`: `gui` 19,147, `daemon` 19,678, `remote` 18,256, all under the 20,000 of BL7: PASS. `gui` has about 850 left
  and `daemon` about 320.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff. Of `crates/daemon`, only a test is: PASS.
- `main.rs` makes the drawings on a thread during start-up and waits for it once, when the window is created. The thread only
  computes. If it cannot start or fails, the drawings are made there: PASS.

### Panic Safety & Fail-Closed

- `c76750b1` adds no `unwrap`, `expect` or indexing outside tests, and a poisoned lock is recovered: PASS.
- Nothing here reaches an authentication decision. Every failure to read the configuration gives the stricter rule: PASS.

### Test Integrity & Anti-Weakening

- See section 2: PASS.

### Memory, Bounds & Secrets

- **The drawing of a camera picture** cannot be wiped, like every picture given to egui (GitHub #552). It is now made for each
  frame that is analysed, also while the window is hidden; `Docs/GUI_APPLICATION.md` section 2 says so.

| Attempt | What the code does | |
|---|---|---|
| the page is left during an analysis | the worker asks for a frame after it publishes, and that frame lets go of the drawing | PASS |
| the source is switched or withdrawn | the drawing goes with the frame | PASS |
| the analysis fails | the drawing before is let go first, so it does not outlive its frame | PASS |
| the worker is one frame ahead of the window | the number does not match: the drawing is dropped and the right frame is converted | PASS |

- The answers of the service stay bounded before the allocation, and the buffer is wiped: unchanged, PASS.
- `forbid(unsafe_code)` is in `gui`, `gui-onboarding`, `scene` and `settings`: PASS.

### Supply Chain & Automation

- `c76750b1` changes no dependency and no script. `Cargo.lock` differs from `main` only by the three crates of the workspace
  and the dependencies that moved with them: PASS.
- `.github/` and `deny.toml` are those of `main`: PASS.

### English-Only Policy

- PASS on the files read. No personal data was found.

### Not covered

- Of the code of the branch that `c76750b1` does not touch, only the parts around it were read again. For the rest this report
  relies on the earlier rounds.
- Nothing was run and nothing was broken on purpose. The author reports: format and clippy clean, 8,887 tests passed, 7
  ignored, one failed (`test_camera_device_path_uses_stable_by_id`), attributed to the machine (GitHub #1027); this review did
  not check the cause. That gate ran before the last edit of walkthrough 499; the invariants passed again on the commit.
  `cargo deny` is not in this report: CI runs it.
- Times, memory and processor figures, the comparison of 600 blurred pictures and the "eight points" of the README pictures
  could not be checked. The two program sizes were compared with the files.
- No real screen, real camera, real service or administrator prompt (DUI109).

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** F37 `crates/gui/src/worker.rs` — no test covers the two calls of the worker that let go of the drawing, after a
  failed analysis and when the source is withdrawn. Without them an unwiped picture could stay until the window is next drawn;
  a wrong picture could still not be shown.
- **[SUGGESTION]** F20 `crates/gui/src/ipc_camera.rs` — `UnixStream::connect` has no deadline when the queue of a hung service is
  full. Known limit, with its comment; the pages stop reading the picture after 1 s.
- **[SUGGESTION]** F9, F11, F22, F26 — kept from the earlier rounds and not examined again: the commands known to a test of the
  catalogue, the restart missing from a step that nobody can see yet, the licence of Geist not installed by the packages, and
  a comment of `scripts/build_fonts.py` about a file of another branch.

F29 to F34 and F36 are corrected by `c76750b1`. F35 is answered in the documents: the softer letters can be seen, and the owner
is to be told before the merge.

## 5. Final Verdict

**VERDICT: APPROVED**
