# Candid Review Report

- **Date**: 2026-12-24
- **Target Branch**: `fix/gnome-lock-card-position`
- **Base (merge-base)**: `de257372`
- **Reviewed-Diff-Fingerprint**: `191135a15e1f1887fdb77477efa2f46e3ccd4d31af209c88efd51359bc3261b2`
- **Audited Files**: `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_lockscreen_gnome.md`, `AI/walkthroughs/478_gnome_lock_card_position.md` (new), `Docs/LOCKSCREEN_WIDGET.md`, `packaging/gnome-shell/soos-lockscreen@soos/extension.js`, `tests/invariants/src/lockscreen_gnome_contract.rs`

## 1. Executive Summary

This is a re-review after the branch's single commit was rebased onto `origin/main` at
`de257372`. The rebase changed only context lines (the fingerprint includes them), so the earlier
report no longer matched. This review was done again from the raw patch
(`target/candid_diff.patch`, 203 lines, six files) and the code around each hunk, without relying
on the earlier verdict.

The production change is one property, `y_expand: true`, on the `column` actor of `_buildCard()`
in the GNOME Shell extension, plus a one-line comment. The column is the only child of a frame
laid out by `Clutter.BinLayout` and constrained to the primary monitor. `BinLayout` applies a
child's `y_align` only when the child expands on that axis, otherwise it centres it, so the old
`y_align: START` was ignored and the card was drawn in the middle of the screen. With
`y_expand: true` the column is placed at its natural height at the top edge, and the 48 px CSS
`margin-top` of `.soos-lock-card` puts the card below the top panel. The diagnosis matches Clutter's
allocation rules, and the fix is the smallest one possible. The new contract LKG16, the spec
amendment, the matrix row, the troubleshooting row and walkthrough 478 are consistent with each
other and with the code. No finding blocks the merge.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `tests/invariants/src/lockscreen_gnome_contract.rs` only.
- Removed or changed checks (`^-` lines with `assert`, `#[test]`, `proptest!`, `should_panic`):
  **none**. The only removed line in the file is the module doc comment (line 3 of the file):
  `//! LKG1–LKG8; the remote camera view line of GitHub #763: LKG12–LKG13).` becomes
  `//! LKG1–LKG8; the remote camera view line of GitHub #763: LKG12–LKG13; the card position: LKG16).`
  This is a `//!` documentation comment listing the matrix rows that the module covers. It holds
  no assertion and no code, so changing it cannot weaken any test. It is a legitimate edit that
  adds the new row to the list, and no existing test was modified, weakened or deleted.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, `tolerance`, `epsilon`): none.
- Inline test modules (`mod tests`): none touched.
- Added: `test_lkg16_card_is_anchored_to_the_top_of_the_monitor` (32 lines, appended at the end of
  the file). It asserts that the frame uses `Clutter.BinLayout`, that `frame.add_child(` occurs
  exactly once and adds `column`, that the column body has `y_align: Clutter.ActorAlign.START,` and
  `y_expand: true,`, that `.soos-lock-card` keeps `margin-top:48px`, and that the matrix has an
  `| LKG16 |` row.

## 3. Deep Reasoning Audit

### Logic & Architecture

- *Does `y_expand` really change the allocation?* Clutter's `BinLayout` allocates each child the
  full container box, then `clutter_actor_allocate_align_fill` applies the alignment only on an
  axis where the actor needs to expand; without it the child is centred. With `y_expand: true` and
  `y_align: START`, the column keeps its natural height and is placed at y = 0 of the frame. The
  walkthrough's measurement in a headless GNOME Shell 46.0 (card 791 to 48) agrees. PASS.
- *Side effects of the expand flag spreading to parents:* `needs_expand` spreads up to `frame`,
  but `frame` sits in `screenShieldGroup` with its size set by `MonitorConstraint({primary: true})`,
  so the flag changes nothing there. The frame still covers exactly the primary monitor (walkthrough:
  0 to 1600 before and after). PASS.
- *Horizontal axis:* `x_align: CENTER` without `x_expand` falls back to centring, which is the
  wanted result. The spec amendment says so explicitly. PASS.
- *Remote view line and shake:* the column still holds `card` then `remoteLabel` (LKG12 asserts
  this). Only the column moves, and the shake still moves only the card (`column.ease(` stays
  absent, asserted by the existing LKG12 test). PASS.
- *Scope:* one property and one comment in production. No new signal, timer, process, file or log
  line. S1 to S9 of the spec are unaffected. PASS.
- *Traceability:* LKG16 is a new id (LKG15 was the last), present in the matrix and in spec §6.
  Walkthrough 478 does not collide with any walkthrough on `origin/main` (number 477 is absent
  there, presumably taken by another branch; a gap is harmless). Spec section §4.3 "Actor" exists
  and holds the amendment. PASS.

### PAM Concurrency & Deadlines

Not touched: the diff has no Rust production code, nothing under `crates/pam`, the daemon or the
protocol. The extension's process bridge to `soos-lockstatus` is unchanged. PASS (N/A).

### Panic Safety & Fail-Closed

- The changed JS runs inside `_buildCard()`, which is called inside the existing `try`/`catch` of
  the session-mode handler; on an exception that handler logs a fixed warning and calls
  `_stopAll()`, leaving the stock unlock dialog. Adding a constructor property cannot add a new
  failure path. `y_expand` exists on `Clutter.Actor` for every GNOME version listed in
  `metadata.json`. PASS.
- The column stays `reactive: false`, `can_focus: false`, `track_hover: false`: even now that it is
  allocated at the top, it takes no input and cannot block the password prompt. PASS.
- The `unwrap`/`expect`/`panic!` in the new test are in test-only code of `soos-invariants`, the
  pattern used throughout that file. PASS.

### Test Integrity & Anti-Weakening

- *Can LKG16 fail against a plausible wrong implementation?* Yes. Removing `y_expand: true` from
  the column fails it with the message "a BinLayout child without y_expand is centred". Putting
  `y_expand` on the card instead of the column also fails it, because the `actor("column")` slice
  ends at the column's closing `\n        });`. A second child added to the frame fails it through
  the `frame.add_child(` count. Removing the 48 px margin fails it too.
- *False pass through the comment?* `js_code()` strips `/* */` comments before `method_body`, so the
  new comment cannot satisfy the check. The comment's text does not contain `y_expand: true,`
  anyway. PASS.
- *Limit:* the contract is static, which is unavoidable because CI has no gnome-shell. The real
  rendering stays covered by the owner hardware row LKG9 (pending), which the walkthrough states.
- The one changed line in the existing file is a doc comment, as described in §2. No test was
  weakened. PASS.

### Memory, Bounds & Secrets

No allocation, file, permission, log line or secret handling changes. The troubleshooting row
gives no sensitive data. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or `.githooks/` change. PASS (N/A).

### English-Only Policy

All added text (JS comment, Rust doc comment and messages, spec, matrix, docs, walkthrough) is in
English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `AI/walkthroughs/478_gnome_lock_card_position.md` §8 — the measurement covers
  GNOME 46 only; the walkthrough already lists GNOME 45 and 47 to 51 as not measured. The `BinLayout`
  alignment rule has not changed across those versions, so no action is required before the merge.
  LKG9 on the owner's machine remains the real-shell confirmation.

No CRITICAL, MAJOR or MINOR finding.

## 5. Final Verdict

**VERDICT: APPROVED**
