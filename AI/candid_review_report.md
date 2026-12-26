# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/gui-interface-rework`
- **Base (merge-base)**: `309fc5b8`
- **Reviewed-Diff-Fingerprint**: `65ee066b1e3a55d774709607b98e7c23ddd1a2f36d3bc973a60dc307e500b618`
- **Audited Files** (every file of the patch; section 3 "Not covered" says which were only sampled, not read, or not read again in this round): `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/ARCHITECTURE.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_desktop_interface.md`, `AI/walkthroughs/481_desktop_interface.md`, `Cargo.lock`, `Cargo.toml`, `Docs/BRAND_REVEAL_CRATE.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DAEMON.md`, `Docs/GUI_APPLICATION.md`, `Docs/GUI_ONBOARDING_CRATE.md`, `Docs/INTRUDER_CRATE.md`, `Docs/NIXOS.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `Docs/PROXIMITY_CRATE.md`, `Docs/README.md`, `Docs/REMOTE_COMPANION.md`, `Docs/SCENE_CRATE.md`, `Docs/SETTINGS_CRATE.md`, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md`, `Docs/assets/MANIFEST.toml`, `Docs/assets/screenshots/gui-guided-enrollment.png`, `Docs/assets/screenshots/gui-live-inspection.png`, `Docs/assets/screenshots/gui-profiles.png`, `Docs/prototypes/desktop_interface_prototype.html`, `LICENSES/Geist-OFL.txt`, `README.md`, `crates/daemon/tests/it/main.rs`, `crates/daemon/tests/it/settings_catalogue_tests.rs`, `crates/gui-onboarding/Cargo.toml`, `crates/gui-onboarding/build.rs`, `crates/gui-onboarding/build_support/bindir.rs`, `crates/gui-onboarding/src/daemon_control.rs`, `crates/gui-onboarding/src/feature_control.rs`, `crates/gui-onboarding/src/intruder_switch.rs`, `crates/gui-onboarding/src/lib.rs`, `crates/gui-onboarding/src/lock_eyes_switch.rs`, `crates/gui-onboarding/src/onboarding.rs`, `crates/gui-onboarding/src/preferences.rs`, `crates/gui-onboarding/src/privileged.rs`, `crates/gui-onboarding/src/settings_state.rs`, `crates/gui/Cargo.toml`, `crates/gui/build.rs`, `crates/gui/build_support/bindir.rs`, `crates/gui/fonts/Geist-Medium.ttf`, `crates/gui/fonts/Geist-Regular.ttf`, `crates/gui/src/app.rs`, `crates/gui/src/app/capture.rs`, `crates/gui/src/app/settings_page.rs`, `crates/gui/src/app/tests.rs`, `crates/gui/src/camera_source.rs`, `crates/gui/src/camera_status.rs`, `crates/gui/src/daemon_control.rs`, `crates/gui/src/daemon_pause.rs`, `crates/gui/src/enrollment_target.rs`, `crates/gui/src/feature_control.rs`, `crates/gui/src/header.rs`, `crates/gui/src/hwkey_status.rs`, `crates/gui/src/interface.rs`, `crates/gui/src/interface/camera.rs`, `crates/gui/src/interface/controls.rs`, `crates/gui/src/interface/dialogs.rs`, `crates/gui/src/interface/enrollment.rs`, `crates/gui/src/interface/feed.rs`, `crates/gui/src/interface/glass.rs`, `crates/gui/src/interface/grid.rs`, `crates/gui/src/interface/head.rs`, `crates/gui/src/interface/icons.rs`, `crates/gui/src/interface/live.rs`, `crates/gui/src/interface/profiles.rs`, `crates/gui/src/interface/settings.rs`, `crates/gui/src/interface/settings/row.rs`, `crates/gui/src/interface/shell.rs`, `crates/gui/src/interface/stage.rs`, `crates/gui/src/interface/tour.rs`, `crates/gui/src/intruder_switch.rs`, `crates/gui/src/ipc_camera.rs`, `crates/gui/src/lib.rs`, `crates/gui/src/local_time.rs`, `crates/gui/src/lock_eyes_switch.rs`, `crates/gui/src/main.rs`, `crates/gui/src/motion.rs`, `crates/gui/src/onboarding.rs`, `crates/gui/src/onboarding_view.rs`, `crates/gui/src/overlay.rs`, `crates/gui/src/privileged.rs`, `crates/gui/src/profiles_load.rs`, `crates/gui/src/proximity_status.rs`, `crates/gui/src/reveal.rs`, `crates/gui/src/sonar_status.rs`, `crates/gui/src/state.rs`, `crates/gui/src/store_mode.rs`, `crates/gui/src/store_tasks.rs`, `crates/gui/src/theme.rs`, `crates/gui/src/thresholds.rs`, `crates/gui/src/widgets.rs`, `crates/gui/src/worker.rs`, `crates/gui/tests/camera_status_tests.rs`, `crates/gui/tests/common/mod.rs`, `crates/gui/tests/common/page_bench.rs`, `crates/gui/tests/common/reading.rs`, `crates/gui/tests/common/sources.rs`, `crates/gui/tests/it/bounded_output_tests.rs`, `crates/gui/tests/it/brand_layout_tests.rs`, `crates/gui/tests/it/camera_source_tests.rs`, `crates/gui/tests/it/card_id_stability_tests.rs`, `crates/gui/tests/it/daemon_pause_lifetime_tests.rs`, `crates/gui/tests/it/feature_control_tests.rs`, `crates/gui/tests/it/feature_restart_check_tests.rs`, `crates/gui/tests/it/gcv_review_tests.rs`, `crates/gui/tests/it/hwkey_status_tests.rs`, `crates/gui/tests/it/import_privacy_tests.rs`, `crates/gui/tests/it/interface_enrollment_tests.rs`, `crates/gui/tests/it/interface_grid_tests.rs`, `crates/gui/tests/it/interface_live_tests.rs`, `crates/gui/tests/it/interface_opening_tests.rs`, `crates/gui/tests/it/interface_profiles_tests.rs`, `crates/gui/tests/it/interface_settings_tests.rs`, `crates/gui/tests/it/interface_stage_tests.rs`, `crates/gui/tests/it/interface_tour_tests.rs`, `crates/gui/tests/it/interface_worker_tests.rs`, `crates/gui/tests/it/intruder_switch_tests.rs`, `crates/gui/tests/it/ipc_camera_tests.rs`, `crates/gui/tests/it/lock_eyes_row_tests.rs`, `crates/gui/tests/it/lock_eyes_switch_tests.rs`, `crates/gui/tests/it/main.rs`, `crates/gui/tests/it/motion_flicker_tests.rs`, `crates/gui/tests/it/motion_tests.rs`, `crates/gui/tests/it/onboarding_audit_tests.rs`, `crates/gui/tests/it/onboarding_state_tests.rs`, `crates/gui/tests/it/onboarding_view_tests.rs`, `crates/gui/tests/it/profiles_lazy_load_tests.rs`, `crates/gui/tests/it/responsiveness_tests.rs`, `crates/gui/tests/it/reveal_tests.rs`, `crates/gui/tests/it/settings_state_tests.rs`, `crates/gui/tests/it/sonar_status_tests.rs`, `crates/gui/tests/it/store_task_tests.rs`, `crates/gui/tests/it/theme_tests.rs`, `crates/gui/tests/it/thresholds_tests.rs`, `crates/gui/tests/readme_capture/mod.rs`, `crates/gui/tests/readme_snapshots.rs`, `crates/lights/tests/settings_catalogue_tests.rs`, `crates/remote/assets/app.js`, `crates/remote/tests/it/main.rs`, `crates/remote/tests/it/settings_catalogue_tests.rs`, `crates/scene/Cargo.toml`, `crates/scene/assets/head.bin`, `crates/scene/src/avatar.rs`, `crates/scene/src/bands.rs`, `crates/scene/src/glass.rs`, `crates/scene/src/horizon.rs`, `crates/scene/src/lib.rs`, `crates/scene/src/opening.rs`, `crates/scene/src/paint.rs`, `crates/scene/src/pipes.rs`, `crates/scene/tests/avatar_tests.rs`, `crates/scene/tests/bands_tests.rs`, `crates/scene/tests/common/mod.rs`, `crates/scene/tests/glass_tests.rs`, `crates/scene/tests/horizon_tests.rs`, `crates/scene/tests/opening_tests.rs`, `crates/scene/tests/pipes_tests.rs`, `crates/scene/tools/head.mjs`, `crates/settings/Cargo.toml`, `crates/settings/src/catalogue.rs`, `crates/settings/src/change.rs`, `crates/settings/src/known.rs`, `crates/settings/src/lib.rs`, `crates/settings/src/read.rs`, `crates/settings/src/search.rs`, `crates/settings/src/sections/about.rs`, `crates/settings/src/sections/advanced.rs`, `crates/settings/src/sections/alerts.rs`, `crates/settings/src/sections/auto_lock.rs`, `crates/settings/src/sections/camera.rs`, `crates/settings/src/sections/key.rs`, `crates/settings/src/sections/lock_screen.rs`, `crates/settings/src/sections/mod.rs`, `crates/settings/src/sections/needs.rs`, `crates/settings/src/sections/phone.rs`, `crates/settings/src/sections/protection.rs`, `crates/settings/src/sections/this_app.rs`, `crates/settings/src/sections/unlocking.rs`, `crates/settings/tests/catalogue.txt`, `crates/settings/tests/it/catalogue_tests.rs`, `crates/settings/tests/it/change_tests.rs`, `crates/settings/tests/it/main.rs`, `crates/settings/tests/it/parser_text_tests.rs`, `crates/settings/tests/it/read_tests.rs`, `crates/settings/tests/it/search_tests.rs`, `crates/settings/tests/it/state_tests.rs`, `crates/settings/tests/it/text_tests.rs`, `crates/settings/tests/parsers/daemon.txt`, `crates/settings/tests/parsers/lights.txt`, `crates/settings/tests/parsers/remote.txt`, `nix/package.nix`, `scripts/build_fonts.py`, `scripts/candid_review.sh`, `scripts/install.sh`, `scripts/setup.sh`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/candid_review_contract.rs`, `tests/invariants/src/companion_wording_contract.rs`, `tests/invariants/src/desktop_design_contract.rs`, `tests/invariants/src/embedding_model_docs_contract.rs`, `tests/invariants/src/gcv_review_contract.rs`, `tests/invariants/src/gui_motion_contract.rs`, `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`, `tests/invariants/src/lock_eyes_contract.rs`, `tests/invariants/src/lock_eyes_face_contract.rs`, `tests/invariants/src/polkit_actions_contract.rs`, `tests/invariants/src/presence_defaults_contract.rs`, `tests/invariants/src/remote_tour_contract.rs`, `tests/invariants/src/scene_crate_contract.rs`, `tests/invariants/src/settings_catalogue_contract.rs`, `tests/invariants/src/settings_crate_contract.rs`, `tests/invariants/src/setup_contract.rs`, `tests/invariants/src/system_onnxruntime_contract.rs`, `tests/invariants/src/vision_threshold_contract.rs`

## 1. Executive Summary

Review of the new interface of the desktop app (GitHub #920) at `fb77efd3`, without the context of the author. The report
covers the whole diff of the branch. The rounds before approved it up to `8b561079`. Three commits of code came after:

- `ca42df04` (Geist, the renewal of the connection, the black picture), read in full and attacked with tests of its own in a copy.
  That round gave F15 to F22.
- `15ae01b0`, the answer to them, read in full, with new tests and eleven deliberate breaks in a copy. That round gave F23 to F26.
- `fb77efd3`, the answer to F23, F24 and F25 (a rule of two lines and tests), read in full in this round, with four deliberate
  breaks in a copy.

What the rounds before established about the files that did not change since is kept below and marked "earlier round".

- **The end of a connection.** The app connects again at once and keeps the picture. A service that dies, hangs, hangs up at once
  or sends garbage is said as before, and nothing spins. The two guards of this now have tests.
- **The black picture** is said after 0.3 s without light, as a warning, in Live and in Enrollment. It no longer hides a refusal
  and stays silent for an infrared lamp that lights every other picture.
- **Geist.** The committed files are what the script makes from the official ones, byte for byte.
- F15 to F19, F21 and F23 to F25 are gone, F20 has its comment, F22 and F26 are not changed.
- No CRITICAL, MAJOR or MINOR finding is open. Five SUGGESTIONS (F9, F11, F20, F22, F26), none of which must be done now.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Earlier rounds, up to `8b561079`: 2535 tests at the merge-base and 2882 at `8463aaa7` in the crates concerned, three more
after it; 23 test names gone, each with a replacement; about 65 tests changed, each compared side by side with its old text.
No `#[ignore]`, no `should_panic`, no weakened test. The scale of GUX3 and DUI32 (0.62 → 1.0) follows the request of the
owner of 2026-12-26. The migrated contracts are the list of section 11 of #920. Its rows "Added" waited for the owner; the
walkthrough and item (10) of the ADR record the approval of 2026-12-26, which this review takes from them and cannot check.

