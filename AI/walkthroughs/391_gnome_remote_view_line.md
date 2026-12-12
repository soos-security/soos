# Walkthrough 391 — Remote camera view line in the GNOME Shell extension (third slice)

- **Date**: 2026-12-12
- **Issue**: GitHub #763 (follow-up of #591 `RCAM-01` and #595 `RCAMC-01`) — **Branch**: `feat/gnome-remote-view-line`
- **Owner decisions**: 2026-12-10, #591 Q2 a (indicator on by default, no option to hide), Q3 a (no Web Push)
- **ADR**: 2026-12-12 "On-Screen Remote View Indicator", item (10) (new); amends item (4) of ADR 2026-10-17 "GNOME
  Shell Lock-Screen Extension" (argv and key set)
- **Spec**: `AI/architect_spec_gnome_remote_view_line.md`
- **Matrix criteria**: LKG12–LKG14 (new); LKG4 and LKG5 reworded
- **Previous slices**: walkthrough 378 (PR #782: daemon flag, swaylock-plugin widget, hyprlock), walkthrough 382
  (PR #785: `soos-gui` notice, `soos-lockstatus --watch --remote-view`)

## 1. Context

PR #785 gave `soos-lockstatus --watch` an opt-in fourth key, `remote_view`, so the GNOME Shell extension, which refuses
any line whose key set differs from its own, kept working. The extension itself still ran plain `--watch` and showed no
remote view. This slice is the extension-only change set that PR #785 left open.

## 2. What changed

- **`packaging/gnome-shell/soos-lockscreen@soos/extension.js`**: argv `[path, '--watch', '--remote-view']`;
  `WATCH_KEYS` gains `remote_view`; `parseLine` requires it to be a boolean and returns `remoteView`; `IDLE_VIEW`
  carries `remoteView: false`; `_buildCard` puts the card and a new non-reactive `St.Label` "Remote camera view"
  (`REMOTE_VIEW_LABEL`, style `soos-lock-remote`) in a vertical column; `_applyView` shows the label exactly while
  `view.remoteView === true`; `_destroyCard` releases it. The bridge, the bounded reader and the respawn back-off are
  unchanged.
- **`stylesheet.css`**: `.soos-lock-remote`, amber `WARN_BORDER` text and border on brand blue, no transition.
- **`tests/invariants/src/lockscreen_gnome_contract.rs`**: LKG4 and LKG5 follow the new argv and key set; new LKG12
  (static shape of the line and its records) and LKG13 (the extension's own `parseLine` run under `node`, skipped when
  `node` is missing).
- **Docs**: `Docs/LOCKSCREEN_WIDGET.md` §1 adapter table, §2.1 GNOME row, §6 (the extension now uses
  `--remote-view`), §11 (what the extension shows, strict key set, older `soos-lockstatus`, troubleshooting row).

## 3. Decisions taken under the owner's standing instruction

1. **Strict key set, no fallback for a missing `remote_view`.** In `--remote-view` mode `soos-lockstatus` always writes
   the key, so a three-key line is a protocol error. Reading a missing key as `false` would hide a view if the bridge
   ever omitted it. The only realistic source of three-key lines, an older `soos-lockstatus` without the flag, exits
   with a usage error before writing anything; the extension treats that as a failed bridge (Idle, restart after 1, 2,
   4, then 8 s), the same visible result as before this slice. The packages ship the extension and `soos-lockstatus`
   together.
2. **The line does not move.** It sits beside the card in a column instead of inside it, so the Not recognized shake
   translates the card alone; it has no transition and no animation, like the swaylock-plugin line.
3. **Any failure shows nothing.** A bridge failure applies the Idle view, which hides the line until the next valid
   line, as in every other adapter (ADR item (9) (b)).

## 4. Test changes to existing tests

- `test_lkg4_subprocess_without_shell_and_no_network`: `code.contains("Gio.Subprocess.new([path, '--watch'],")` →
  `code.contains("Gio.Subprocess.new([path, '--watch', '--remote-view'],")`.
- `test_lkg5_three_states_three_fields_bounded_lines` renamed `test_lkg5_three_states_four_fields_bounded_lines`;
  `"const WATCH_KEYS = ['available', 'sequence', 'state'];"` →
  `"const WATCH_KEYS = ['available', 'remote_view', 'sequence', 'state'];"`. Every other assertion is unchanged; the
  issue requires the lock-screen indicator, and walkthrough 382 §5 announced this change.

## 5. Verification

- `cargo test --locked -p soos-invariants --all-features` (LKG1–LKG13 and the rest of the invariants), clippy with
  `-D warnings`, `cargo fmt --all -- --check`.
- `node --check` (LKG2) and the `node` parser cases (LKG13) ran locally; CI skips them when `node` is missing.
- Not verifiable in CI: the rendering on a real GNOME Shell (owner hardware row LKG14, with LKG9 and LKG10).

## 6. Status of #763

Every adapter named by the issue now shows the flag: the swaylock-plugin widget and hyprlock labels (#782), `soos-gui`
while unlocked and `soos-lockstatus --watch --remote-view` (#785), and the GNOME Shell extension (this slice). The
remaining items are owner hardware checks (LKG14 and the earlier RVI hardware rows, if any).
