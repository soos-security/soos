# Candid Review Report

- **Date**: 2026-12-14
- **Target Branch**: `feat/lock-eyes-companion`
  - HEAD `0d1d1697`.
  - Third pass, after the APPROVED review `6ca08010` and the E-LEY3 performance commit.
- **Base (merge-base)**: `6d691b4e`
- **Reviewed-Diff-Fingerprint**: `ec2bfe07e3b9ac0b5ba6fab8127caad127d7a1018dfbd1b06f789e52c963ab2d`
- **Audited Files**: every file of `target/candid_diff.patch`.
  - PR A as reviewed before: 82 files, plus the fix commit `87820673`.
  - The files changed by `0d1d1697`:
    - `packaging/quickshell/SoosLockEyes/{LockEyesEyes.qml,core/index.mjs,core/painter.mjs}`
    - `tests/lock-eyes/paint_plan.test.mjs`
    - `Docs/LOCKSCREEN_WIDGET.md`
    - `AI/architect_spec_lock_eyes.md`
    - `AI/walkthroughs/423_lock_eyes_band.md`

## 1. Executive Summary

The new commit answers the failed owner-host CPU gate (E-LEY3) with incremental painting:

- `Core.planPaint` compares each frame with the state the canvas shows. An unchanged frame
  paints nothing. A change of look paints the whole band. Otherwise only pixel-aligned dirty
  boxes around the changed dots, and around the sleeping "z", are repainted.
- In the calm moods, small changes are coalesced and paints are spaced out.
- `frame()` now classifies only the dots near an eye.

I re-reviewed the whole diff and found the partial repaint correct:

- plans are always computed against the painted state, so no change is lost;
- halos are never cut;
- any look or glow change falls back to a full paint;
- a fault or a stop still hides the band.

The flash, reduced-motion and bound rules still hold. No existing test was edited. No CRITICAL or
MAJOR finding remains.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Removed or changed assertions in the frozen patch: **none**.
- New escape hatches: **none**.
- `mod tests` hunks: **none**.
- `git diff d6809c87 HEAD -- crates/*/tests tests/invariants tests/lock-eyes`:
  - The three audit-allowed edits (LKA12, SPL13, the forbid-unsafe registration).
  - Plus two new files, `review_fixes.test.mjs` and `paint_plan.test.mjs`.
- `git diff 6ca08010 HEAD -- tests crates`: only the new file `tests/lock-eyes/paint_plan.test.mjs`.
- What the new tests check:
  - **No change, no paint:** an unchanged frame plans nothing, and the first plan and the plan
    after `invalidatePaint` are full.
  - **Paint rates:** idle paints are at least 66 ms apart, and there are at most 3 sleep paints
    per second, at 3 device pixel ratios.
  - **Strip shape** (every density and device pixel ratio):
    - every edge is on the pixel grid and every corner is inside the module;
    - no dot is cut by an edge;
    - each dot inside a strip is drawn by exactly one arc;
    - at most 16 fills.
  - **Classification:** the bounded classification of `frame()` equals `classifyDot`, dot for
    dot, over a randomised 30 s run of every mood.
  - **QML wiring:** the QML requests a paint only when a plan exists.
- These tests would fail against a naive or wrong implementation.

## 3. Deep Reasoning Audit

### Logic & Architecture

**Plan consistency.** Scenario: two steps before one `onPaint`, the second plan null.
- Every plan is computed against `ctrl.paint` (the painted state), and `paintedFrame` runs only
  after a paint succeeds.
- So a null plan that overwrites a pending one only delays that change until the next step.
  It is never lost.
- A full plan persists while the look key differs.
- `settle` (the frame interval is 0) paints the last frame before deep sleep. **PASS.**

**Halos.**
- The box grows (at most 8 passes, else a full paint) until no lit or heart dot, now or on the
  canvas, has a halo crossing an edge.
- After snapping to the pixel grid this is re-checked, and a failure falls back to full.
- Any glow bucket, now or before, forces a full paint, so the scan effects are always painted
  whole.
- The drawing order in the strips is the same as in `paintBand`. **PASS.**

**Edges and dots.**
- Edges are snapped into the gap between dot columns or rows. When no gap fits (very small
  bands), the plan is full.
- Strips must lie inside the convex module (all four corners checked).
- The "z" boxes and the eye box never meet (else a full paint). Reduced-motion static glyphs
  force a full paint. **PASS.**