Since `8b561079`: nine tests added, none removed, none ignored, no assertion of an older test changed or removed. The two
DUI118 tests of `ca42df04` were changed by `15ae01b0`: they now wait 25 frames before the sentence, as the 0.3 s ask, and one
picture alone must not say it. Every other check of them is still there or stronger.

| Test | Verdict |
|---|---|
| `test_dui117_the_end_of_a_connection_is_not_a_failure_of_the_camera` | Fails without the renewal and when a refused connection is not said |
| `test_dui117_a_service_that_only_hangs_up_is_a_failure` | Fails when a connection that never answered is renewed too. `fb77efd3` counts the connections against the time that passed, 10 per second and 2 more, in place of a fixed 12: right on a slow machine, and still far from the 900 per second of the defect |
| `test_dui117_a_service_that_hangs_is_a_failure_after_one_answer` | Fails when a service that hangs is taken for one that hung up |
| `test_dui118_a_black_picture_is_said_to_be_black` (Live) | Fails for another share of lit pixels (0 or 4 in a hundred), without the delay, when it is no warning |
| `test_dui118_black_pictures_in_a_row_are_said_to_be_black` (Live) | Fails when each new picture starts the wait again, when the dark before a pause is kept, and when it is always forgotten |
| `test_dui118_a_light_that_blinks_is_not_a_black_picture` | Fails without the delay and when a lit picture does not end the dark |
| `test_dui118_a_black_picture_asks_for_light_and_not_for_a_face` (Enrollment) | Fails when it is no warning, for a stale picture, for a found face |
| `test_dui118_a_black_picture_does_not_hide_a_refusal` | Fails with the old order of the arms |
| `test_dui119_the_interface_is_written_in_geist` | Fails without the fonts behind and with one weight only |

