# Walkthrough 367 — `LockedHint` wrapper yields to a running locker

- **Date**: 2026-12-12
- **Issue**: GitHub #539 `[G302-04]` (security review 2026-11-10, tracking #477) — **Branch**: `fix/remote-lock-lockedhint`
- **Owner decisions**: no section for #539 in the decisions of 2026-12-10; decided under the owner's delegation
  (safest option, smallest change).
- **ADR**: 2026-12-12 "`LockedHint` Wrapper Yields to a Running Locker"
- **Matrix criteria**: RLH1 (plus the existing RPR9)

## 1. Context

The finding reviewed a proposed fix (DPRSB-01, "always call `LockSession`") and showed that on wlroots every logind
`Lock` signal starts a new `swaylock-presence` wrapper; on an already locked screen the second wrapper's locker fails
and the wrapper clears `LockedHint` while the screen stays locked. Batch 4 (#660) already delivered the core of the
recommendation: `lock_flow` keeps the `409 already_locked` guard (a `server_tests` case asserts no lock call), and the
documented wrapper is single-instance through `flock -n`, enforced by
`remote_reach_contract::test_locked_hint_wrapper_recipes_are_single_instance_and_trap_exit`.

What remained of the recommendation ("exit without touching the hint when another wrapper **or locker** is running")
was a locker started without the wrapper: the `before-sleep 'swaylock -f'` suspend lock or a locker started by hand.
Its hint is `false`, so `soos-remote` sends `LockSession` and the idle `timeout` runs `loginctl lock-session`; the
wrapper started by that signal set the hint to `true`, its own locker failed on the held session lock, and the
`EXIT` trap wrote `false` again.

## 2. Change

- `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5: the wrapper runs `pgrep -x -u "$(id -u)" swaylock >/dev/null && exit 0`
  after `flock -n` and before it defines the `EXIT` trap or sets the hint; a new bullet explains the line and that
  the name follows the locker (`swaylock-plugin`, `hyprlock`, exact process name).
- `Docs/REMOTE_COMPANION.md` §3: the wrapper summary names the new rule, and the suspend-lock note says a remote lock
  then starts a wrapper that leaves the hint alone.
- `tests/physical/screensaver_test.md`: PAU21 Test Case 1c (lock with `swaylock -f`, then `loginctl lock-session`:
  no `SetLockedHint` call, hint stays `false`, screen stays locked).
- `AI/DECISIONS.md`: the ADR, with the options not taken and the non-atomic `pgrep` residual.

## 3. Tests

- Red first: `remote_reach_contract::test_locked_hint_wrapper_yields_to_a_running_locker` failed on the old recipe
  ("the wrapper has no running-locker guard"). It finds every documented `SetLockedHint` wrapper in `Docs/` and
  `tests/physical/` and requires a `pgrep -x -u ... && exit 0` line after `flock -n` and before both the `EXIT` trap
  and the `true` hint write.
- Green: the six `remote_reach_contract` tests pass. The recipe was also extracted and run with stub `busctl`,
  `pgrep` and `swaylock`: with a running locker it exits `0` and makes no `busctl` call; without one it writes
  `true`, runs the locker, then writes `false`.
- No existing assertion changed.

## 4. Remaining

Hardware validation of the wlroots rows (PAU21, including Test Cases 1b and 1c) is still pending. The deeper
hardening of the issue (a packaged wrapper script, a presence log when the hint drops while a locker runs) is not
done; the ADR records why.
