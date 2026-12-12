# Architect Spec — GNOME Shell extension: "Remote camera view" line (GitHub #763, third slice)

- **Issue**: GitHub #763 (follow-up of #591 `RCAM-01` and #595 `RCAMC-01`)
- **Branch**: `feat/gnome-remote-view-line`
- **ADR**: 2026-12-12 "On-Screen Remote View Indicator", new item (10); ADR 2026-10-17 "GNOME Shell Lock-Screen
  Extension" unchanged otherwise
- **Matrix**: LKG4 and LKG5 reworded; LKG12 (new static contract), LKG13 (new, node-based parser behaviour), LKG14
  (owner hardware)
- **Walkthrough**: 391
- **Previous slices**: PR #782 (daemon flag, swaylock-plugin widget, hyprlock), PR #785 (`soos-gui` notice,
  `soos-lockstatus --watch --remote-view`)

## 1. Scope

Extension-only change set (`packaging/gnome-shell/soos-lockscreen@soos/extension.js`, `stylesheet.css`), plus its static
contract, documentation and records. No change to `crates/pam`, `crates/daemon`, `crates/protocol`,
`crates/lockstatus` (`test_lkg7_extension_change_set_leaves_pam_daemon_protocol_and_bridge_alone`).

## 2. Wire contract consumed

`soos-lockstatus --watch --remote-view` (Docs/LOCKSCREEN_WIDGET.md section 6) writes every line with exactly four
keys: `state`, `available`, `sequence`, `remote_view` (boolean, always present, `false` on an unavailable answer), at
most 128 bytes with the newline, and writes a line when the flag alone changes.

## 3. Changes to `extension.js`

| Item | Before | After |
|---|---|---|
| argv | `[path, '--watch']` | `[path, '--watch', '--remote-view']` (fixed, no shell) |
| `WATCH_KEYS` | `['available', 'sequence', 'state']` | `['available', 'remote_view', 'sequence', 'state']` |
| `parseLine` | three keys | exactly the four keys; `remote_view` must be a boolean; returns `{state, available, sequence, remoteView}` |
| `IDLE_VIEW` | no flag | `remoteView: false` |
| card | ring + label in one row | unchanged row, inside a vertical column that also holds a motionless amber label `Remote camera view` (`REMOTE_VIEW_LABEL`) |
| `_applyView` | ring and label | also `remoteLabel.visible = view.remoteView === true` |

**Missing key (decided: strict)**: with `--remote-view` the protocol always writes the key, so a three-key line is a
protocol error and is dropped, exactly as any other malformed line. Accepting it as `false` would silently hide a view
if the bridge were ever swapped for one that omits the key. The only real source of a three-key line is an older
`soos-lockstatus` without `--remote-view`; it exits with a usage error, which the bridge treats as a failed bridge
(Idle, no line, respawn with back-off): the same visible outcome as today, never a wrong "Scanning" or a hidden view.
The daemon, `soos-lockstatus` and the extension ship in one package.

**Fail-safe**: any malformed, oversized, non-UTF-8 or wrong-key line is dropped; a bridge failure applies `IDLE_VIEW`
(no remote line), like every other adapter ("any failure shows nothing", ADR item (9) (b)). The line is never animated:
the shake translates the card only, and the column (holding the card and the line) does not move. The line is
non-reactive and unfocusable.

## 4. `stylesheet.css`

New rule `.soos-lock-remote`: text colour `WARN_BORDER` (#F5B547) on brand blue (#0047BB), border `PALE_4`, rounded, a
small top margin. Only existing brand colours (`test_lkg8_palette_tokens_and_star_mirror_their_sources`).

## 5. Security invariants kept

No shell, one fixed argv; bounded reads (`READ_CHUNK_BYTES` 256, `MAX_LINE_BYTES` 256 ≥ 128); strict key set; no new
signal, no input, no unlock path; fixed `console.warn` messages only; every callback guarded.

## 6. Tests

- `test_lkg4_*`: argv assertion becomes `[path, '--watch', '--remote-view']`.
- `test_lkg5_*`: the key-set assertion becomes the four keys (renamed `…_four_fields_…`).
- New `test_lkg12_remote_view_line_is_strict_motionless_and_documented`: static shape (key check, boolean check, the
  label text, `.soos-lock-remote` rule, label outside the shaken card, docs/ADR/matrix rows).
- New `test_lkg13_parse_line_behaviour_with_node_when_available`: extracts `parseLine` and its constants and runs them
  under `node` (skipped without `node`): four-key lines parse with the flag; a three-key line, a five-key line, a
  non-boolean flag, a bad state and invalid JSON return `null`.