The pictures of the README were drawn again and their three SHA-256 in `Docs/assets/MANIFEST.toml` changed with them.

## 3. Deep Reasoning Audit

### Logic & Architecture

Reconnection, against real sockets (`IpcCameraManager`, looked at every millisecond; done on `ca42df04`, and only a
comment was added to that file since):

| The service | What the app does | |
|---|---|---|
| closes after each picture | stays ready, no failure, 61 connections in 2 s: the 33 ms between two requests still hold | PASS |
| gives one picture, then accepts and closes at once (what the limit of connections of `soos-daemon` does) | failure said after 34 ms, picture withdrawn, 10 tries per second | PASS |
| gives one picture, then a cut or malformed answer | failure said after 34 ms, 10 tries per second | PASS |
| gives one picture, closes, then accepts and never answers | failure said and picture withdrawn after 2.59 s | PASS |
| gives one picture, then never answers on the same connection | the same, 2.59 s: no worse than before | PASS |
| answers "too many requests" and closes, for ever | `last_error` says it, the source stays ready with its last picture; the same as before with a connection that stays open. The pages say "No new picture from the camera." after 1 s | PASS |
| never has a picture and closes each time | "Starting", as with a connection that stays open; 61 connections in 2 s | PASS |
| hangs with its queue of connections full | nothing is said by the source, for ever | F20, known limit |

