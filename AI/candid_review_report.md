# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `feat/lockscreen-blink-prompt`
- **Base (merge-base)**: `f488559d` (rebased; `git range-diff c0b535b9..48dd43e3 f488559d..d3f57d55` reports the commit identical, `=`)
- **Reviewed-Diff-Fingerprint**: `f14ccd8c5b3ab1e5318bbb9bb1d42c898f6eb122af6e1c9cf947d79ee24c8d0e`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/454_lockscreen_blink_prompt.md`, `Docs/LOCKSCREEN_WIDGET.md`, `packaging/gnome-shell/soos-lockscreen@soos/extension.js`, `packaging/gnome-shell/soos-lockscreen@soos/stylesheet.css`, `packaging/kde/org.soos.lockscreen/contents/ui/SoosCard.qml`, `packaging/kde/org.soos.lockscreen/contents/ui/SoosFeed.qml`, `packaging/kde/org.soos.lockscreen/contents/ui/once.js`, `tests/invariants/src/lockscreen_gnome_contract.rs`, `tests/invariants/src/lockscreen_kde_contract.rs`

## 1. Executive Summary

The KDE wallpaper plugin and the GNOME Shell extension now show the opt-in double-blink prompt
(GitHub #680, owner decision 2026-12-19) as its own state `awaiting_intent` with the words
"Blink twice to unlock", the bright (PALE) ring and the turning star of Scanning, instead of
drawing it as Scanning. The wire strings match the bridge exactly; both parsers stay strict; no
Rust crate, PAM, daemon, protocol or `soos-lockstatus` code changes. No CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing (`target/candid_diff.patch`): only `tests/invariants/src/lockscreen_gnome_contract.rs`
and `tests/invariants/src/lockscreen_kde_contract.rs` touched; no `#[ignore]`, `should_panic`,
tolerance or inline test module change. Removed/changed checks:

- LKG5 (`const STATES = [...]` three → four; quoted states `3` → `4`; label list gains
  `'Blink twice to unlock'`): exact-string assertions replaced by the exact new string; the
  forbidden-word list is unchanged. Required by the owner decision; not weaker.
- LKG8: one more required stylesheet selector (`.soos-lock-ring.soos-awaiting-intent`). Stronger.
- LKG13: one more valid `awaiting_intent` line expected to parse; every previously rejected line
  still expected `null`. Stronger.
- LKK5 (`STATE_NAMES` three → four; `words` map gains the prompt; new assertion that
  `case "Blink twice to unlock":` returns `"awaiting_intent"`; node reader: the prompt now yields
  `awaiting_intent` instead of `scanning`, plus a new `Blink twice to unlock  Remote camera view`
  case). The old expectation encoded the superseded "drawn as Scanning" decision; the migration is
  required and the malformed/oversized/non-string cases still read Idle.
- LKK6 (`if (shown === "scanning" && !reducedMotion)` → `pending` property, asserted exactly with
  its two-state definition, plus `if (pending && !reducedMotion) {`). Same reduced-motion guard,
  pinned at least as tightly.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Wire text: `crates/lockstatus/src/format.rs:25` `AWAITING_INTENT_TEXT = "Blink twice to unlock"`
  equals the `once.js` case string; `format.rs:98` JSON state `"awaiting_intent"` equals the GNOME
  `STATES` entry. Combined form `Blink twice to unlock  Remote camera view` is 41 chars, under
  `MAX_OUTPUT_CHARS = 64`, and is parsed (node test). PASS.
- `SoosFeed.qml:45` still filters through `Once.STATE_NAMES`, now containing the new name. PASS.
- Transitions scanning ↔ awaiting_intent: KDE `pending` stays true, `onShownChanged` resets
  `turnsLeft` to the bounded `pendingTurns`; GNOME `_startTurning` stays bounded by
  `PENDING_LOOP_MAX_MS` and `SCAN_MAX_AGE_MS`. Not recognized shake path untouched. PASS.
- `available:false` still presented as Idle (`present()` unchanged). PASS.

### PAM Concurrency & Deadlines
No `crates/pam` change; LKG7/LKK9 change-set guards pass. PASS.

### Panic Safety & Fail-Closed
Unknown lines still rejected: GNOME `parseLine` requires the exact key set and a state in
`STATES`; KDE `scanState` default returns `null` → Idle. Crash guard (`main.qml` single `Loader`)
untouched; LKK2 passes. The widgets still have no unlock path. PASS.

### Test Integrity & Anti-Weakening
See section 2. `cargo test -p soos-invariants --lib -- lkk lkg`: 28 passed (node v20 present, so
the LKG13/LKK5 node runs executed); `scripts/kde_lockscreen_qml_check.sh`: qmllint ok, offscreen
probe ok. PASS.

### Memory, Bounds & Secrets
Bounds unchanged (256-byte lines, 64-char output). The only new on-screen datum is a fixed prompt
string the bridge already emits and the swaylock/hyprlock adapters already show; it reveals only
that the gesture is configured, which the owner decision accepts. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. PASS.

### English-Only Policy
All added text is English; no non-ASCII French characters in the diff. ADR title unique (no duplicated
ADR title remains in `AI/DECISIONS.md` after #878); no duplicated matrix ID; walkthrough 454
unique. `cargo fmt --check` clean. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `tests/invariants/src/lockscreen_gnome_contract.rs:320` and
  `tests/invariants/src/lockscreen_kde_contract.rs:325` — function names
  `test_lkg5_three_states_four_fields_bounded_lines` / `test_lkk5_closed_vocabulary_and_three_states`
  still say "three states". Cosmetic; renaming is optional (matrix rows reference `test_lkg5_*`).
- **[MINOR]** `packaging/kde/org.soos.lockscreen/contents/ui/SoosCard.qml:7` — the rewrapped header
  comment line exceeds the surrounding ~100-column wrap. Cosmetic.
- **[SUGGESTION]** `scripts/kde_lockscreen_qml_check.sh` offscreen probe only renders
  `Scanning  Remote camera view`; a probe of the prompt words would cover the QML `words` lookup at
  runtime (today covered statically by LKK5 and by hardware row LKK15).

## 5. Final Verdict

**VERDICT: APPROVED**
