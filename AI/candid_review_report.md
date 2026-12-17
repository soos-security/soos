# Candid Review Report

- **Date**: 2026-12-17
- **Target Branch**: `fix/lock-eyes-scan-cooldown`
- **Base (merge-base)**: `a8737f91`
- **Reviewed-Diff-Fingerprint**: `338153ce162dbe56e8d394db8daca77f313dee116bff25a17a36848906726fe9`
- **Audited Files**: `AI/walkthroughs/426_lock_eyes_mascot_complete.md`, `Docs/LOCKSCREEN_WIDGET.md`,
  `packaging/quickshell/SoosLockEyes/core/constants.mjs`, `packaging/quickshell/SoosLockEyes/core/eyes.mjs`,
  `packaging/quickshell/SoosLockEyes/core/moods.mjs`, `packaging/quickshell/SoosLockEyes/core/stage.mjs`,
  `AI/architect_spec_lock_eyes_mascot.md`,
  `tests/lock-eyes/scan_cooldown.test.mjs`

## 1. Executive Summary

Second review (commits 5f13aa10 and 951c1792). The first review's findings were addressed:
MAJOR 2 (a quiet `T.scanCooldownReset` now clears `scanQuietUntil`, new test at the 5 min cap),
MINOR (spec §0.2 row (f) amended), SUGGESTION (`scanLooks` removed). MAJOR 1 was only partly fixed:
the stage now decides in the band's clock, but on the band's time of the **previous** step
(`sim.simT` before `Core.tick`), while the band decides on the time of the current step (up to
`MAX_STEP_MS` = 50 ms later). On the step where the cooldown ends, the stage calls a restart "quiet"
while the band grants a new scan look, so a real new scan never shrinks the wall (the stage feed
state is updated in that step, so no later edge comes). That breaks safeguard (f) for a real new
scan. `scripts/lock_eyes_tests.sh` passes (283/283, run under `nix develop`).

## 2. Test Changes

Mechanical listing: one test file in the diff, `tests/lock-eyes/scan_cooldown.test.mjs`, **added**
(`git diff --diff-filter=MDR origin/main..HEAD -- tests/` is empty; the second commit only appends
a test to the file added by the first). No removed or changed assertion, no `skip`/`todo`/`only`. PASS.

## 3. Deep Reasoning Audit

### Logic & Architecture

- `scanLookDue` / `startScan` (moods.mjs): bounded, no NaN path (`!(now < x)` with `-Infinity`; reset
  when `now - scanLeft` is `+Infinity`); cooldown capped at `T.scanCooldownMax`; a quiet reset clears
  the pending deadline (previous MAJOR 2 fixed, covered by the new test). PASS.
- Giant feed edge (stage.mjs:603): `!scanLookDue(sim, sim.simT)` runs before the band's tick. Probe
  (giant world, 50 ms steps): look granted at band time 1000, `quietUntil = 13000`; restart when the
  band is at 12950: the stage sees `scanLookDue = false` (no edge), then `Core.tick` advances the band
  to 13000 and grants the look (`scanStart = 13000`, mood `scan`). The wall does not shrink in that
  step, and `stage.feedState` is already `scanning`, so it never shrinks for that scan. The window
  is up to 50 ms per cooldown end, and every cycling host scan hits a cooldown end again and again.
  FINDING (MAJOR).
- Every non-scanning state: `quietScan` false, edge unchanged. PASS.

### PAM Concurrency & Deadlines
Not touched. PASS.

### Panic Safety & Fail-Closed
No new throw path; the stage call is inside the existing try. PASS.

### Test Integrity & Anti-Weakening
Only additions. The tests do not cover the stage/band same-step boundary. PASS for integrity.

### Memory, Bounds & Secrets
Scalar fields only, no logging. PASS.

### Supply Chain & Automation
Not touched. PASS.

### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `packaging/quickshell/SoosLockEyes/core/stage.mjs:603` — decide on the band time of
  the current step, or err toward shrinking: e.g. `!scanLookDue(sim, sim.simT + MAX_STEP_MS)` (both
  conditions of `scanLookDue` are monotonic in `now`, so a look the band grants in this step is
  always an edge; at worst a restart up to 50 ms before the cooldown end also shrinks, the safe side).
  Add a test: giant up, restart on the step where the cooldown ends, the wall shrinks in that step.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