- `soos-daemon` gives its connection permit back before it closes the stream (`drop(permit)`, then the return of
  `handle_connection`), so a connection made at once does not meet the old one in the limit of two per user: PASS.
- Rest: the renewal goes through the top of the loop, which asks `wanted()` first; DUI111 still passes. Stopping the manager
  during renewals takes at most the current wait: PASS.

Black picture:

- Of a lit face on a dark background: the message needs no face found and at most one sampled pixel in a hundred at 20 or more.
  A lit face of 55 x 55 pixels in a picture of 640 x 480 is already over it: PASS.
- Sixty different black pictures at 30 per second: said from 0.3 s on, without a break (104 of 120 drawn frames, on
  `15ae01b0`): PASS.
- Dark and lit pictures in turn: never said from 60 down to 3.8 pictures per second. At 3 and fewer it is, because one dark
  picture then stays longer than 0.3 s. Such a camera is too slow for this app: accepted.
- A picture older than a second is not said to be black, in both pages: PASS.
- Order in Enrollment: a refusal, a camera that stopped, a picture that could not be analysed, then black, then the advice. In Live
  a picture that could not be analysed says only that: PASS.
- After another page: what was seen more than 1 s before the new picture is forgotten, so the 0.3 s start again. The time is that
  of the picture before, not of the last drawn frame, and nothing on screen changes for a camera that keeps sending: PASS.
