# Candid Review Report

- **Date**: 2026-12-17
- **Target Branch**: `fix/lock-eyes-scan-cooldown`
- **Base (merge-base)**: `a8737f91`
- **Reviewed-Diff-Fingerprint**: `0b986be46769058154bb4e8ec08ae9395998eafa1bdbfcb03e77349e0fe4a575`
- **Audited Files**: `AI/walkthroughs/426_lock_eyes_mascot_complete.md`, `Docs/LOCKSCREEN_WIDGET.md`,
  `packaging/quickshell/SoosLockEyes/core/constants.mjs`, `packaging/quickshell/SoosLockEyes/core/eyes.mjs`,
  `packaging/quickshell/SoosLockEyes/core/moods.mjs`, `packaging/quickshell/SoosLockEyes/core/stage.mjs`,
  `AI/architect_spec_lock_eyes_mascot.md`,
  `tests/lock-eyes/scan_cooldown.test.mjs`, `tests/lock-eyes/scan_cooldown_giant.test.mjs`

## 1. Executive Summary

Third review (commits 5f13aa10, 951c1792, 9d08cde1). Every earlier finding is fixed. The band and
the giant now apply one rule, `scanLookDue` in `moods.mjs`, both on the band's clock. The stage looks
one band step ahead (`sim.simT + MAX_STEP_MS`, the same constant `index.mjs` uses to cap the band's
step). Because both conditions of `scanLookDue` are monotonic in time, any look the band grants in a
step is an edge for the giant in that same step, so safeguard (f) holds. A quiet
`T.scanCooldownReset` clears the pending deadline. `scripts/lock_eyes_tests.sh` passes (285/285,
run under `nix develop`).

## 2. Test Changes

Mechanical listing: two test files, `tests/lock-eyes/scan_cooldown.test.mjs` and
`tests/lock-eyes/scan_cooldown_giant.test.mjs`, both **added**
(`git diff --diff-filter=MDR origin/main..HEAD -- tests/` is empty). No removed or changed
assertion, no `skip`/`todo`/`only`. PASS.

## 3. Deep Reasoning Audit

### Logic & Architecture

- `startScan`: a quiet minute resets the cooldown length and clears `scanQuietUntil`. On the first
  scan, `scanCooldown` 0 is set to `T.scanCooldown` and the deadline is left as is: `-Infinity` in
  production, so the behaviour is unchanged. The cooldown doubles up to `T.scanCooldownMax`. There
  is no NaN path: comparisons use `-Infinity`, and `now - scanLeft` on a first scan is `+Infinity`.
  PASS.
- Giant edge, `stage.mjs:605`. If the band grants a look at time `b` with
  `b <= simT + MAX_STEP_MS`, then `scanLookDue(sim, simT + MAX_STEP_MS)` is true, so the restart is
  an edge in that step. Worst case, a restart up to 50 ms before the cooldown ends shrinks the wall
  without a look, which is the safe side. The new test checks leads of 1, 10, 25 and 49 ms (shrink)
  and 20 s (wall stays, no scan look). Earlier probes: the clock drift from the first review no
  longer applies, because the stage clock is not used. The boundary case from the second review is
  now covered. PASS.
- Non-scanning states are unaffected: `quietScan` is false and the edge works as before. Spec §0.2
  row (f) records the narrowing. PASS.

### PAM Concurrency & Deadlines
Not touched. PASS.

### Panic Safety & Fail-Closed
No new throw path; the stage call stays inside the existing try. PASS.

### Test Integrity & Anti-Weakening
Only additions. The new giant tests set the sim fields directly. They would fail on the
previous-step check (lead 1–49 ms) and on a no-cooldown edge (the 20 s case). PASS.

### Memory, Bounds & Secrets
Scalar fields only, no allocation, no logging. PASS.

### Supply Chain & Automation
Not touched. PASS.

### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items

None.

## 5. Final Verdict

**VERDICT: APPROVED**
