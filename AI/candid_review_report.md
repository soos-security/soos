# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/gui-interface-rework`
- **Base (merge-base)**: `309fc5b8`
- **Reviewed-Diff-Fingerprint**: `4feac8798e08cc3c2891092cb9abbafb7cf5f2067ffef86cb31e999db7f36da8`
- **Audited Files** (every file of the patch; section 3 "Not covered" says which were only sampled, not read, or not read again in this round): `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_desktop_interface.md`, `AI/walkthroughs/481_desktop_interface.md`, `Cargo.lock`, `Cargo.toml`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/INTRUDER_CRATE.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SCENE_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-guided-enrollment.png`, `Docs/assets/screenshots/gui-live-inspection.png`, `Docs/assets/screenshots/gui-profiles.png`, `Docs/prototypes/desktop_interface_prototype.html`, `README.md`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/settings_catalogue_tests.rs`, `crates/gui-onboarding/Cargo.toml`, `crates/gui-onboarding/build.rs`, `crates/gui-onboarding/build_support/bindir.rs`, `crates/gui-onboarding/src/daemon_control.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/intruder_switch.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/lock_eyes_switch.rs`, `crates/gui-onboarding/src/onboarding.rs`, `crates/gui-onboarding/src/preferences.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui/Cargo.toml`, `crates/gui/build.rs`, `crates/gui/build_support/bindir.rs`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/daemon_control.rs`, `crates/gui/src/daemon_pause.rs`, `crates/gui/src/enrollment_target.rs`, `crates/gui/src/feature_control.rs`, `crates/gui/src/header.rs`, `crates/gui/src/hwkey_status.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/camera.rs`, `crates/gui/src/interface/controls.rs`, `crates/gui/src/interface/dialogs.rs`, `crates/gui/src/interface/enrollment.rs`, `crates/gui/src/interface/feed.rs`, `crates/gui/src/interface/glass.rs`, `crates/gui/src/interface/grid.rs`, `crates/gui/src/interface/head.rs`, `crates/gui/src/interface/icons.rs`, `crates/gui/src/interface/live.rs`, `crates/gui/src/interface/profiles.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/interface/shell.rs`, `crates/gui/src/interface/stage.rs`, `crates/gui/src/interface/tour.rs`, `crates/gui/src/intruder_switch.rs`, `crates/gui/src/ipc_camera.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/local_time.rs`, `crates/gui/src/lock_eyes_switch.rs`, `crates/gui/src/main.rs`, `crates/gui/src/motion.rs`, `crates/gui/src/onboarding.rs`, `crates/gui/src/onboarding_view.rs`, `crates/gui/src/overlay.rs`, `crates/gui/src/privileged.rs`, `crates/gui/src/profiles_load.rs`, `crates/gui/src/proximity_status.rs`, `crates/gui/src/reveal.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`, `crates/gui/src/store_tasks.rs`, `crates/gui/src/theme.rs`, `crates/gui/src/thresholds.rs`, `crates/gui/src/widgets.rs`, `crates/gui/src/worker.rs`, `crates/gui/tests/camera_status_tests.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/common/page_bench.rs`, `crates/gui/tests/common/reading.rs`, `crates/gui/tests/common/sources.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/hwkey_status_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/interface_enrollment_tests.rs`, `crates/gui/tests/it/interface_grid_tests.rs`, `crates/gui/tests/it/interface_live_tests.rs`, `crates/gui/tests/it/interface_opening_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/interface_stage_tests.rs`, `crates/gui/tests/it/interface_tour_tests.rs`, `crates/gui/tests/it/interface_worker_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/thresholds_tests.rs`, `crates/gui/tests/readme_capture/mod.rs`, `crates/gui/tests/readme_snapshots.rs`, `crates/lights/tests/settings_catalogue_tests.rs`, `crates/remote/assets/app.js`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/settings_catalogue_tests.rs`, `crates/scene/Cargo.toml`, `crates/scene/assets/head.bin`, `crates/scene/src/avatar.rs`, `crates/scene/src/bands.rs`, `crates/scene/src/glass.rs`, `crates/scene/src/horizon.rs`, `crates/scene/src/lib.rs`, `crates/scene/src/opening.rs`, `crates/scene/src/paint.rs`, `crates/scene/src/pipes.rs`, `crates/scene/tests/avatar_tests.rs`, `crates/scene/tests/bands_tests.rs`, `crates/scene/tests/common/mod.rs`, `crates/scene/tests/glass_tests.rs`, `crates/scene/tests/horizon_tests.rs`, `crates/scene/tests/opening_tests.rs`, `crates/scene/tests/pipes_tests.rs`, `crates/scene/tools/head.mjs`, `crates/settings/Cargo.toml`, `crates/settings/src/catalogue.rs`, `crates/settings/src/change.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/read.rs`, `crates/settings/src/search.rs`, `crates/settings/src/sections/about.rs`, `crates/settings/src/sections/advanced.rs`, `crates/settings/src/sections/alerts.rs`, `crates/settings/src/sections/auto_lock.rs`, `crates/settings/src/sections/camera.rs`, `crates/settings/src/sections/key.rs`, `crates/settings/src/sections/lock_screen.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/src/sections/phone.rs`, `crates/settings/src/sections/protection.rs`, `crates/settings/src/sections/this_app.rs`, `crates/settings/src/sections/unlocking.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/catalogue_tests.rs`, `crates/settings/tests/it/change_tests.rs`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/parser_text_tests.rs`, `crates/settings/tests/it/read_tests.rs`, `crates/settings/tests/it/search_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `crates/settings/tests/it/text_tests.rs`, `crates/settings/tests/parsers/daemon.txt`, `crates/settings/tests/parsers/lights.txt`, `crates/settings/tests/parsers/remote.txt`, `nix/package.nix`, `scripts/candid_review.sh`, `scripts/install.sh`, `scripts/setup.sh`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/candid_review_contract.rs`, `tests/invariants/src/companion_wording_contract.rs`, `tests/invariants/src/desktop_design_contract.rs`, `tests/invariants/src/embedding_model_docs_contract.rs`, `tests/invariants/src/gcv_review_contract.rs`, `tests/invariants/src/gui_motion_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_contract.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/presence_defaults_contract.rs`, `tests/invariants/src/remote_tour_contract.rs`, `tests/invariants/src/scene_crate_contract.rs`, `tests/invariants/src/settings_catalogue_contract.rs`, `tests/invariants/src/settings_crate_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`, `tests/invariants/src/vision_threshold_contract.rs`

## 1. Executive Summary

Review of the new interface of the desktop app (GitHub #920) at `95f29253`, without the context of the author. The report
covers the whole diff of the branch. Commit `8463aaa7` was approved by the third review; two commits of code came after it,
`ba7ff281` and `95f29253`. This round read those two in full, with the code around them, and ran them. What the earlier
rounds established about the files that did not change since is kept below and marked "earlier round".

- The tabs and the columns follow a large window. No overlap, no text out of the window and no cut word was found from
  900 x 600 to 5120 x 2880.
- "Play now" is offered exactly when the opening plays, and the reason beside it is the real one.
- What the two reviews of `ba7ff281` had found is gone: the false reason, its missing test, the cut "More", the wrong
  sentences (every changed sentence was checked again; this round had no list of the four).
- No CRITICAL, MAJOR or MINOR finding. Five suggestions follow: F9 and F11 of the earlier round, and three new ones about
  sentences and figures of the documents (F12 to F14).

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Earlier round, up to `8463aaa7`: 2535 tests at the merge-base and 2882 then in the crates concerned; 23 test names gone,
each with a replacement; about 65 tests changed, each compared side by side with its old text. No `#[ignore]`, no
`should_panic`, no weakened test. The migrated contracts are the list of section 11 of #920. Its rows "Added" waited for the
owner; the walkthrough and item (10) of the ADR now record the approval of 2026-12-26, which this review takes from them and
cannot check by itself.

