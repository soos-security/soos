# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/gnome-remote-view-line`
- **Base (merge-base)**: `9fafc088` (origin/main after #795)
- **Reviewed-Diff-Fingerprint**: `536e0a06dc6f6f4c91448c36abb2e366245fde63f9b3e7942352f32e5a68b28b`
- **Audited Files**:
  - `AI/DECISIONS.md`
  - `AI/VERIFICATION_MATRIX.md`
  - `AI/architect_spec_gnome_remote_view_line.md`
  - `AI/walkthroughs/391_gnome_remote_view_line.md`
  - `Docs/LOCKSCREEN_WIDGET.md`
  - `packaging/gnome-shell/soos-lockscreen@soos/extension.js`
  - `packaging/gnome-shell/soos-lockscreen@soos/stylesheet.css`
  - `tests/invariants/src/lockscreen_gnome_contract.rs`

## 1. Executive Summary

Re-review after the rebases onto `95b6cbcc` (#793) and `9fafc088` (#795): `git range-diff` shows the feature commit unchanged (`d602e2ed = 01c6db52 = f7a41231`). Rebase damage check: one ADR "On-Screen Remote View Indicator", no duplicate matrix row IDs, walkthrough 391 unique (main stops at 389). The findings below are carried over unchanged.

Last slice of GitHub #763: the GNOME Shell extension `soos-lockscreen@soos` now runs
`soos-lockstatus --watch --remote-view`, requires the four keys `available`, `remote_view`,
`sequence`, `state` with a boolean `remote_view`, and shows a motionless, non-reactive amber
"Remote camera view" line below the card while the flag is true. The line is a sibling of the
shaken card, is hidden by the Idle view of every bridge failure, and is released with the card.
No Rust production code, PAM, daemon or IPC code is touched. Two existing assertions (LKG4, LKG5)
change in exactly the way the issue requires; two new contracts (LKG12 static, LKG13 behavioural
under `node`) are added. No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

Test files touched: `tests/invariants/src/lockscreen_gnome_contract.rs` only.

Removed or changed assertions:
- line 484 of the patch: `assert!(code.contains("Gio.Subprocess.new([path, '--watch'],"))` →
  `"Gio.Subprocess.new([path, '--watch', '--remote-view'],"`. Required by #763 (the extension must
  opt into the `--remote-view` line; ADR 2026-12-12 "On-Screen Remote View Indicator" item (10)).
  The rest of LKG4 (one spawn site, `STDOUT_PIPE`, `STDERR_SILENCE`, candidate checks, no shell,
  network or D-Bus) is unchanged, and the new string is still a fixed literal argv. Not weakened.
- line 496: `WATCH_KEYS = ['available', 'sequence', 'state']` →
  `['available', 'remote_view', 'sequence', 'state']`, and the test is renamed
  `test_lkg5_three_states_four_fields_bounded_lines`. Required by #763 (the fourth key). The exact
  key-set check stays strict (still a full literal, not a subset); the state list and both 256-byte
  bounds are unchanged. The matrix row LKG5 is updated to match. Not weakened.

New escape hatches: none (`#[ignore]`, `should_panic`, tolerances: no match). LKG13 returns early
when `node` is absent; see Test Integrity below.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Contract alignment: `crates/lockstatus/src/format.rs::json_with_remote_view` always appends
  `remote_view` after the three base keys, and `MAX_REMOTE_VIEW_JSON_LINE_BYTES = 128`
  (`crates/lockstatus/src/lib.rs`) is well under the extension's `MAX_LINE_BYTES = 256`. The
  corrected comment "A bridge line is at most 128 bytes" matches. PASS.
- Missing key rejection: a three-key line fails `keys.length !== WATCH_KEYS.length` and returns
  `null`; it is ignored, so the extension never guesses the flag. With `--remote-view` the bridge
  always writes the key, so a missing key can only come from a version skew or a corrupted stream;
  rejecting it is the fail-safe choice (no indicator is invented, no state is shown from an
  unverified line). An older `soos-lockstatus` that does not know `--remote-view` exits with a
  usage error, which goes through `_onBridgeExited` → `_bridgeFailed` → Idle and back-off respawn.
  Documented in `Docs/LOCKSCREEN_WIDGET.md` §11 troubleshooting and matrix LKG14. PASS.
- Visibility: `_applyView` sets `this._remoteLabel.visible = view.remoteView === true` after the
  `this._card === null` guard, so it is never dereferenced before `_buildCard`. `IDLE_VIEW` carries
  `remoteView: false`, and every bridge failure path (`_bridgeFailed`) applies it. PASS.
- Motion: the label sits in a vertical `BoxLayout` column next to the card; `_shakeLeg` eases
  `this._card` only; no `ease(` on the label or column; the CSS rule has no transition. PASS.
- Lifecycle: `_remoteLabel` is initialised to `null` in the constructor, released in
  `_destroyCard`; the column is a child of `frame` and is destroyed with it. PASS.
- Scenario tried: a valid `remote_view: true` line followed by a malformed line. The malformed line
  is ignored and the previous view stays (pre-existing semantic of the parser, applies equally to
  the scan state); the bridge always rewrites a full line on change, and any stream failure clears
  the line. Acceptable, see MINOR 2.

### PAM Concurrency & Deadlines
Not applicable: no change in `crates/pam`, the daemon or IPC. PASS.

### Panic Safety & Fail-Closed
- The extension cannot unlock; the new label is `reactive: false`, `can_focus: false`,
  `track_hover: false`; no input signal is connected. The flag only toggles visibility of a
  read-only label. On error the line is hidden (fail-safe hiding as specified), never shown or
  cleared on a guess from an unverified line.
- All new code runs inside the existing `try`/`catch` wrapped callbacks. PASS.

### Test Integrity & Anti-Weakening
- LKG4/LKG5 changes are minimal and issue-required (section 2). PASS.
- LKG12: static checks of the parser, label, column layout, shake target, CSS and docs.
  The "no fallback" grep (`=== undefined`, `??`, `'in'`) is narrow (`'remote_view' in value` would
  not contain the literal `'in'`), but the behaviour is covered by LKG13. See SUGGESTION 3.
- LKG13 is not vacuous when `node` is present: I ran the filter with `--nocapture` on this host
  (node v20.18.3); 13 tests passed and the skip message was not printed, so the node branch ran.
  Mutation check: removing the `typeof value.remote_view !== 'boolean'` guard from the extracted
  `parseLine` makes `{"...","remote_view":1}` return a non-null view (expected `null`), so LKG13
  would fail; a three-key fallback would make case 3 non-null and also fail. The extraction takes
  the real `WATCH_KEYS`, `STATES` and `parseLine` text from `extension.js`, so it tests shipped
  code, not a copy. PASS.
- Test run: `cargo test --locked -p soos-invariants --all-features -q lockscreen_gnome`:
  13 passed, 0 failed.

### Memory, Bounds & Secrets
- Reads stay bounded (256-byte chunks, 256-byte lines, pending buffer bounded). The new key adds no
  allocation path. Only a boolean is read; no frame, embedding or credential is involved; no new
  log line. PASS.

### Supply Chain & Automation
No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. LKG13 spawns `node` only in the
test, with a fixed argv and a file it writes itself under the temporary directory. PASS.

### English-Only Policy
Code, comments, CSS, docs, walkthrough and spec are in English; no non-ASCII text in
`extension.js`. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `crates/lockstatus/src/format.rs:84-87` (outside this diff) — the doc comment of
   `json` still says "the GNOME Shell extension accepts exactly these three keys". After this
   change the extension uses `--watch --remote-view` and four keys. Update the comment in a
   follow-up (documentation only, no behaviour impact).
2. **[MINOR]** `packaging/gnome-shell/soos-lockscreen@soos/extension.js` `_consume` — an invalid
   line is ignored and keeps the previous view, including `remoteView`. This is pre-existing parser
   semantics and documented in `Docs/LOCKSCREEN_WIDGET.md` §11; the bridge never emits such a line
   in normal operation and any stream failure clears the line. No change required.
3. **[SUGGESTION]** `tests/invariants/src/lockscreen_gnome_contract.rs` LKG12 — the
   `!parse.contains("'in'")` check does not match the JavaScript `in` operator form
   (`'remote_view' in value`). LKG13 covers the behaviour; a stricter static check could match
   `" in value"`.

## 5. Final Verdict

**VERDICT: APPROVED**
