# Candid Review Report

- **Date**: 2026-12-26
- **Target Branch**: `feat/lock-designs-everywhere`
- **Base (merge-base)**: `b9847b5e`
- **Reviewed-Diff-Fingerprint**: `50778a3828f391f5f9cff090dd307f2792d7122d401272cdd72643b8af34c018`
- **Audited Files**: the patch is stacked. Read in full: what this branch adds on `feat/gnome-lock-designs`
  (`crates/lockstatus`, `crates/lock-eyes/src/design.rs`, `crates/lock-widget`, `packaging/quickshell/SoosLockDesigns`,
  `packaging/kde`, `packaging/lockscreen`, `packaging/{arch,rpm}`, `nix/package.nix`, `scripts/{install,uninstall,setup}.sh`,
  the two QML check scripts, the lock-screen contracts, spec, ADR, matrix rows, walkthrough 492, `Docs/LOCKSCREEN_WIDGET.md`).
  The commits of `fix/logo-single-shape` and `feat/gnome-lock-designs` were approved before and were only listed here.

## 1. Executive Summary

No unlock path, input, IPC, PAM or secret is touched, and `--design`, the installers and the raster bounds hold. Two
MAJOR findings block: the QML banner can stay without its logo, or without the word of the state, after two quick
changes (reproduced); and two contracts said to be carried to the shared QML module (its words, and the still picture
of reduced motion) are pinned by no test, as a mutation run shows.

## 2. Test Changes

- `lock_widget_scene_tests.rs`, `lock_widget_render_tests.rs` (LKA8 to LKA10, RVI6, DBI22): the ring, star and shake
  assertions go with the drawing (owner decision, spec section 7). Loop bound, transient error, neutral answer, daemon
  epoch, clock skew, tiny surfaces, box and pixel equality are kept, some stricter (`paint_widget` now equals
  `paint_full` inside the box). Not the same: finding M4.
- `lock_widget_vignette_tests.rs` (ITA46): now over three designs; one assertion is looser than needed, finding S1.
- `lock_widget_lost_sign_tests.rs` (LMS8): kept for banner and off; the curtain gets a clear-of-the-words rule. Justified.
- `lockscreen_kde_contract.rs`: LKK4 extended by the second fixed command, justified. LKK5, LKK6 and LKK8 lost
  assertions that have no replacement: finding 2. LKK9 narrowed on purpose: finding M3.
- `lockscreen_adapters_contract.rs` (LKA11, LKA12): one allowed dependency and other colours. Justified.
- `lock_eyes_contract.rs`: `code_only` made visible to the crate. No assertion changed.
- New: `lockstatus_design_tests.rs`, `lock_designs_contract.rs`, `test_lde11_install_and_uninstall_the_designs`.
- No `#[ignore]`, no `should_panic`, no new tolerance escape.

## 3. Deep Reasoning Audit

### Logic & Architecture
- `soos-lockstatus --design`: missing file, FIFO, relative `XDG_CONFIG_HOME`, no home, full stdout, another mode, unknown
  option: `banner` or nothing, exit 0, no stderr → PASS.
- Widget, partial repaint with two buffers: the curtain damages the whole surface; the banner repaints and damages its
  whole box; the lost-mode sign repainted outside that box rewrites identical pixels → PASS.
- Widget, a new scan seen while the last one still shows → FINDING M1. Alarm vignette over the curtain → FINDING M2.
- QML host: broken curtain, broken banner, an eyes core that throws while it is created → falls back, PASS.
- QML banner, `idle, scanning, idle` and `scanning, idle, scanning` in less than 180 ms → FINDING 1.
- KDE: kill switch, missing module, fixed commands, setting read once → PASS (probe run with Qt 6).
### PAM Concurrency & Deadlines
- Nothing in `crates/pam`, `crates/daemon` or `crates/protocol` changes → PASS.
### Panic Safety & Fail-Closed
- Shape, text and rectangle code at 1x1 to 8192 px, NaN and clipped geometry: checked access, saturating arithmetic → PASS.
### Test Integrity & Anti-Weakening
- Mutation in a scratch copy: another word for Not recognized in the three designs, and reduced motion removed from
  `Curtain.qml` and `Banner.qml`: all 255 `lock` contracts still pass → FINDING 2.
### Memory, Bounds & Secrets
- Buffer and cache budgets unchanged; the setting is read bounded and owner-checked, only one of four words is printed → PASS.
### Supply Chain & Automation
- No new external crate. Installer: links refused, files tracked for rollback; uninstaller: named files only, foreign file
  and link kept; `setup.sh` compares the new files; Arch, RPM and Nix list the six files and the picture → PASS.
### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR] 1** `packaging/quickshell/SoosLockDesigns/Banner.qml:61` — `say()` compares the new word with `label.text`,
  which changes only 180 ms later, in the middle of `swap`. A change back within that time returns early and leaves the
  running animation with targets for the other word. Reproduced offscreen, 100 ms apart and 3 s later: `idle, scanning,
  idle` leaves the island empty (logo opacity 0); `scanning, idle, scanning` shows the logo and hides "Scanning"
  (opacity 0). It stays so until the next change. Reachable: on KDE a run that answers late is followed by the next one
  a few milliseconds after, and any failed run reads Idle; in quickshell two lines are read together after a stall, and
  the end of the bridge sets Idle at any time. The GNOME extension compares with the last word asked for (`_word`).
  Correction: do the same, and add both sequences to `scripts/lock_designs_qml_check.sh`.
- **[MAJOR] 2** `tests/invariants/src/lockscreen_kde_contract.rs:377` and `:462` — the comments say that the words on the
  screen and the absence of motion with `reduced` are pinned by `lock_designs_contract.rs`. They are not: that file never
  reads the `words` maps, and LDE5 checks only the beats. Before, LKK5 pinned the four words and LKK6 the 0 ms change and
  the skipped shake. The QML probes skip in CI and see only some words. Example: a design that prints a refusal reason on
  the lock screen passes CI. Correction: pin the three `words` maps against `format.rs`, and the `reduced` guards of
  `Curtain.qml` (`settle`, the `Behavior`) and `Banner.qml` (`say()`).
- **[MINOR] M1** `crates/lock-widget/src/scene.rs:216` and `:229`; `packaging/quickshell/SoosLockDesigns/Curtain.qml:70`
  — "nothing jumps" (`scene.rs:12`, `Docs/LOCKSCREEN_WIDGET.md:365`) is not true. Widget: a new scan sequence seen while
  Scanning still shows restarts the beats without settling; at 1030 ms the outer level goes from 0.74 to 0.34 in one
  frame. QML: from Not recognized to Scanning, `wave()` stops `settle`, and the level goes from 0.05 to 0.34 at once.
  Settle from the shown level, or correct both texts.
- **[MINOR] M2** `crates/lock-widget/src/wayland.rs:618` — with the curtain, the alarm vignette is mixed with plain blue
  and written opaque, so its bands erase the light of the curtain (the lowest 18 % of the height, where the light is)
  at each flash, with a visible edge during a scan. `Docs/LOCKSCREEN_WIDGET.md:838` says the bands lie under it. Say so,
  or blend.
- **[MINOR] M3** `tests/invariants/src/lockscreen_kde_contract.rs:600`, `AI/walkthroughs/492_lock_designs_everywhere.md:40`
  — LKK9 is disclosed as narrowed, and the ADR and matrix name the five files that stay guarded. The walkthrough however
  says that a KDE change set may now touch `args.rs` and `main.rs`; it may also touch `alarm.rs`, `face.rs`,
  `lost_mode.rs`, `motion.rs`, `lib.rs` (socket path, budgets, poll limits) and `Cargo.toml`. Exempt only the two files
  (and the tests), or write what is really open.
- **[MINOR] M4** `AI/walkthroughs/492_lock_designs_everywhere.md:39`, spec section 7, matrix LKA8, `scene.rs:7` — "words
  in the first frame" with "the same strictness" is not true for the banner, the default design: its first frame still
  shows the old content (`test_lde9_the_banner_is_drawn_as_agreed` asserts it) and the new words start after 180 ms. The
  user page section 8 says it correctly; the records must too.
- **[MINOR] M5** `packaging/kde/org.soos.lockscreen/contents/ui/SoosFeed.qml:39` — `failures` counts shakes that no longer
  exist and nothing reads it. Remove it. `crates/lockstatus/src/motion.rs:11-21` still describes the shake and the star.
- **[SUGGESTION] S1** `crates/lock-widget/tests/lock_widget_vignette_tests.rs:480` — `|| b == BLUE` accepts a missing
  vignette on any pixel of the curtain; limit it to `layout.notice`.
- **[SUGGESTION] S2** `Docs/LOCKSCREEN_WIDGET.md:1613` — "It combines with no other option": `--design --socket X` and
  `--design --reduce-motion` are accepted and print the word.
- **[SUGGESTION] S3** (older than this branch, not counted) `crates/lock-widget/src/wayland.rs:558` — the damage of the
  vignette bands compares with the state of the buffer being drawn, not with the one last committed. With the banner and
  a compositor that holds buffers, an "off" buffer can follow an "on" one without damage, and red bands can stay. Found by
  reading, not reproduced.

Tests run: `soos-lock-widget`, `soos-lock-eyes`, `soos-lockstatus` all pass; `soos-invariants -- lock`: 254 pass and
`test_lkg7_*` fails, as documented for the stacked branch. Both QML probes pass with Qt 6.

Not checked: real Plasma 6, quickshell, swaylock-plugin or hyprlock (LDE13); the widget in a headless compositor and the
CPU figures of the walkthrough; the full workspace gate, clippy, `cargo deny`; package builds; that the PNG was rendered
from the SVG (only its size, format and pinned sum).

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