Since `8463aaa7`: three tests added, none removed, none ignored. Every changed assertion:

| Test | Change | Verdict |
|---|---|---|
| `test_gux3_metrics_follow_reference_and_minimum_window` | largest scale 0.62 → 1.0, still an exact value | Follows the request of the owner of 2026-12-26 that the tabs follow a large screen. Still fails for 0.62 and for a scale without that bound |
| `test_dui32_units_are_bounded_for_any_window` | range 0.40 to 0.62 → 0.40 to 1.0 | Same request. Still fails without a bound |
| `test_dui30_the_design_frame_gives_the_design_places` | the same assertions at the scales 0.5 and 1.0 | Stronger |
| `test_dui98_nothing_overlaps_or_leaves_its_tile` | two larger windows; tolerance of the broken word 2 points → 4 design pixels, which are 2 points at the design scale | Not weaker in practice, see "Test Integrity" |
| `test_dui69_every_size`, `test_dui106_every_size`, DUI31 (`WINDOWS`) | more windows | Stronger |
| `test_dui65_the_rows_of_this_app` | a warned window added | Stronger |
| `test_dui31_tabs_and_columns_follow_the_width_of_the_window`, `test_dui69_more_is_never_cut`, `test_dui73_the_opening_is_not_offered_when_it_would_end_at_once` | new | Each fails on the code it is made for |

