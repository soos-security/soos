# Candid Review Report

- **Date**: 2026-12-16
- **Target Branch**: `fix/lock-eyes-mascot-feel`
- **Base (merge-base)**: `4fc5fe85`
- **Reviewed-Diff-Fingerprint**: `63914468adcb9e376b0531c5496fc3812c5907aa0a388ca675529aed5eddd895`
- **Audited Files**: `AI/walkthroughs/427_lock_eyes_mascot_feel.md`, `Docs/LOCKSCREEN_WIDGET.md`,
  `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml`,
  `packaging/quickshell/SoosLockEyes/core/index.mjs`,
  `packaging/quickshell/SoosLockEyes/core/mascot.mjs`, `tests/lock-eyes/mascot_feel.test.mjs`

## 1. Executive Summary

Three lock-screen companion changes (GitHub #840 owner feedback): the companion is drawn whole
over the keep-out rectangles on the lock screen (`clipKeepOut: false`, scene layer at `z: 100`),
the scan look-up is bounded to 2.8 s (`LOOK_UP_MAX_MS`), and a moving companion is stepped by a
`FrameAnimation` at the display rate with a clamped frame time. Drawing over everything, the
60 Hz motion cost and the 2.8 s bound are owner rulings and are not findings. No CRITICAL or
MAJOR defect found; one SUGGESTION.

## 2. Test Changes

- `git diff origin/main..HEAD -- tests/` lists one file, status `A`:
  `tests/lock-eyes/mascot_feel.test.mjs` (T-FEEL-OVER, T-FEEL-SCAN, T-FEEL-SMOOTH, T-FEEL-QML).
- Removed or changed assertions (`^-` with `assert`/`test(`): none.
- New escape hatches (`skip`, `todo`, `.only`): none.
- The core default `clipKeepOut` stays `true` (`o.clipKeepOut !== false`), so the existing
  T-PORT-KEEPOUT contract still exercises the clipping path unchanged.
- The new file is picked up by the `tests/lock-eyes/*.test.mjs` glob of `scripts/lock_eyes_tests.sh`.

## 3. Deep Reasoning Audit

### Logic & Architecture
- FrameAnimation lifecycle: `motion.running` requires `ctrl !== null && !faulted && portOut &&
  mascotSmooth`. `fault()` and the reset path both set `mascotSmooth = false`; `mascotSmooth` is
  recomputed every step as `portOut && Core.mascotSmooth(mascot)`, which is false at rest
  (CALM_MS), when capped (CAPPED_MS) and when in (interval 0). So it stops at rest, when capped,
  when faulted and when the companion goes in. PASS.
- Timer hand-off: `frameTimer.running` gains `&& !motion.running`, so exactly one driver steps at
  a time; when motion stops the timer resumes; the `stepping`/`stepAgain` re-entrancy guard is
  unchanged. Tried: both drivers firing together -> impossible by the binding. PASS.
- dt: `Math.max(1, Math.min(100, frameTime * 1000))`, a first frame of 0 gives 1 ms, a stall gives
  100 ms (the simulation sub-steps by 50 ms). PASS (see SUGGESTION on NaN).
- Scan bound: `LockWalker.brain` clears a `lookUp` behaviour older than 2800 ms; the walker's
  `triggers` only start `lookUp` on a mood transition (`mood !== this.lastMood`), and `lastMood`
  stays "scan", so a held scan does not restart it; a new scan (mood leaves and re-enters "scan")
  does. Tried: 10-minute held scan -> covered by T-FEEL-SCAN. PASS.
- Keep-out: the behavioural keep-out (walk targets, walk-off, go home) is unchanged; only
  `planFrame` receives `[]` when `clipKeepOut` is false. Matches the documented owner ruling. PASS.

### PAM Concurrency & Deadlines
- No Rust, no PAM, no daemon change. N/A.

### Panic Safety & Fail-Closed
- `step()` still wraps the whole tick in `try { ... } catch (e) { root.fault(); break; }`; the
  FrameAnimation handler only calls `step()`. A fault hides `scene` (`visible: ... && !faulted`)
  and stops both drivers. The locker's authentication path is not touched. PASS.

### Test Integrity & Anti-Weakening
- Only an added test file; no existing assertion removed or loosened. The new tests would fail
  against plausible wrong implementations (clip still on, unbounded look-up, timer-only stepping,
  QML not wired). `nix develop --command scripts/lock_eyes_tests.sh`: 219 pass, 0 fail.
  `cargo test --locked -p soos-invariants lock_eyes`: 25 pass. PASS.

### Memory, Bounds & Secrets
- Input safety: the `z: 100` `scene` subtree holds only `Item`, `Shape` and `Image` children;
  no MouseArea, handler, `focus` or `Keys` is added, so it takes no input and presses fall through
  to the module's MouseArea (`z: 2`, left button, stage rectangle only) and to the locker. The
  `z` only orders siblings inside the module item; the locker's own password field is outside it.
  Tried: a press on the companion over the password field -> not consumed by the scene. PASS.
- No new allocation path, no logging, no frames or credentials. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. N/A.

### English-Only Policy
- Code, comments, docs, walkthrough and commit message are English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml` (FrameAnimation
  `onTriggered`) — `Math.max(1, Math.min(100, x))` propagates NaN if `frameTime` were ever
  non-finite, adding NaN to `root.elapsedMs`. Qt reports a finite `frameTime`, and `mascotTick`
  ignores a non-finite time, so this is defensive only; a `Number.isFinite` guard (fallback
  16.7 ms) would make the bound unconditional.

## 5. Final Verdict

**VERDICT: APPROVED**
