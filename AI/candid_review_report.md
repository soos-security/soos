# Candid Review Report

- **Date**: 2026-12-15
- **Target Branch**: `feat/lock-eyes-mascot` (HEAD `a66e9a88`)
- **Base (merge-base)**: `02fa63ef`
- **Reviewed-Diff-Fingerprint**: `183ddfb09e2718922cd27ba7eb92dce97cdcec6610e06b781e862158f014239c`
- **Audited Files**: AI/BACKLOG.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md,
  AI/architect_spec_lock_eyes.md, AI/architect_spec_lock_eyes_mascot.md,
  AI/auditor_constraints_lock_eyes_b1a.md, AI/reference/lock_eyes_mascot_v27.html,
  AI/reference/mascot_forms_v14.html, AI/tester_contract_lock_eyes_b1a.md,
  AI/walkthroughs/424_lock_eyes_mascot_stage.md, Docs/LOCKSCREEN_WIDGET.md,
  packaging/quickshell/SoosLockEyes/LockEyesEyes.qml, packaging/quickshell/SoosLockEyes/core/{brain,constants,gesture,index,padlock,pointer,shape,stage,stagepaint,walker}.mjs,
  save.sh, scripts/lock_eyes_mascot_qml_check.sh, scripts/lock_eyes_paint_bench.sh,
  tests/invariants/src/lib.rs, tests/invariants/src/lock_eyes_mascot_contract.rs,
  tests/lock-eyes/mascot_{flash,gesture,keepout,paint,shape,stage,static}.test.mjs,
  tests/lock-eyes/mascot_helpers.mjs, tests/lock-eyes/mascot_paint_helpers.mjs

## 1. Executive Summary

PR B0 (trimmed mockups) and PR B1a (padlock companion stage) of GitHub #840. The QML safety
shell is sound: the hooks are single `try` blocks, `onPressed` sets `accepted = false` first,
every handler faults on a throw, `fault()` drops the stage and stops the backstop, `step()` is
non-reentrant with a bound of one extra pass, the queue and every loop are bounded, and the
moving-Canvas partial path invalidates its sprite capture on a move. Node suite 196/196 and
`soos-invariants` `lock_eyes` 24/24 (13 + 11) pass on this tree.

One gate is not met: the owner-host E-LEY6 figure for walking (+5.7 % over eyes off) exceeds
the §9.4 budget of +5 %, which the spec names "the merge gate of each PR" and for which it
prescribes a remedy (lower the rate, re-measure). Neither the docs nor the walkthrough record
the host figures or an owner-accepted residual. Verdict: CHANGES_REQUESTED.

## 2. Test Changes

Mechanical listing on `target/candid_diff.patch`: every test file in the diff is new relative to
`origin/main`; no PR A test (`tests/lock-eyes/*.test.mjs` other than `mascot_*`,
`tests/invariants/src/lock_eyes_contract.rs`) is touched. No `#[ignore]`, `should_panic`, skip or
`todo` added.

Since the red contract (`23703c61`, `9932d4ab`), `git log -p` on `tests/` shows one commit,
`a66e9a88`, touching only `tests/lock-eyes/mascot_stage.test.mjs` (+17 / −4):

1. T-FALL "the Canvas covers the surface" → `boundsCompanion(rect, walker.bbox)`: named in the
   owner ruling on Q6 (2026-12-15). Authorized.
2. T-STAGE "companion: the whole surface" → `boundsCompanion(...)`: named in the ruling.
   Authorized.
3. T-STAGE "the Canvas rectangle changed without a mode change" now tolerates a change while the
   mode stays `"companion"`, and counts only mode switches. Judgement: **a necessary consequence,
   not a weakening.** The ruling requires a Canvas smaller than the surface that covers the
   companion "and follows it as it moves"; a walker crossing the surface cannot stay inside a
   fixed sub-surface rectangle, so the old check is unsatisfiable under the ruling. The change is
   scoped tightly: outside companion mode any rectangle change without a mode change still fails,
   `notch` still pins the band rectangle, and `switches === 2` is kept. Spec revision 5 (§15) lists
   this check as part of the migration. Residuals: the 32 px step / "move only when the box leaves
   it" rule is not pinned by any test (finding 4), and the edit landed in a developer `perf`
   commit rather than a tester commit (finding 5).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Moving Canvas vs partial paint: tried a move between two paints with a dotted walker whose
  sprite is not cached. `followCanvas` sets `paint.moved = true` and `paint.clean = false`, so the
  "capture before clearing" branch (which would read pixels at the new origin) is skipped; the
  moved plan clears the whole new rectangle and the old box. PASS.