## 3. Deep Reasoning Audit

### Logic & Architecture

- Grid, 73,140 cases (900 to 5120 by 600 to 2880 points in steps of 20, three heights of notices): no tile overlaps
  another or leaves its place, no tab goes under the notch, two tabs never touch: PASS.
- Columns and tabs end at the same place in every case, except in windows of 900 to 940 points where the notch leaves less
  room, as `Docs/UI_DESIGN.md` says: PASS.
- Settings (every section), tour, Profiles (every state) and Enrollment (every state) at 26 sizes, among them 125 % and
  150 % desktop scaling, 3440 x 1400, 5120 x 1440 and 5120 x 2880: PASS.
- The whole window, four pages, with and without three notices, at the same 26 sizes: no text out of the window, no two
  texts on each other (Settings has its own test), no text cut: PASS.
- Settings, every section, 44 widths by 5 heights, with the note of the camera: no text ends with an ellipsis: PASS.
- `controls::line` lets a line be a tenth of a point wider than its room. It is less than a pixel on every screen and the
  text keeps its anchor, so nothing visible leaves a tile: PASS.
- Windows up to 1587 points wide that are not low: the old and the new formulas give the same places to half a point: PASS.
- What ends the opening against what the row says: `draw` and the Settings page ask the same function, `SoosApp::warning`.
  The other ends of the start-up (key, click, natural end, 12 s) are not known in advance; reduced motion has its own
  sentence and comes first. Notice alone, camera alone, neither: button, reason and real behaviour agree: PASS.
- With both a notice and a problem of the camera the row names the notice. When it is closed the row names the camera: PASS.
- Earlier round, files unchanged since: score after another page or comparison, one prompt at a time, retry, delete,
  replace, resume that fails, what is copied, guards of `gui-onboarding`: PASS.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff. The two new commits start no process, read no file and add no thread: PASS.

### Panic Safety & Fail-Closed

- The new code has no `unwrap`, `expect` or indexing; `unwrap_or_default` only follows a test of the same value. A window of
  size zero, negative, infinite or not a number keeps a bounded scale (tested): PASS.
- Earlier round: the drawing crate with strange numbers or a damaged `head.bin`; an unknown service never looks active: PASS.
- No finding reaches an authentication decision.

### Test Integrity & Anti-Weakening

The code was broken on purpose in a copy, one change at a time. Without a change all these tests pass.

| Change of the code | Tests that fail |
|---|---|
| largest scale back to 0.62 | DUI30, DUI31 (widths), GUX3 |
| largest scale 3.0 | DUI32 (units), GUX3 |
| columns without their share of the width | DUI31 (widths) |
| list of the settings without its share | DUI31 (widths) |
| tabs back to their old width | DUI31 (widths) |
| no tenth of a point in `line` | DUI69 ("More") |
| the page does not know the warning | DUI73 |
| a problem of the camera called a notice | DUI73 |
| "Play now" stays although warned | DUI73, DUI65 |
| a problem of the camera no longer ends the start-up | DUI73, DUI74 |

- DUI98: with room for the longest word less 1, 2, 3, 4, 5, 6 and 10 design pixels, in windows wider than
  3000 points, the broken word is reported each time; with its full room the test passes. A break takes a whole letter away, which is more
  than the new tolerance: PASS.

