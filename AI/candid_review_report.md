# Candid Review Report

- **Date**: 2026-12-28
- **Target Branch**: `fix/gnome-lockscreen-exit`
- **Base (merge-base)**: `c4a28421`
- **Reviewed-Diff-Fingerprint**: `9f12a5ffe5bcf196d84c2b0ca3b2ea93840c0a252f77e3fd570645c6d4180eb8`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_gnome_lock_designs.md`, `AI/walkthroughs/507_gnome_lockscreen_exit.md`, `Docs/LOCKSCREEN_WIDGET.md`, `packaging/gnome-shell/soos-lockscreen@soos/extension.js`, `scripts/gnome_lockscreen_check.js`, `scripts/gnome_lockscreen_check.sh`, `tests/invariants/src/lockscreen_gnome_contract.rs`, `tests/invariants/src/lockscreen_gnome_designs_contract.rs`

## 1. Executive Summary

Second review, of the whole diff, bound to `368f2244`. The six findings of the first round are corrected, and the one that
asked for changes (a clock left behind by an exit that fails at once, which moved the next lock and its remote view
notice off the screen) no longer reproduces. The new `_compose` stays balanced in every case that was tried. The
one MINOR finding of this round, in the check script, is corrected. No finding is open.

## 2. Test Changes

- `lockscreen_gnome_contract.rs`, LKG3: the exact list of allowed signals gains `new-frame`. The check stays an
  equality. The signal is the clock of a `Clutter.Timeline` and carries no input. The change is written in the ADR of
  2026-12-28 and in walkthrough 507. Justified.
- `lockscreen_gnome_designs_contract.rs`, LKD15: added. LKD9 and LKD10 are untouched.
- `scripts/gnome_lockscreen_check.js`: checks added, none removed. The `no word of a scan` check now looks at every
  design in every frame after the unlock.
- `scripts/gnome_lockscreen_check.sh`: exactly one `the exit failed` is expected, the fault that the driver injects.
  Justified. The filter drops that line only, see F1.
- The mechanical listing shows no removed assertion, no `#[ignore]`, no wider tolerance.

## 3. Deep Reasoning Audit

### Logic & Architecture
PASS. Findings of the first round:
- Clock left behind: `_leave()` returns when `_leaveId` is 0. Tried again: no clock, 0 % processor at rest, the next
  banner in its place and the notice at y 21.
- Full-screen window: `_compose`, below.
- Word over the desktop: opacity 0 from the first frame of the exit, for the banner and the eyes, with a pause of the
  shell and without; the curtain hides its word.
- Conflict with main: merged, `git merge-tree` is clean.
- Slide over the monitor above: the frame is clipped. By reading.
- Reduced motion in an exit: `_onAnimationsChanged()` ends it. While locked it keeps the design, because
  `_endLeave()` does nothing without an exit.

`_compose`, tried in the isolated GNOME Shell 46 with a driver written for this review:
- On and off are balanced after the normal end, `disable()` in an exit, a new lock in an exit, reduced motion, a
  `monitors-changed` signal, and a `leave` that throws at once or later.
- An update that arrives in an exit, then a lock: the old version is off before the new one shows, the new one is on
  for its own exit, and `disable()` reaches it. Each version has its own flag, and `enable()` does not reset it.
- The first call throws, or both do (thrown by a stand-in of `_compose`): the exit ends clean, no timer, no clock.
- Names: `global.compositor.disable_unredirect()` is in mutter 48, 49, 50 and main; 46 and 47 have
  `Meta.disable_unredirect_for_display()`. The comment (GNOME 48) is right. Mutter counts the calls, so the inhibitors
  of the shell itself are not disturbed.

### PAM Concurrency & Deadlines
Not touched. PASS

### Panic Safety & Fail-Closed
PASS. `_leave()` returns through `_stopAll()` while `Main.sessionMode.isLocked` is true, before any actor moves. After
a new lock in an exit nothing of the exit is above the new lock and the new frame is in `screenShieldGroup`. Every
actor stays non-reactive.

### Test Integrity & Anti-Weakening
PASS

### Memory, Bounds & Secrets
PASS. `_removeSources()` stops the clock, the timers and `_compose` on every path that was tried.

### Supply Chain & Automation
The check script stays local, in its sandbox. PASS

### English-Only Policy
PASS

## 4. Detailed Findings & Action Items

No open finding.

- **[MINOR, corrected] F1** `scripts/gnome_lockscreen_check.sh:128` — at `217b566a` the filter also hid
  `soos-lockscreen: ending the exit failed`, the warning of an exit that cannot end. The filter of main is back for the
  designs and only `soos-lockscreen: the exit failed` is added. The wording that this review had first proposed was
  wrong: it reported `showing the design failed`, which two injected faults write, so the check failed. Checked at
  `368f2244`: the check exits 0 with one monitor, `ending the exit failed` is reported, and the filter leaves nothing
  in the logs of the earlier runs with one and with two monitors.

## 5. Final Verdict

Not checked by this review: the cargo gate (reported by the author and by CI), GNOME 45 and 47 to 51 beyond the
names of the calls in their sources, a full-screen window over the exit, a screen that is off, a real monitor change
and a real lock screen.

**VERDICT: APPROVED**