- Several steps before one paint: `moved` stays true until `stageDone`. PASS.
- Resize: `onCanvasSizeChanged → repaintAll → invalidateStagePaint` → full paint. PASS.
- Watchdog mode change inside `onPaint`: deferred with `Qt.callLater(root.step, 0)`. PASS.
- Reduced motion: stage never entered (T-STAGE tests). PASS.
- Mockups: no Google Fonts, Konami, sunglasses, `lens` word, remote URL; `tall`/`chunky`/`slim`
  candidate entries removed, but dead `"chunky"` branches remain (finding 3).

### PAM Concurrency & Deadlines
Not touched (no Rust production code, no PAM path). PASS.

### Panic Safety & Fail-Closed (lock-out safety)
- Hooks: each body is one `try { } catch (e) {}`; `unlocking()` only sets a flag and nudges;
  `keystroke()` in a stage mode runs one synchronous `step(0)`, which only calls `requestPaint()`.
  Unlock is never delayed or awaited. PASS.
- Throw in `stageTick`/`planStage`/painters/`stageAccepts`/queue → `root.fault()`, stage removed,
  MouseArea disabled, backstop stopped. PASS.
- `onPressed` first statement `mouse.accepted = false`; refused presses reach the locker. No
  focus, key, grab or cursor API. PASS.

### Test Integrity & Anti-Weakening
See section 2. Ran `scripts/lock_eyes_tests.sh` (196/196) and the invariant filter `lock_eyes`
(24/24; note: a shared `CARGO_TARGET_DIR` served a stale binary with 13 tests until the source
was touched, so verify the 11 mascot tests really ran). PASS with findings 4–5.

### Memory, Bounds & Secrets
Pointer history ≤ 32 / 1.5 s; queue cap 32; keep-out ≤ 4; every loop carries a bound comment;
`step()` loop ≤ 2 passes; no network, sound, file write or process; no content in hooks. PASS.

### Supply Chain & Automation
`save.sh` adds the mascot probe; probe and bench scripts are offscreen-isolated, no `hyprctl`,
`loginctl` or audio. No dependency change. `/etc/nixos` not in the diff; walkthrough states I2
was not applied. PASS.

### Performance (E-LEY6, owner host, `--window`, over eyes off 0.2 %)
Band +2.6 % (budget +3 %, PR A measured +0.6 %), resting +1.0 % (≤ 1.5 %), walking **+5.7 %
(≤ 5 %)**, airborne +9.9 % (≤ 15 %). Walking misses by 14 % (finding 1). The band figure is inside
budget but four times PR A's figure in the default always-on state (finding 2).

### English-Only Policy
All new text is English. PASS.

## 4. Detailed Findings & Action Items

1. **[MAJOR]** `packaging/quickshell/SoosLockEyes/core/stagepaint.mjs:39` (`ACTIVE_PAINT_MS = 66`)
   with `AI/architect_spec_lock_eyes_mascot.md:792` — E-LEY6 walking +5.7 % exceeds the +5 %
   budget that §9.4 makes the merge gate; §9.4 says "A miss: lower the rate … then re-measure".
   Lower the floor-state paint rate (for example ~80 ms, ≈ 12.5 fps, still inside R6 ≤ 15 fps)
   or coarsen its coalescing, and re-measure on the host; or obtain and record an explicit owner
   ruling accepting the residual. It is not acceptable as an undocumented residual.
2. **[MINOR]** `Docs/LOCKSCREEN_WIDGET.md:1093-1097`, `AI/walkthroughs/424_lock_eyes_mascot_stage.md:147-156,195-206`
   — only offscreen figures are recorded; the host E-LEY6 table (band +2.6 %, resting +1.0 %,
   walking +5.7 %, airborne +9.9 %) and its verdict per budget are missing; the band rose from
   PR A's +0.6 % to +2.6 % without explanation. Record the host figures and explain the band delta.
3. **[MINOR]** `AI/reference/mascot_forms_v14.html:134,359,489,498,503` — dead `"chunky"` shape
   branches remain after the candidate entry was removed (C37: remove the tall/chunky/slim
   candidates). Drop the branches.
4. **[SUGGESTION]** `tests/lock-eyes/mascot_stage.test.mjs:300-305` — the migrated T-STAGE check
   no longer pins the §2.3 follow rule (32 px step, move only when the box leaves the square); a
   tester addendum could add it (new test, no edit of existing ones).
5. **[MINOR]** process — the Q6 test migration was applied in the developer commit `a66e9a88`
   (`perf(...)`), not in a tester commit; the walkthrough should name the three migrated
   assertions and the ruling explicitly.
6. **[MINOR]** `AI/walkthroughs/424_lock_eyes_mascot_stage.md:139-140` — the mascot probe line still
   says "the Canvas on the whole surface", stale after `a66e9a88`.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
