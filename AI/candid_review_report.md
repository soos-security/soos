# Candid Review Report

- **Date**: 2026-12-26 (third review; replaces the one of `89eb5b1a…`)
- **Target Branch**: `feat/lock-designs-everywhere`
- **Base (merge-base)**: `b9847b5e`
- **Reviewed-Diff-Fingerprint**: `78fcf384aaa345976604d460bf54c751b8558f7395f701af7768d7fa3277c09c`
- **Audited Files**: every hunk of `4d56989d` (11 files) with the code around it. The rest of the branch rests on the two
  reviews of today, and the commits of `fix/logo-single-shape` and `feat/gnome-lock-designs` on their own approvals.

## 1. Executive Summary

The blocking finding is solved: the light of the QML curtain starts every change from what is on the screen, measured at
each drawn frame with both render loops. The four mutations that survived are now caught in CI. No CRITICAL or MAJOR
finding is left. Two MINOR ones remain; the first is a decision that only the owner can take, **to be answered before the
merge**: the alarm over the curtain costs more than the accepted bound.

## 2. Test Changes

- `lock_widget_vignette_tests.rs` (ITA46): the test asks `VignetteCache::for_design`, the function the widget uses, instead
  of a copy of its rule; a new test drives `vignette_work` with two buffers in turn. Stricter.
- `lock_designs_contract.rs` (LDE5): three assertions added (`level` is no binding, no `from:`, the comparison with `asked`).
- `scripts/lock_designs_qml_check.sh`: four checks of the level added.
- No assertion removed or loosened.

## 3. Deep Reasoning Audit

### Logic & Architecture
- QML curtain at each drawn frame, `basic` and `threaded`: refusal to scan (0.050, 0.050…), scan that ends in the middle of
  a wave (0.642, 0.606, 0.572… and 0.34 at rest), scan to refusal and back within 100 ms, prompt, exit: no jump, no
  flash. 30 random series of quick changes per loop: every band ends at its rest, largest step 0.10 per 16 ms → PASS.
- `calm()` twice in one change: whichever handler comes first, the last call has the new rest, since `onRestChanged` runs
  after `rest` has changed. Idle and Scanning share a rest, so there only the root handler acts, as intended → PASS.
- Creation: the bands exist before the host binds `shown`, so `itemAt()` is never null; the first level is the rest of each
  band, and a curtain loaded during a refusal ends at 0.05 with its red → PASS.
- Red of a refusal: rises and falls from where it is → PASS. When the output changes size → FINDING M2.
- Vignette, first pass skipped when the box is the whole output: `paint_widget_over` then repaints every pixel, vignette
  included, for the curtain and for a banner on a tiny output, whatever the buffer held. With a smaller box the pass runs
  when the buffer is stale; when only the output is stale the pixels are already right and only the damage is sent → PASS.
### PAM Concurrency & Deadlines
- Nothing in `crates/pam`, `crates/daemon` or `crates/protocol` changes → PASS.
### Panic Safety & Fail-Closed
- `for_design` and `vignette_work` cannot panic → PASS.
### Test Integrity & Anti-Weakening
- Mutations in a scratch copy, all caught in CI: the old comparison of the banner, `from: band.rest` put back, `over` for
  the curtain, the shown state ignored. Without the call from the root `onShownChanged` only the local probe fails.
  Wrong arguments given to `vignette_work` in `wayland.rs` are still seen by no test → PASS, with that limit.
### Memory, Bounds & Secrets
- Unchanged → PASS.
### Supply Chain & Automation
- No dependency change → PASS.
### English-Only Policy
- PASS.

## 4. Detailed Findings & Action Items

- **[MINOR] M1** `AI/DECISIONS.md:330`, `AI/VERIFICATION_MATRIX.md` (ITA47), `AI/walkthroughs/492_lock_designs_everywhere.md`
  section 6 — the figures are honest (7 to 9 % of one core for the curtain, against an accepted bound of 2 %), their status
  is not. The ADR is "Accepted" and tells the excess as settled; no file says that the owner has not agreed yet. A reader
  after the merge would take it for an owner decision. The ADR also says that the banner "still does" stay under 2 %, while
  section 4 of the page, the matrix and the walkthrough measured "about 2 %". Correction: write "awaiting the owner's
  agreement" in the ADR and in section 6 until the answer is there, and "about 2 %" for the banner.
- **[MINOR] M2** `packaging/quickshell/SoosLockDesigns/Curtain.qml:177` (older than this commit) — `Behavior on y` animates
  the red of a refusal also when the height of the output changes. Measured with an idle curtain whose window goes from 800
  to 1000 pixels: half of the red shows in the centre bands and leaves in about 260 ms, although nothing was refused. It
  can happen when a monitor changes mode while the screen is locked. Animate the share of the red (0 to 1), not `y`.

Tests run: `soos-lock-widget`, `soos-lockstatus`, `soos-lock-eyes` all pass; `soos-invariants -- lock`: 255 pass and
`test_lkg7_*` fails, as documented for the stacked branch. `cargo fmt --check` and clippy on `soos-lock-widget` and
`soos-invariants` are clean. Both QML probes pass with Qt 6.

Not checked: real Plasma 6, quickshell, swaylock-plugin or hyprlock (LDE13); the widget in a headless compositor, so the
vignette damage only by reading and by the test of `vignette_work`; the CPU figures; the full workspace gate, `cargo deny`
and package builds.

## 5. Final Verdict

**VERDICT: APPROVED**
