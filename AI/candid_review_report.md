# Candid Review Report

- **Date**: 2026-12-16
- **Target Branch**: `feat/lock-eyes-mascot`
- **Base (merge-base)**: `5c623f42`
- **Reviewed-Diff-Fingerprint**: `6800e536bdfd5ec3683ec5e0622bd5737e0448fb95e623941ce5331549eb9864`
- **Audited Files**: AI/BACKLOG.md AI/DECISIONS.md AI/VERIFICATION_MATRIX.md AI/architect_spec_lock_eyes.md AI/architect_spec_lock_eyes_mascot.md AI/auditor_constraints_lock_eyes_b1a.md AI/candid_review_report.md AI/plan_evaluator_report.md AI/reference/lock_eyes_mascot_v27.html AI/reference/mascot_forms_v14.html AI/tester_contract_lock_eyes_b1a.md AI/walkthroughs/424_lock_eyes_mascot_stage.md Docs/LOCKSCREEN_WIDGET.md packaging/quickshell/SoosLockEyes/LockEyesEyes.qml packaging/quickshell/SoosLockEyes/core/brain.mjs packaging/quickshell/SoosLockEyes/core/constants.mjs packaging/quickshell/SoosLockEyes/core/gesture.mjs packaging/quickshell/SoosLockEyes/core/index.mjs packaging/quickshell/SoosLockEyes/core/padlock.mjs packaging/quickshell/SoosLockEyes/core/pointer.mjs packaging/quickshell/SoosLockEyes/core/shape.mjs packaging/quickshell/SoosLockEyes/core/stage.mjs packaging/quickshell/SoosLockEyes/core/stagepaint.mjs packaging/quickshell/SoosLockEyes/core/walker.mjs save.sh scripts/lock_eyes_mascot_qml_check.sh scripts/lock_eyes_paint_bench.sh tests/invariants/src/lib.rs tests/invariants/src/lock_eyes_mascot_contract.rs tests/lock-eyes/mascot_canvas.test.mjs tests/lock-eyes/mascot_flash.test.mjs tests/lock-eyes/mascot_gesture.test.mjs tests/lock-eyes/mascot_helpers.mjs tests/lock-eyes/mascot_hidpi.test.mjs tests/lock-eyes/mascot_keepout.test.mjs tests/lock-eyes/mascot_paint.test.mjs tests/lock-eyes/mascot_paint_helpers.mjs tests/lock-eyes/mascot_shape.test.mjs tests/lock-eyes/mascot_stage.test.mjs tests/lock-eyes/mascot_static.test.mjs 

## 1. Executive Summary

