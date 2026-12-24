# Candid Review Report

- **Date**: 2026-12-24
- **Target Branch**: `fix/gnome-lock-card-position`
- **Base (merge-base)**: `bd01204a`
- **Reviewed-Diff-Fingerprint**: `a97a95473ebfab7bd274232dc00b656286e6ea30bf682ebae2c237cdf6908349`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_lockscreen_gnome.md`, `AI/walkthroughs/478_gnome_lock_card_position.md` (new), `Docs/LOCKSCREEN_WIDGET.md`, `packaging/gnome-shell/soos-lockscreen@soos/extension.js`, `tests/invariants/src/lockscreen_gnome_contract.rs`

## 1. Executive Summary

The production change is one property, `y_expand: true`, on the column that holds the GNOME
lock-screen card, plus its comment. The reviewer measured the old and the new `_buildCard()` in a
separate headless GNOME Shell 46.0 (private buses, own home, session never locked): the card moves
from y = 791 to y = 48. The root cause and the fix are correct. Nothing blocks the merge.

This is the second pass. Since the first one (fingerprint `0c2a70c3...`), only
`AI/architect_spec_lockscreen_gnome.md` and `AI/walkthroughs/478_gnome_lock_card_position.md`
changed; the other four files are byte-identical in the patch, so the measurement still applies.
Both findings of the first pass are corrected: the spec now says that the column keeps its natural
height, and the walkthrough gives the card position with and without the remote view line.

Not run by the reviewer: `cargo`. The author's logs were read instead. `inv.log` (umask 002): 1680
passed, 7 failed, with LKG16 and every other `lockscreen_gnome_contract` test passing. `re_022.log`
(umask 022): the same 7 pass. No log shows the whole suite green in one run, and clippy evidence was
not available; the `save.sh` gate and CI have to give both. GNOME 45 and 47 to 51, and the real lock
screen, were not checked.

## 2. Test Changes

Mechanical listing from the frozen patch:

- Removed or changed assertions: none.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline test modules touched: none.
- Test files touched: `tests/invariants/src/lockscreen_gnome_contract.rs`, with one new test,
  `test_lkg16_card_is_anchored_to_the_top_of_the_monitor`, and one extended module comment.

## 3. Deep Reasoning Audit

### Logic & Architecture

Reviewer's measurement, 2560x1600 virtual monitor, `x,y width x height`:

| Case | Frame | Column | Card | Remote view line |
|---|---|---|---|---|
| Old | 0,0 2560x1600 | 1247,743 66x114 | 1247,791 66x66 | hidden |
| Old, line shown | 0,0 2560x1600 | 1184,720 192x160 | 1247,768 66x66 | 1184,842 192x38 |
| New | 0,0 2560x1600 | 1247,0 66x114 | 1247,48 66x66 | hidden |
| New, line shown | 0,0 2560x1600 | 1184,0 192x160 | 1247,48 66x66 | 1184,122 192x38 |

- Expand flag propagating to the frame and changing its size: the frame is unchanged, because
  `MonitorConstraint` sets its box. PASS.
- Overlap with the top panel (0 to 32) or with the prompt stack: `UnlockDialogLayout` puts the stack
  at a third of the height, or higher when notifications need the room; the card ends at 114. PASS.
- Horizontal centring without `x_expand`: unchanged. PASS.
- The remote view line appearing: it no longer moves the card (791 to 768 before, 48 in both cases
  now). PASS.
- Description of the column's size in the spec and walkthrough: corrected, and it matches the
  measurement. PASS.

### PAM Concurrency & Deadlines

No PAM, daemon, protocol or `soos-lockstatus` file is in the diff. PASS.

### Panic Safety & Fail-Closed

No Rust production code. An exception in `_buildCard()` is still caught by `_sync()`, which removes
the card and leaves the stock dialog. No unlock path is added. PASS.

### Test Integrity & Anti-Weakening

- Removing `y_expand: true`, or setting it to false, fails LKG16; the base file has no `y_expand`
  at all, so the test is red without the fix. PASS.
- Setting it on the card instead of the column fails, since the test reads the column's block. PASS.
- Quoting it only in a comment fails, since `js_code()` removes comments. PASS.
- The 7 failures under umask 002 are not caused by this diff: they are in the installer and setup
  suites, whose files and scripts it does not touch, and all 7 pass under umask 022. No test was
  changed to hide them. PASS, with FINDING 1 on the wording.
- The test is static and does not prove pixels; the matrix says so and LKG9 stays pending. PASS.

### Memory, Bounds & Secrets

No allocation, log line, process, signal or file access is added. The frame, column and card stay
`reactive: false`, so the pointer still reaches the password prompt. PASS.

### Supply Chain & Automation

No dependency, workflow, script or hook change. `scripts/install.sh` already copies `extension.js`,
so the "update soos" advice in the troubleshooting row is right. PASS.

### English-Only Policy

All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `AI/walkthroughs/478_gnome_lock_card_position.md:67` — the note blames only "mode 775
  directories". Files are involved too: `test_set52_...` differs on `etc/soos/daemon.toml` (mode 664
  against 644), and `test_rh8_...` rejects a group-writable `config.toml`. "Group-writable files and
  directories" would be exact. The conclusion (umask 022 is needed) is supported by the logs.
- **[SUGGESTION]** `scripts/install.sh:963` (existing code, outside this diff) — `test_lki3_...` fails
  because `ensure_dir ... owned` changes the mode of an existing extension directory to 755 and the
  rollback does not restore it. Harmless here, but worth its own issue, as the test expects the stage
  to be left exactly as it was.

## 5. Final Verdict

**VERDICT: APPROVED**