### Memory, Bounds & Secrets

- The new sentences are two fixed texts; the cause of a failure is not copied into the row: PASS.
- Earlier round: no biometric value, credential or frame in a log, an argument, a file or the clipboard; the drawing
  functions allocate nothing after the first frame: PASS.

### Supply Chain & Automation

- Nothing changed in `Cargo.*`, `scripts/` or `.github/` since `8463aaa7`. Earlier round: `crates/scene/tools/head.mjs` gives
  `head.bin` byte for byte; `scripts/candid_review.sh` reads the programs of `src/bin` too: PASS.

### English-Only Policy

- PASS on the files read.

### Not covered

- Of the files unchanged since `8463aaa7`, only those around the two commits were opened again.
- Earlier round: of `crates/settings/tests/parsers/`, only `lights.txt` was read whole; the prototype and the pictures of the
  README were not examined; documents were sampled.
- Nothing was run on a real screen, with a real camera, a real administrator prompt or a real service. Layout was measured
  from what the interface draws, without looking at pictures.
- The full gate was not run here: only tests of `soos-gui`. The time of a frame in the walkthrough (0.70 and 0.71 ms) was not
  measured again, and there is none for a window larger than 2560 x 1536.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** F9 `crates/settings/tests/it/catalogue_tests.rs:244` — the test knows a command by five beginnings
  (`sudo `, `systemctl `, `soos-`, `tailscale `, `./scripts/`). Any other line counts as a line of a file, so a step that
  mixes a line of a file and `loginctl lock-session` passes. No step of today is wrong.
  - Correction, if wanted: name the steps that are for a file, and ask that every line of the others begins with a known
    program.
- **[SUGGESTION]** F11 `crates/settings/src/sections/needs.rs:230` — the step for a lock screen that is not watched says to add
  `lock_screen_programs` to `remote.toml` and stops there, while `soos-remote` reads its file only when it starts. Nobody can
  see it today: no code sets `Fact::LockScreenWatched`.
  - Correction: add the restart to the sentence before that fact is read.
- **[SUGGESTION]** F12 `AI/walkthroughs/481_desktop_interface.md:156` and `AI/VERIFICATION_MATRIX.md` (DUI31) — two figures do
  not hold as written.
  - "each pair of tabs took a third of its side of the bar": it was 443 of 1003 points, 44 %, with the side that DUI31
    measures (margin to notch). It is a third (35 %) only of half the window, the notch included.
  - A pair of tabs that takes at least 70 % of its side of the bar "up to 3840 x 2160": true for the twelve windows of the test,
    not for every window: 69 % at 3440 x 800, 69.7 % at 5120 x 1440 and 5120 x 2880. Nothing looks wrong there.
  - Correction: write "less than half", and "in each window of the test".
- **[SUGGESTION]** F13 `Docs/GUI_APPLICATION.md:788` — "Play now" plays the start-up again, without the new exception.
  `Docs/UI_MOTION.md` 13.3 and DUI73 have it.
  - Correction: add "unless a notice or a problem of the camera would end it at once".
- **[SUGGESTION]** F14 `AGENTS.md:167` and `AI/walkthroughs/481_desktop_interface.md:145` — the size of `crates/gui/src` is given
  as about 18,110 and as 18,624 lines; it is 18,688 (42,280 with the tests). The limit of 20,000 is still far enough.
  - Correction: refresh both figures.

State of the findings of the earlier rounds:

- F1 to F8 gone (earlier round); the files that hold their corrections did not lose them.
- F10 gone: the five tests are now named in the rows "Added" of section 11 of #920.
- The reviews of `ba7ff281`:
  - The false reason when only the camera has a problem is gone: `SoosApp::warning` names the cause, checked in the running
    window.
  - Its test exists (`test_dui73_the_opening_is_not_offered_when_it_would_end_at_once`) and fails when the cause is wrong.
  - The cut "More" is gone at every size tried, and its test fails without the correction.
  - The wrong sentences are gone: the limit of the windows that do not change is right (1587 points, not low), item (10) of the
    ADR no longer waits for an approval, and `Docs/UI_DESIGN.md` 2 and 5 say what the grid does.

## 5. Final Verdict

**VERDICT: APPROVED**
