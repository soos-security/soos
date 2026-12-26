# Candid Review Report

- **Date**: 2026-12-26 (second review; replaces the one of `50778a38…`)
- **Target Branch**: `feat/lock-designs-everywhere`
- **Base (merge-base)**: `b9847b5e`
- **Reviewed-Diff-Fingerprint**: `89eb5b1a774f29c0c7d0c08f15b98585cee90953a19bf2c365ce983fe7c19065`
- **Audited Files**: every hunk of `ebfdaba8` (18 files) with the code around it. The rest of the branch rests on the
  first review of today, and the commits of `fix/logo-single-shape` and `feat/gnome-lock-designs` on their own approvals.

## 1. Executive Summary

Both former MAJOR findings are solved: the QML banner always ends on the last state, and the words and the stillness of
the QML designs are pinned in CI. The veil vignette, its damage and the widget scene are right. The correction of the
QML curtain does not work: its light still jumps after a refusal, and at every change of state one frame can show the
target light before the fade starts. Both were measured frame by frame. That blocks.

## 2. Test Changes

- `lock_widget_scene_tests.rs` (`test_lka8_presence_cadence_never_jumps`): a second scan during the first wave is added.
  The allowed step of the light goes from 0.141 to 0.165, because a wave at its top (0.74) may now fall to 0.05 in
  260 ms; the bound of the red is tighter. Justified: without the correction of the scene the test fails.
- `lock_widget_vignette_tests.rs` (ITA46): blue is accepted only inside the notice (former S1); the curtain is compared
  with the red laid over its own pixels, within two steps. The tolerance on the island goes from one step to two.
- `lockscreen_kde_contract.rs` (LKK9): guards all of `crates/lockstatus` again, except four named files. Stricter.
- New: `test_lde5_the_words_are_closed_and_reduced_motion_is_still`. No `#[ignore]`, no removed test.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Former findings: 1 solved, 2 solved, M1 solved in the widget but **not in QML**, M2 solved, M3 solved, M4 solved (the
  ADR still says "the same strictness"), M5 solved, S1 solved, S2 solved, S3 solved by reading.
- Banner with `asked`: 45 random series of 2 to 6 changes, 1 to 170 ms apart, with the remote view and reduced motion
  switching: the end picture was right every time → PASS.
- Scene, a second scan while one shows: starts from the shown light and red, words not faded again, loop bound kept → PASS.
- Veil: no overflow (at most 65 152 in 16 bits, result at most 255); the curtain is repainted whole before every veil, so
  red never adds up; "off" writes nothing and the curtain repaint removes the red; words stay on top → PASS.
- `vignette_shown`: on/off edges with one buffer, with two that alternate, after a failed attach (the damage stays pending
  on the surface), after a resize and with the lost-mode sign: bands painted and reported each time → PASS.
- QML curtain, light frame by frame at each change → FINDING 1.
### PAM Concurrency & Deadlines
- Nothing in `crates/pam`, `crates/daemon` or `crates/protocol` changes → PASS.
### Panic Safety & Fail-Closed
- The new code of the widget uses checked slices and saturating arithmetic; no panic path → PASS.
### Test Integrity & Anti-Weakening
- Mutations in a scratch copy. Caught: another word, each of the three `reduced` guards, the scene correction, the veil on
  one side. Not caught in CI: finding M1.
### Memory, Bounds & Secrets
- Same cache size and buffers; no new data read or printed → PASS.
### Supply Chain & Automation
- No dependency change; the QML check script stays offscreen → PASS.
### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR] 1** `packaging/quickshell/SoosLockDesigns/Curtain.qml:68` — `property real level: rest` is a binding, and a QML
  animation does not remove it: each change of `rest` writes the target into `level` at once. Measured offscreen, light of
  the outer band at each drawn frame:
  - Not recognized to Scanning, both render loops: 0.05, then 0.34 in the first frame, and it stays there, because `wave()`
    stops `settle`. This is the jump of the former M1; removing `from` did not change it. The commit message and
    `Docs/LOCKSCREEN_WIDGET.md` section 8 (followed by section 15) say that it is gone.
  - Every other change, with the `basic` render loop: Idle to Not recognized draws 0.34, **0.05**, 0.30, 0.27…; Not
    recognized to the prompt draws 0.05, **0.50**, 0.10, 0.15… The whole screen flashes for one frame. The `threaded` loop
    did not show this one.

  Correction, tried in a scratch copy with the `basic` loop: no binding (`property real level: 0` and
  `Component.onCompleted: level = rest`); both effects are gone. Add a check of the level to
  `scripts/lock_designs_qml_check.sh`.
- **[MINOR] M1** `AI/walkthroughs/492_lock_designs_everywhere.md` ("All three are fixed and tested") — in CI, which has no
  `qml`, the banner correction is not tested: with the old comparison every contract passes and only the local probe fails.
  `from: band.rest` put back passes the probe too. In the widget, using `over` instead of `veil` for the curtain
  (`wayland.rs:626`) or ignoring `vignette_shown` (`wayland.rs:564`) passes every test. Pin the comparison with `asked` in
  `lock_designs_contract.rs`, move the choice of the cache into a function of `vignette.rs` that the test calls, and say
  what only the local probe covers.
- **[MINOR] M2** `AI/VERIFICATION_MATRIX.md` (ITA47) — the accepted bound is under 2 % of one core while the alarm is live.
  The curtain now takes 7 %, by the author's own measurement, and the row states both. It is disclosed, but a bound of an
  accepted decision is exceeded and the new ADR does not say so. Record the owner's agreement, or lower the cost (at each
  edge the veil is painted once on the old picture, then again after the curtain is redrawn: `wayland.rs:572`).
- **[SUGGESTION] S1** `crates/lock-widget/src/vignette.rs:3` and `:317` — "row copies only" and `copy_from_slice` no longer
  describe the code.
- **[SUGGESTION] S2** `tests/invariants/src/lockscreen_kde_contract.rs:602` — the records say "the comments of `motion.rs`",
  the test exempts the whole file, its constants included.

Tests run: `soos-lock-widget`, `soos-lockstatus`, `soos-lock-eyes` all pass; `soos-invariants -- lock`: 255 pass and
`test_lkg7_*` fails, as documented for the stacked branch. `cargo fmt --check`, and clippy on the two changed crates,
are clean. Both QML probes pass with Qt 6.

Not checked: real Plasma 6, quickshell, swaylock-plugin or hyprlock (LDE13), and which render loop they use; the widget in
a headless compositor, so the vignette damage only by reading; the CPU figures; the full workspace gate, `cargo deny`
and package builds.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
