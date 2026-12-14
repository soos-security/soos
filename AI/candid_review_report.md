# Candid Review Report

- **Date**: 2026-12-14
- **Target Branch**: `feat/lock-eyes-companion` (HEAD `87820673`, re-review after `c6ea62cf`)
- **Base (merge-base)**: `6d691b4e`
- **Reviewed-Diff-Fingerprint**: `2916d98cf6fe7eea79e795ccfcd14762e9712b375ae7e689dc10ff93347ed6a6`
- **Audited Files**: every file of `target/candid_diff.patch`. The first review covered the 82
  files of PR A (`crates/lock-eyes/**`, the `crates/lockstatus` and `crates/gui` changes,
  `packaging/quickshell/SoosLockEyes/**`, `tests/lock-eyes/*.mjs`, the invariants, scripts, CI,
  packaging and docs). This re-review adds the files changed by `87820673`:
  - `packaging/quickshell/SoosLockEyes/{LockEyesEyes.qml,LockEyesFeed.qml,core/feed.mjs,core/index.mjs,core/painter.mjs}`
  - `crates/gui/src/{app.rs,app/capture.rs,lock_eyes_switch.rs}`, `crates/gui/tests/lock_eyes_row_tests.rs`
  - `tests/lock-eyes/review_fixes.test.mjs`
  - `Docs/{LOCKSCREEN_WIDGET,GUI_APPLICATION}.md`, `AI/walkthroughs/423_lock_eyes_band.md`

## 1. Executive Summary

This re-review covers the whole raw diff of PR A (GitHub #840) after the fix commit `87820673`.
Every finding of the first review (`c6ea62cf`, CHANGES_REQUESTED) is fixed in production code:

- the QML now acts on the core's watchdog fault;
- the per-frame arrays are reused;
- the docs describe a helper that cannot start correctly;
- the feed back-off resets on any valid line;
- the GUI row says when quickshell is missing.

The new tests are meaningful. No existing test was edited beyond the three audit-allowed edits.
No CRITICAL or MAJOR finding remains. The E-LEY3 CPU host check (LEY18) is still pending with the
owner and is the merge gate of C30.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Removed or changed assertions in the frozen patch: **none**.
- New escape hatches (`#[ignore]`, `should_panic`, `tolerance`, `epsilon`): **none**.
- `mod tests` hunks: **none**.
- `git diff d6809c87 HEAD -- crates/*/tests tests/invariants tests/lock-eyes`:
  - The three audit-allowed edits: the LKA12 `soos-lock-eyes` dependency, the SPL13 skip line
    for `crates/lock-eyes/Cargo.toml`, and the forbid-unsafe registration of `lock-eyes`.
  - Plus the new file `tests/lock-eyes/review_fixes.test.mjs`.
  - `crates/gui/tests/lock_eyes_row_tests.rs` is also new.
  - Nothing else was touched.
- New tests:
  - `review_fixes.test.mjs` would fail against the old code:
    - `Core.faulted` was missing;
    - no fault check in `step()` or `onPaint`;
    - new arrays were allocated per frame;
    - the back-off reset was limited to `eyes > 0`.
  - The source-order checks pin the fault check after `Core.tick` and before `Core.frame`, and
    after `Core.reportFrameCost`.
  - `lock_eyes_row_tests.rs` covers `quickshell_on_path`:
    - found across several `PATH` entries;
    - not found for no `PATH`, a non-executable file, a directory, a relative entry, or an empty
      value;
    - pins the fixed note text.

## 3. Deep Reasoning Audit

### Logic & Architecture

**Finding 1 (watchdog): FIXED.**
- `step()` checks `Core.faulted` after `Core.tick` and calls `root.fault()` before any
  `Core.frame`. `onPaint` checks it after `reportFrameCost`.
- `fault()` sets `ctrl = null`. That stops both timers, hides the band (`visible` needs `ctrl`)
  and turns `nudge()` into a no-op.
- Scenario tried: ten slow frames, then keystrokes and pointer moves. There is no further step
  or repaint. **PASS.**

**Finding 2 (allocations): FIXED.**
- `cls` and `glow` come from per-controller buffers, with separate sets for frames with and
  without effects, so the T-SCAN comparison does not alias. The painter reuses `fr.bucket`.
- `glow` is now written for every index, so a reused buffer never keeps stale values.
- The QML's `lastFrame` aliases the live buffers, but it is painted right after each step, so
  this is harmless. **PASS.**

**Finding 3 (docs, helper that cannot start): FIXED.** §14.5, the GUI doc and walkthrough 423
describe the no-retry behaviour. The developer's choice (run the helper from `PATH`, eyes stay
off when it is missing) is accepted.

**Suggestion 5 (back-off): FIXED.** `validFeedLine` shares `parseChecked` with
`parseFeedLine`, so there is one source of the rules, and any valid line resets the back-off.

**Suggestion 6 (GUI row): ADDRESSED.**
- `quickshell_on_path` reads metadata only: at most 64 entries, absolute entries only, no
  program run.
- It runs once per feature refresh, never per frame.
- Without quickshell the row shows a fixed weak note and keeps the switch.
- The row stays under the intruder row (developer choice, accepted).

**Unchanged parts:** `watch_with_eyes` (no daemon poll while off, bounded wake), plain `--watch`
byte for byte, the setting reader and writer, and the bounded core. All re-checked. **PASS.**

### PAM Concurrency & Deadlines
- `crates/pam` is not touched. **N/A.**

### Panic Safety & Fail-Closed
- No `unwrap` or `expect` in the new production Rust.
- The new QML paths fail closed to `fault()`, and every error leads to the eyes being off.
  **PASS.**

### Test Integrity & Anti-Weakening
- Test edits: see section 2.
- Runs:
  - `scripts/lock_eyes_tests.sh`: 120/120 pass.
  - `cargo test -p soos-lock-eyes -p soos-lockstatus`: green in the first review; this fix does
    not touch those crates.
  - `cargo clippy -p soos-gui --all-features --tests -D warnings`: clean.
- The GUI test binaries could not be linked in this sandbox: the `ort-sys` link against ONNX
  Runtime fails because of the environment, not this change. CI runs them.
- The QML probe was skipped: quickshell is not on `PATH` here (E-LEY0 is pending with the
  owner). **PASS.**

### Memory, Bounds & Secrets
- Per-frame garbage is removed.
- The `PATH` scan is bounded, and the note is fixed ASCII with no path. **PASS.**

### Supply Chain & Automation
- No new dependency, and no CI or script change in the fix. **PASS.**

### English-Only Policy
- **PASS.**

## 4. Detailed Findings & Action Items

- **[NOTE]** `AI/VERIFICATION_MATRIX.md` LEY18: the E-LEY3 CPU host check is the merge gate of
  PR A (C30) and is still pending with the owner. It must be recorded before the merge. This is
  not a code defect.
- **[NOTE]** Host checks E-LEY0, E-LEY1, E-LEY2 and E-LEY4 (LEY0, LEY17, LEY19) are still
  pending with the owner.
- **[SUGGESTION]** `crates/gui/src/lock_eyes_switch.rs` (`quickshell_on_path`): a quickshell
  started by a systemd user unit from a store path may not be on the GUI's `PATH`. The note is
  only advisory and the switch stays usable, so nothing breaks.

## 5. Final Verdict

**VERDICT: APPROVED**
