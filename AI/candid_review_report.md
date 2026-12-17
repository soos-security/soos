# Candid Review Report

- **Date**: 2026-12-17
- **Target Branch**: `fix/lock-eyes-scan-cooldown`
- **Base (merge-base)**: `a8737f91`
- **Reviewed-Diff-Fingerprint**: `a855e76866c41275291f67384c6d16088c31665af0e19b7bf709624db9475d81`
- **Audited Files**: `AI/walkthroughs/426_lock_eyes_mascot_complete.md`, `Docs/LOCKSCREEN_WIDGET.md`,
  `packaging/quickshell/SoosLockEyes/core/constants.mjs`, `packaging/quickshell/SoosLockEyes/core/eyes.mjs`,
  `packaging/quickshell/SoosLockEyes/core/moods.mjs`, `packaging/quickshell/SoosLockEyes/core/stage.mjs`,
  `tests/lock-eyes/scan_cooldown.test.mjs`

## 1. Executive Summary

The change adds a cooldown to the scan look of the lock-screen eyes (owner ruling of 2026-12-17, not a
finding) and makes the giant's feed edge (safeguard (f)) ignore a scan restart inside that cooldown.
The band-side cooldown is bounded and has no NaN path, and `scripts/lock_eyes_tests.sh` passes
(282/282, run once under `nix develop`). Two MAJOR defects: the giant compares the stage clock with a
deadline stamped on the band clock, and these two clocks drift apart (measured: 300 s of drift after
10 minutes at 100 ms frames), so the giant half of the fix stops working after the band sleeps; and
the cooldown "reset" after a quiet minute does not clear the pending deadline, so the documented
"first scan after a quiet minute looks at once" is false once the cooldown has grown.

## 2. Test Changes

Mechanical listing of the frozen patch: one test file touched, `tests/lock-eyes/scan_cooldown.test.mjs`,
**added** (`git diff --diff-filter=MDR origin/main..HEAD -- tests/` is empty). No removed or changed
assertion, no `skip`/`todo`/`only`. No existing contract migrated. PASS.

## 3. Deep Reasoning Audit

### Logic & Architecture

- `startScan` (moods.mjs): `scanCooldown` starts at 0, `!(x > 0)` catches 0 and NaN; `now - scanLeft`
  with `scanLeft = -Infinity` gives `+Infinity >= reset`; doubling capped by `Math.min(.., 300000)`;
  `scanStart = -Infinity` makes `now - scanStart < T.scanLook` false (no scan mood) and `scanStart`
  has no other reader. `scanLooks` is bounded modulo 1e6 (unused, see SUGGESTION). PASS.
- Reset logic: the reset only restores the cooldown **length**; `scanQuietUntil` set by the last
  granted look (up to 300 s ahead) is kept. Probe: cycle 6 s for 10 min, cycle until a look is
  granted (quietUntil = t + 294 s), stay idle 70 s, scan again: **0 looks**. Docs and walkthrough say
  the cooldown is "back to 12 s once the feed stays out of scanning for 60 s" and "the first scan
  after a quiet minute looks at once". The new test passes only because its cycling phase grows the
  cooldown to 96 s, not 300 s. FINDING (MAJOR 2).
- Giant feed edge (stage.mjs): `quietScan` compares the stage's `now` (`stage.simT`, steps clamped to
  `MAX_STAGE_STEP_MS = 100`) with `sim.scanQuietUntil`, a time on the band clock (`sim.simT`, steps
  clamped to `MAX_STEP_MS = 50`). The QML frame timer steps 100 ms while the band sleeps
  (`FRAME_SLEEP`), which is the normal state during a long scan, so the band clock loses 50 ms per
  frame. Probe (giant world, scanning held, 100 ms steps for 10 min): `stage.simT = 599950`,
  `band.sim.simT = 300450`. Once the drift exceeds the remaining cooldown, `quietScan` is false and
  every host scan restart shrinks the wall again while the band grants no look: the giant half of the
  fix is ineffective, and the comment "the band ticks after the stage with the same rule" is wrong.
  FINDING (MAJOR 1).
- Safeguard (f): stage time >= band time always holds (same `elapsedMs` input, larger clamp, both
  created together), so the error only ever errs toward shrinking. For every non-scanning state
  `quietScan` is false, unchanged edge. For a real new scan the band grants a look iff
  `simT_band_new >= quietUntil`, and then `now_stage >= simT_band_new >= quietUntil`, so the stage sees
  an edge in the same step. Safeguard (f) holds. Note: spec §0.2 row (f) still lists `scanning` as an
  unconditional trigger; the narrowing is not recorded there (MINOR).

### PAM Concurrency & Deadlines
Not touched (QML/JS lock-screen module only). PASS.

### Panic Safety & Fail-Closed
No new throw path; `Number.isFinite` guards the stage read; the stage step stays in its try. PASS.

### Test Integrity & Anti-Weakening
New tests fail against a no-cooldown implementation (100 looks > 9) and against a never-reset one
(test 3). They miss the two defects above (no 300 s reset case, no giant/stage-clock case). PASS for
integrity, gaps noted in the findings.

### Memory, Bounds & Secrets
Four scalar fields, no allocation, no logging. PASS.

### Supply Chain & Automation
No `Cargo.*`, `scripts/`, `.github/` change. PASS.

### English-Only Policy
All code, comments, docs and commit text in English. PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `packaging/quickshell/SoosLockEyes/core/stage.mjs:601` — `now < sim.scanQuietUntil`
  mixes the stage clock and the band clock, which drift (measured 300 s in 10 min of 100 ms frames).
  Decide in the band's time base: e.g. predict the band's time of this step
  (`sim.simT + min(max(nowMs - sim.lastNow, 0), MAX_STEP_MS)`) or expose a pure
  `scanLookDue(sim, bandNow)` from `moods.mjs` used by both sides, keeping the same-step shrink on a
  granted look. Add a test that runs the giant world with 100 ms steps for several minutes, then a
  scan restart inside the cooldown must not shrink the wall and a granted look must.
- **[MAJOR]** `packaging/quickshell/SoosLockEyes/core/moods.mjs:184` — after `T.scanCooldownReset` out
  of scanning, also clear the pending deadline (`sim.scanQuietUntil = -Infinity`) so the first scan
  after a quiet minute looks at once, as `Docs/LOCKSCREEN_WIDGET.md` and walkthrough 426 §12 state
  (or change the docs, with owner agreement). Add a test with the cooldown grown to `T.scanCooldownMax`.
- **[MINOR]** `AI/architect_spec_lock_eyes_mascot.md` §0.2 row (f) — record that a scan restart inside
  the scan-look cooldown is not a trigger.
- **[SUGGESTION]** `packaging/quickshell/SoosLockEyes/core/eyes.mjs:29` — `scanLooks` is written but
  never read; drop it or use it.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