**Bottom edge (latent).** A strip whose bottom reaches `H` would fill over the inner half of the
bottom outline stroke. Unlike the top edge, `paintPartial` does not redraw it. Measured: 0 of
4,078 partial plans reached `H`, over 240 s of mixed moods at 3 densities (scratch simulation),
because the eyes and halos stay above the last row. → SUGGESTION 1.

**Near-eye classification.** It is bounded correctly:
- capsule points lie within `max(rx, ry)`;
- the dim ring lies within `sqrt(1.9)·max`;
- the squeeze strokes lie within `1.03·max + th`, and the margin `max(2 dotR, 0.2 max)` is at
  least `th`;
- a non-finite eye falls back to the full test.

The test proves equality with `classifyDot`. **PASS.**

**Fault and stop.**
- `fault()` sets `ctrl = null`, so the band is hidden and both timers stop.
- `onVisibleChanged` → `repaintAll` returns early.
- A rebuild creates a fresh paint state, so its first paint is full and clears the canvas.
- Canvas size or availability changes invalidate the state. **PASS.**

**Reference fidelity.**
- Same colours, buckets, halo radius and order.
- The "z" moves in 500 ms hops instead of continuously. This is a small, documented change from
  the reference, consistent with the bounded-cost goal (C3).
- Calm changes may lag by up to 500 ms (coalesced). Reactions, scan, alarm and pokes paint
  every changed frame.
- Acceptable and documented in §14.5. **PASS.**

**C22 and C26.**
- `requestPaint` is still called only from `step()`.
- Every new loop is bounded: at most 8 growth passes × 6,400 dots, 4 snap tries, 12 "z"
  rectangles.
- `band.Screen.devicePixelRatio`: a missing value falls back to a pixel of 1 in `planPaint`.
- **PASS.**

### PAM Concurrency & Deadlines
- Not touched. **N/A.**

### Panic Safety & Fail-Closed
- `planPaint` and `paintPartial` run inside the existing `try/catch` in `step()` and `onPaint`.
  An exception faults the band, which then hides.
- `repaintAll` has its own `try/catch`. **PASS.**

### Test Integrity & Anti-Weakening
- Test edits: see section 2.
- `scripts/lock_eyes_tests.sh`: 125/125 pass in 12.6 s. The flash (T-FLASH), reduced-motion
  (T-RM) and pacing (T-PACE) suites still pass.
- Coalescing only drops intermediate frames from what is painted. It cannot add a luminance
  transition, so the WCAG general, red and band-local counts can only go down.
- **PASS.**

### Memory, Bounds & Secrets
- One `Uint8Array` of painted buckets per controller; no per-frame typed arrays.
- No new I/O. **PASS.**

### Supply Chain & Automation
- No change. **PASS.**

### English-Only Policy
- **PASS.**

### Watchdog accounting
- The cost reported on each painted frame is still step plus paint.
- Steps that end without a paint are not reported, but they are now cheap: a bounded
  classification plus the plan.
- The 50 ms rule still measures what blocks the locker's GUI thread when it draws. → NOTE 3.

## 4. Detailed Findings & Action Items

1. **[SUGGESTION]** `packaging/quickshell/SoosLockEyes/core/painter.mjs`, the `paintPartial`
   rectangle loop.
   - **Issue:** unlike the top edge, a strip with `y1 === H` does not redraw the bottom outline
     stroke. It never happens today (0 of 4,078 partial plans).
   - **Options:** stroke the bottom segment the way the top one is stroked, or force a full plan
     when `q.y1 >= H`.
2. **[NOTE]** LEY18 / E-LEY3 is the merge gate of PR A (C30). The awake run is recorded at
   +0.6 % of one core. The asleep run is pending the owner's visible-window rerun and must be
   recorded before the merge.
3. **[NOTE]** The watchdog sees only painted frames. This is acceptable because unpainted steps
   are bounded and cheap. If the asleep host measurement shows step cost, also report the cost
   of unpainted steps.
4. **[NOTE]** Host checks E-LEY0, E-LEY1, E-LEY2 and E-LEY4 are still pending with the owner.
   E-LEY1, the visual check, should now include long idle and sleep periods with partial
   repaints.

## 5. Final Verdict

**VERDICT: APPROVED**