- Cost: every 31st pixel, once for each new picture, no allocation; an empty picture counts as black and cannot reach the pages:
  PASS.

Letters:

- The new sentence in both pages and every state of Enrollment, at 15 sizes from 900 x 600 to 5120 x 1440 (with and without
  "Service paused" over the picture): no text out of the window, on another one or cut: PASS.
- Digits: 600 units in Geist 400 and 612 in Geist 500 for each; no digit has a pair in the kerning table; four numbers of four
  digits with three endings each measure the same to the bit: PASS.
- Signs: every sign outside ASCII in the texts of `soos-gui`, `soos-settings` and `soos-gui-onboarding` is in Geist. Cyrillic and
  Greek come from the fonts behind. Chinese, Japanese, Korean, Arabic, Hebrew, Thai, Georgian, Armenian and Hindi do not, and
  `Docs/UI_DESIGN.md` now says so: PASS.
- Earlier rounds, files unchanged since: 73,140 cases of the grid without an overlap; Settings, tour, Profiles, Enrollment and the
  whole window at 26 sizes; "Play now" offered exactly when the opening plays, with the right reason; score, prompts, retry,
  delete, replace, resume that fails, guards of `gui-onboarding`: PASS. The grid does not depend on the font. The other three
  were not measured again with Geist by this round, only by the tests of the author, which pass.

### PAM Concurrency & Deadlines

- `crates/pam` is not in the diff. The commit adds no thread and no Tokio: PASS.

### Panic Safety & Fail-Closed

- The new code has no `unwrap`, `expect` or indexing; `as_chunks` needs Rust 1.88, below the 1.92 of the workspace: PASS.
- Nothing here reaches an authentication decision: the app only shows. Earlier round: the drawing crate with strange numbers or a
  damaged `head.bin`; an unknown service never looks active: PASS.

### Test Integrity & Anti-Weakening

The code was broken on purpose in a copy, one change at a time; the tests of the part concerned were run (`dui117` and `dui118`
on `15ae01b0` and `fb77efd3`, `theme_` on `ca42df04`), not the whole suite. Without a change all pass.

| Change of the code | Tests that fail |
|---|---|
| no renewal; a refused connection not said (on `ca42df04`) | DUI117, both |
| a connection that never answered is renewed too | DUI117 (hangs up) |
| a service that hangs is taken for one that hung up | DUI117 (hangs) |
| black: no lit pixel allowed; or 4 in a hundred | DUI118, both |
| no delay | DUI118, two tests |
| a lit picture does not end the dark | DUI118 (blinks) |
| a found face is ignored | DUI118 (Enrollment) |
| Enrollment: a stale picture; no warning; the arm first again | DUI118, all three |
| each new black picture starts the 0.3 s again | DUI118 (in a row) |
| the dark before a pause is kept; or always forgotten | DUI118 (in a row), both |
| no font behind Geist | DUI119 |
| the medium weight is the regular one | DUI119 |

Earlier round: ten changes of the scale, the widths and the opening were each seen by a test.

### Memory, Bounds & Secrets

- `is_black` reads the picture where it is and gives one bit; no value of a pixel goes to a log or a text: PASS.
- The answers of the service stay bounded by `MAX_PREVIEW_MESSAGE_SIZE` before the allocation; unchanged: PASS.
- Earlier round: no biometric value, credential or frame in a log, an argument, a file or the clipboard: PASS.

### Supply Chain & Automation

- `scripts/build_fonts.py`, run twice on `ca42df04` and once on `15ae01b0` into new folders, gives `crates/gui/fonts/Geist-Regular.ttf`
  (`b05790e8…`) and `Geist-Medium.ttf` (`fac67041…`) byte for byte. It refuses another source by its SHA-256. That these SHA-256
  are those of the release v1.10.0 was not checked against GitHub (no network was used); the files call themselves version 1.800.
- Nothing in a build, an installation or CI runs the script. The fonts are inside `crates/`, which the Nix package takes whole.
- Licence: `LICENSES/Geist-OFL.txt` is the `OFL.txt` that came with the source files, unchanged, with no reserved name; the
  copyright, the licence and its address are still in the name table of both files; `deny.toml` already allows OFL-1.1. PASS, with F22.