Second review of PRs B0 and B1a of the lock-screen mascot (GitHub #840), after the previous
CHANGES_REQUESTED review was acted on (`863628a0`) and the HiDPI host fix (`fe10ca4a`). The
focus was the device-pixel math of `core/stagepaint.mjs` (capture, blit, edgeBox), the device
grid of `core/stage.mjs` (followCanvas) and `core/walker.mjs` (pose), and the deferred Canvas
position of `LockEyesEyes.qml` (shownX/shownY from onPainted). The math is correct, no
pre-existing test was weakened, the Node suite passes (202/202, `nix develop --command
scripts/lock_eyes_tests.sh`, run by the reviewer). Two MINOR robustness findings and one
SUGGESTION, no CRITICAL or MAJOR. cargo was not run by the reviewer (another build was running);
the invariant crate diff is additions only.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Removed or changed assertion lines (`^-.*assert`): none against `origin/main`.
  `git diff origin/main...HEAD --stat -- tests/invariants tests/lock-eyes`: 13 files,
  3551 insertions, 0 deletions. `tests/invariants/src/lib.rs` only adds
  `mod lock_eyes_mascot_contract`.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none. The two "skipping" lines
  are in `scripts/lock_eyes_mascot_qml_check.sh` and `scripts/lock_eyes_paint_bench.sh` (no
  quickshell installed), host-only tools, not tests.
- Within the branch, `8d51bb66` changed two assertions of `tests/lock-eyes/mascot_stage.test.mjs`
  (T-FALL "the Canvas covers the surface", T-STAGE "companion: the whole surface"); this is the
  owner-authorized Q6 migration (spec §Q6 ruling of 2026-12-15, revision 5), scoped to exactly
  those assertions; `switches` is still counted for mode changes. Justified.
- `863628a0` adds `mascot_canvas.test.mjs`; `fe10ca4a` adds `mascot_hidpi.test.mjs` (new,
  not a migration). No existing test touched by either commit.
- `mascot_hidpi.test.mjs` fails against plausible wrong code: a logical getImageData box (non
  integer or too small at 1.6), a logical destination box (`dw !== img.width`), a pose scale not
  1/dpr, an off-grid Canvas or pose, and a read before clear after a Canvas move.

## 3. Deep Reasoning Audit

### Logic & Architecture
- capture: the read is `floor((c.x0-OX)*d)` .. `ceil((c.x0-OX+c.w)*d)` device px, and `cap`
  is that grown box back in surface px (`OX + x0/d`). blit: with R the quarter-turn rotation,
  the new transform maps sprite pixel i to `R*(k*i) + t + R*cap.x0` = `R*(cap.x0 + i/d) + t`,
  identical to the old logical mapping `R*(cap.x0 + i*cap.w/w) + t` when Qt's ratio is d, but
  1:1 in device pixels. OX cancels: cap is stored in surface px, tx subtracts the current OX.
  PASS.
- Sprite captured at one ratio and blitted at another: blit uses the sprite's own `cap.d`.
  PASS.
- followCanvas step search: at d = 1, 1.25, 1.5, 1.6, 5/3, 1.75, 1.8, 2, 2.4 the loop finds a
  32k px side that is whole in device px within k <= 5. At d = 16/15 (Hyprland scale 1.066667)
  none exists: see finding 1. Bounded loop (5 iterations). PASS otherwise.
- edgeBox margin: probe at 1.6 while walking (600 steps): halo extent e = 3.7 px, minimum
  clearance between the halo box and the Canvas edge 10.6 px; 6 Canvas moves. The 4 px
  "inside" hysteresis of followCanvas uses the bare bbox, so it covers the halo only because
  e < 4: see SUGGESTION.
- Capture-before-clear disabled for `plan.moved`: `st.moved` stays true until `stageDone`, so
  every plan computed between a move and the next paint carries `moved`. PASS.
- Pacing: `ACTIVE_PAINT_MS` 30 with a 33 ms step = every step, as the owner ruling of
  2026-12-16 requires; spec §9.4 and Docs §14.7 carry the 15 % budget; host figures +10.9 %
  walking, +10.0 % airborne. PASS.
- QML deferred position: `paintX` is latched at the start of `onPaint` from the same
  `canvasX` the painters use; `onPainted` copies it to `shownX`. A moved Canvas always yields
  a non-null plan (st.moved), so an onPaint that returns early on a null plan cannot latch a
  moved origin with stale content in companion mode. A coalesced requestPaint latches the
  latest origin with the latest plan. The hit area follows `stageHitRect` (walker logic), so it
  can lead the shown image by one frame only. Faulted: onPaint returns before latching and the
  Canvas is removed. Width/height still bind to canvasW/H immediately: see finding 2.
- Scope: matches spec revision 6 and walkthrough 424 §12; no giant mode or later-PR content.

### PAM Concurrency & Deadlines
No Rust, PAM or daemon code changed. N/A, PASS.

### Panic Safety & Fail-Closed
- Every QML handler that calls core code is wrapped in try/catch that calls `fault()` (canvas
  removed, no further frame); no exception reaches the locker. `devicePerSurfacePx` and
  `edgeBox` validate their numbers. No `while` loop in the changed core modules. PASS.
- No focus, `Keys`, `forceActiveFocus` or `Process` added; the MouseArea accepts only a press
  that `stageAccepts`, `hoverEnabled: false`, `preventStealing: false`. PASS.

### Test Integrity & Anti-Weakening
See section 2. PASS.

### Memory, Bounds & Secrets
Sprite cache bounded by MAX_SPRITES with LRU replacement; capture boxes clamped to the surface
and at least 1x1; no logging of frames or input. PASS.

### Supply Chain & Automation
`save.sh` adds the lock-eyes Node run; the two new scripts are host-only and exit cleanly
without quickshell. No dependency, workflow or deny change. PASS.

### English-Only Policy
All code, comments, docs and commit messages in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `packaging/quickshell/SoosLockEyes/core/stage.mjs:201` — on a scale with no 32k px
  side (k <= 5) whole in device pixels (Hyprland 1.066667 = 16/15), `whole(c.w)` is never true,
  so `onGrid` is permanently false and the hysteresis is bypassed: the reviewer's probe saw the
  Canvas move on 599 of 600 walking steps (6/600 at 1.6), each a whole-rectangle repaint.
  Correction: derive `onGrid` from x and y only (or from w against the fallback `stepPx`), so
  an un-gridable side still keeps the move-only-when-leaving rule.
- **[MINOR]** `packaging/quickshell/SoosLockEyes/LockEyesEyes.qml:371-376` — x/y are deferred to
  onPainted but width/height still bind to canvasW/canvasH at once, so on a companion square
  resize (or a notch <-> companion switch) the resized Canvas shows for one frame at the old
  origin. Correction: latch paintW/paintH with paintX/paintY and bind width/height to the shown
  values, or document the single-frame glitch as accepted.
- **[SUGGESTION]** `packaging/quickshell/SoosLockEyes/core/stage.mjs:208` — the 4 px "inside"
  margin uses the bare bbox, while clears and captures use `edgeBox` (halo 1 + 1.9 dr = 3.7 px
  today). The halo stays inside the Canvas only because 3.7 < 4; a larger dot radius would clip
  halos at the Canvas edge and cache a clipped sprite. Use the same edge growth in the inside
  test. Also, the doc comment at line 167 now sits above `devicePerSurfacePx` instead of
  `followCanvas`, and says "rectangle" for a square.

### Delta Re-Review (working tree after the first report)
- `core/stage.mjs` followCanvas: `stepWhole` records whether a 32k px side (k <= 5) is whole in
  device pixels; when none is, `onGrid` checks only the origin. Reviewer probe: at 16/15 the
  Canvas moves on 7 of 600 walking steps (was 599); at 1.6 still 6/600; halo clearance 10.5 px.
  Finding 1 resolved. Residual edge case (not a finding): a square clamped to a surface side
  that is not whole in device pixels would still count as off the grid; not reachable on a
  compositor whose logical size is whole in device pixels.
- `LockEyesEyes.qml`: the one-frame resize at the old origin is documented as accepted, with the
  reason (the image must be resized before it is painted). Finding 2 accepted as documented.
- Doc comment moved above followCanvas and says "square". The 4 px inside rule is kept because
  the T-CANVAS contract pins it; the SUGGESTION stays open as optional (halo 3.7 px < 4 px today).
- Node suite rerun by the reviewer on the delta: 202/202.

### Delta Re-Review 2 (commit 774138a0, uninstall list)
- `scripts/uninstall.sh` LOCK_EYES_CORE_FILES now names the 19 files present in
  `packaging/quickshell/SoosLockEyes/core/` (reviewer compared it to `ls`: equal). Removal stays
  file by file, no recursive delete, symlink guard unchanged. Install paths (PKGBUILD, RPM spec,
  nix/package.nix) copy `core/*.mjs` by glob, so they already ship the new modules.
- New invariant `test_ley32_uninstall_lists_every_core_file` compares the sorted list with the
  sorted `core/*.mjs` directory listing for exact equality: it fails on a missing or an extra
  entry. Pure addition; no existing test changed. Not run by the reviewer (cargo excluded on
  request); the author reports `cargo test -p soos-invariants -- lock_eyes lockscreen_installer`
  44/44.

## 5. Final Verdict

**VERDICT: APPROVED**
