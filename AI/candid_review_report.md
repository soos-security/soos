# Candid Review Report

- **Date**: 2026-12-16
- **Target Branch**: `feat/lock-eyes-mascot-port`
- **Base (merge-base)**: `f20e2b0f`
- **Reviewed-Diff-Fingerprint**: `df29277caa42ba62cf268300a39203b9fcd82de980cf0b660d1f46c58c36af1a`
- **Audited Files**: `AI/architect_spec_lock_eyes_mascot.md`, `AI/walkthroughs/425_lock_eyes_mascot_port.md`,
  `Docs/LOCKSCREEN_WIDGET.md`, `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml`,
  `packaging/quickshell/SoosLockEyes/core/index.mjs`, `core/mascot.mjs`, `core/mascot_canvas.mjs`,
  `core/mascot_eyes.mjs`, `core/mascot_fast.mjs`, `core/mascot_plan.mjs`, `core/mascot_texture.mjs`,
  `core/mascot_walker.mjs`, `scripts/lock_eyes_mascot_qml_check.sh`, `scripts/lock_eyes_paint_bench.sh`,
  `scripts/uninstall.sh`, `tests/lock-eyes/mascot_port.test.mjs`

## 1. Executive Summary

The branch ports the reference mockup's padlock companion (`Walker`, eye model) onto the lock
screen, drawn by a GPU dot renderer (pooled QtQuick `Image` items, a `Shape` plate, `Text` "z"s)
instead of the Canvas, and draws a resting companion only on visible changes. The diff is
confined to the opt-in lock-eyes QML/JS module, its docs, two dev scripts and the uninstaller's
core file list. No Rust, PAM, daemon, IPC or packaging security surface changes. Owner rulings
(CPU budgets walking <= 27 %, airborne <= 34 %, free run <= 28 %, resting ~5 %; near-verbatim
mockup port; B1a unused paths kept) are taken as given. No blocking finding.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Test files touched: `tests/lock-eyes/mascot_port.test.mjs` only, status **A** (added).
  `git diff --name-status origin/main..HEAD -- tests/` lists that single added file.
- Removed or changed assertions (`^-` with assert/test): none.
- New escape hatches (`ignore`, `should_panic`, tolerance): none.
- Inline test modules: none (no Rust).
- `scripts/lock_eyes_mascot_qml_check.sh` (the offscreen probe) changes its ready condition from
  the B1a stage walker to the ported companion (`portOut`, `stagePaints > 0`, more than 100 dots
  shown, walker on the floor, no fault). This is a re-targeting to the new renderer, not a
  weakening: the companion that runs is now the ported one, and the new condition is at least as
  strict (it requires visible dots).

New tests (13) cover the recording shim, planner slots, plate cut, PNG texture validity, fast
rasteriser equivalence with the mockup's, brain library, home return, determinism (same seed
same frames, other seed differs), fuzzing (no throw, no fault, walker on surface), keep-out (no
dot, glyph or plate on a rectangle; floor under one left within 3 s), pool caps per density,
limb rules and resting draw discipline. Each can fail against a plausible wrong implementation.

Runs: `nix develop --command scripts/lock_eyes_tests.sh` -> 215 pass, 0 fail.
`cargo test --locked -p soos-invariants lock_eyes` -> 25 passed, 0 failed.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Fall hand-off: `LockEyesEyes.qml:303` takes the band's fall request before `stageTick`; when
  `mascotStart` refuses (reduced motion, faulted, already out) the request is consumed and the
  band stays on the notch. With reduced motion no fall is the expected outcome. PASS.
- Return home: `mascotTick` returns "home" when the walker is removed; the QML clears `portOut`
  and hides every pool; the watchdog (`reportMascotCost`: 5 slow frames cap at 15 fps, 5 more
  send it home) goes through `mascotActive` false -> same path. PASS.
- Pointer routing: while out, events go only to the companion (`mascotEvents`), the stage gets
  none; the hit rect becomes the whole surface only while held (so a drag can follow), else the
  clamped body box. `mascotAccepts` swallows exceptions to false. PASS.
- Keep-out: dots (per-dot test when the group box meets a rectangle), glyph boxes and plate
  pieces are cut against the validated rectangles (max 4, central fallback); walk targets are
  clamped to the current free span, a walker standing in one walks/runs out, home when no floor
  is free. Tested by T-PORT-KEEPOUT. PASS.
- uninstall.sh: `LOCK_EYES_CORE_FILES` now lists exactly the 26 files present in `core/`
  (seven new `mascot*.mjs` added). PASS.

### PAM Concurrency & Deadlines
- Not touched: no change under `crates/`. PASS (N/A).