- Nothing changed in `Cargo.*` or `.github/`. Earlier round: `crates/scene/tools/head.mjs` gives `head.bin` byte for byte;
  `scripts/candid_review.sh` reads the programs of `src/bin` too: PASS.

### English-Only Policy

- PASS on the files read.

### Not covered

- Of the files unchanged since `8b561079`, only those around the commit were opened again.
- Earlier rounds: of `crates/settings/tests/parsers/`, only `lights.txt` was read whole; the prototype was not examined;
  documents were sampled.
- Nothing was run on a real screen, with a real camera or a real service. That the black picture of the owner is below the limit
  of 20 is not known: no measure of it exists, and the walkthrough does not claim one.
- Two of the three new pictures of the README were looked at (Live and Enrollment): nothing cut, nothing overlapping.
- The full gate was not run by this review. The logs of the run of the author on `15ae01b0` were read: format and clippy clean, 8694
  tests passed, one failed (`test_camera_device_path_uses_stable_by_id`), which he attributes to the names of the devices of his
  machine; the cause was not checked. It was not run on `fb77efd3`: the author reports the tests of `soos-gui` and
  `soos-invariants`, and CI runs all of it.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** F20 `crates/gui/src/ipc_camera.rs:498` — `UnixStream::connect` waits without limit when the queue of a hung service
  is full, with the picture still ready. A `shortcut:` comment now says so. Accepted: the pages stop reading that picture after 1 s.
- **[SUGGESTION]** F26 `scripts/build_fonts.py:10` — says that `Geist.woff2` goes to `crates/remote/assets/` under a name with its SHA-256.
  No such file is in this branch: it belongs to the phone companion. True only once that branch is merged.
- **[SUGGESTION]** F22 `packaging/`, `scripts/build_deb.sh`, `scripts/build_rpm.sh`, `scripts/build_arch.sh` — the packages install the
  program with the fonts inside but not `LICENSES/Geist-OFL.txt`. The licence accepts its notice in the fields of the font itself
  "as long as those fields can be easily viewed by the user". The author relies on this. Two remarks: the fonts hold the copyright,
  one sentence that names the licence (record 13) and its address (record 14), not the text of the licence; and a font inside a program is hardly easy to
  view. This is common practice and no reason to stop; the owner can decide.
  - Correction: install the file with the packages, or name the font and its licence in Settings, About.
- **[SUGGESTION]** F9 `crates/settings/tests/it/catalogue_tests.rs:244` — the test knows a command by five beginnings
  (`sudo `, `systemctl `, `soos-`, `tailscale `, `./scripts/`). Any other line counts as a line of a file, so a step that
  mixes a line of a file and `loginctl lock-session` passes. No step of today is wrong.
  - Correction, if wanted: name the steps that are for a file, and ask that every line of the others begins with a known
    program.
- **[SUGGESTION]** F11 `crates/settings/src/sections/needs.rs:230` — the step for a lock screen that is not watched says to add
  `lock_screen_programs` to `remote.toml` and stops there, while `soos-remote` reads its file only when it starts. Nobody can
  see it today: no code sets `Fact::LockScreenWatched`.
  - Correction: add the restart to the sentence before that fact is read.

State of the findings of the earlier rounds:

- F1 to F8 and F10 gone (earlier rounds).
- F9 and F11 unchanged, repeated above.
- F15 gone: the refusal comes before the black picture, with a test that fails in the old order.
- F16 gone: 0.3 s without a lit picture, with a test of a lamp that blinks.
- F17 gone: both guards have a test that fails without them.
- F18 gone.
- F19 gone: `Docs/UI_DESIGN.md` names Greek and Cyrillic, and the alphabets that stay empty boxes.
- F21 gone: the 2.5 s, and DUI119 in the six places.
- F23 gone: black pictures one after the other have a test, which fails for the defect that the round before had shown.
- F24 gone: the dark before a pause is forgotten.
- F25 gone: the count follows the time.
- F20, F22 and F26: see above.
- F12 gone: "less than half", and "in each window of the test".
- F13 gone: `Docs/GUI_APPLICATION.md` has the exception of "Play now".
- F14 gone: `AGENTS.md` and the walkthrough give the size of `crates/gui/src` as about 18,740 lines; it is 18,768 now, 42,688 with
  the tests.

## 5. Final Verdict

**VERDICT: APPROVED**