### Panic Safety & Fail-Closed (lock-screen safety)
- Every core entry (`mascotStart`, `mascotTick`) runs under try/catch, faults the companion and
  always resets the seeded RNG in `finally`; the QML `step()` calls them inside its existing
  try/catch, and a faulted companion calls `root.fault()` which hides the module for the rest of
  the lock. Pool creation (`scene` `Component.onCompleted`) is wrapped and faults on error.
- No focus, `Keys`, `forceActiveFocus`, audio, network, `Process` or file write in the added
  QML/JS (grep of the patch). The `MouseArea` keeps `preventStealing: false` and only accepts
  presses on the companion. PASS.
- Bounded loops: sub-steps <= 3 x 50 ms with the step clamped to 100 ms; events <= 64; pointer
  history <= 64; walk target retries <= 20; pool slots <= each pool's cap; recorder caps
  (16,000 dots, 512 groups, 8 polygons, 16 texts, 256 polygon points); slot hash tables sized
  from caps. See the angle-wrap SUGGESTION for loops inherited from the mockup. PASS.
- Non-finite walker state throws -> fault. Determinism: `Math.random`/`performance.now` replaced
  by the seeded stream and the injected step time (T-PORT-DETERMINISM, LEY15 static checks). PASS.

### Test Integrity & Anti-Weakening
- Only an added test file under `tests/`; no existing test edited. PASS.

### Memory, Bounds & Secrets
- Item pools: `Image` items created lazily, never beyond `Core.POOLS[p].cap`, reused across frames
  and only hidden on home/rebuild (no churn). Dot texture is a generated in-memory PNG data URL
  per colour, built once. No secrets, frames or credentials involved; the companion reads only
  the band's mood and wrong-password streak count (no password content). PASS.

### Supply Chain & Automation
- `scripts/lock_eyes_paint_bench.sh`: the new Hyprland block runs only for `--window` (not
  offscreen) and dispatches `setfloating`, `pin`, `resizewindowpixel`, `movewindowpixel` only on
  the address of the client titled "soos mascot paint bench" (its own window), never the focused
  one. See the MINOR finding. No dependency, CI or hook change. PASS.

### English-Only Policy
- No non-ASCII French text in the patch; comments, docs and walkthrough are English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/lock_eyes_paint_bench.sh:381` and `:391` — under `set -euo pipefail`, a
  failing `hyprctl` or the Python one-liner (e.g. no monitor reported as focused -> `IndexError`)
  aborts the script while the backgrounded `timeout quickshell` keeps the bench window open for
  up to `6 * mode_s + 30` s. Suggest `|| true` on both substitutions (and skip the move when
  `at` is empty). Dev-only script; non-blocking.
- **[SUGGESTION]** `scripts/lock_eyes_paint_bench.sh:381` — the window is found by title only;
  a second concurrent bench (or any window with the same title) could be the one moved. Matching
  also on the quickshell PID (`c['pid']`) would make "only its own window" strict.
- **[SUGGESTION]** `packaging/quickshell/SoosLockEyes/core/mascot_walker.mjs:1556` — the
  mockup's angle-wrap `while` loops are bounded only by `|rot - D.rot| / 2*pi`; the display
  spring snaps `D.rot` in airborne states so the gap stays small, and non-finite values exit at
  once, but a huge finite `rot` (beyond ~1e16) would not change under `-= 2*pi`. Unreachable with
  the clamped steps today; an iteration cap (or an `atan2`-based wrap) would make the bound
  explicit if this code is ever touched.
- **[SUGGESTION]** `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml:303` — the fall request is
  consumed even when `mascotStart` refuses; harmless now (reduced motion keeps the notch), worth
  a one-line comment so a later change does not expect the stage to still see it.

## 4b. Delta Re-Review (8d2089d3..d52c4e69)

- `core/mascot_walker.mjs:1556`: `if (!(Math.abs(tr - D.rot) < 1e6)) tr = D.rot;` before the
  wrap loops. NaN, infinite or huge gaps fall back to `D.rot`; a NaN `D.rot` makes both loop
  conditions false at once; otherwise each loop runs at most about 1e6 / (2*pi) times, in
  practice once or twice. Mockup behaviour is unchanged for every reachable angle. The angle-wrap
  SUGGESTION above is RESOLVED.
- `scripts/lock_eyes_paint_bench.sh:381-395`: `|| addr=""` and `|| at=""` on the substitutions,
  `|| true` on every `hyprctl dispatch`, and the move is skipped when `at` is empty. A failing
  hyprctl or python no longer aborts the script with the window left open. The MINOR above is
  RESOLVED. The dispatches still target only the bench window's address. `bash -n` passes.
- `scripts/lock_eyes_tests.sh` after the delta: 215 pass, 0 fail. No test file touched.
- The title-only window match and the fall-request comment remain open SUGGESTIONS (non-blocking).

## 5. Final Verdict

**VERDICT: APPROVED**
