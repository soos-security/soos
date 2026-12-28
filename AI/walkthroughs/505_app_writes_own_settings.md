# Walkthrough 505 — The app writes the settings of the person (GitHub #920.6, step 1)

Branch `feat/gui-own-settings`, on top of `feat/gui-interface-rework`. ADR 2026-12-28 "The App Writes the Settings of
the Person". Spec and security audit: `AI/architect_spec_desktop_interface.md` section 11. Matrix DUI140–DUI149, SRD12.

## 1. What changes for a person

- Every setting of the phone, the alerts, the camera view, the ring, the position and the alarm lights is changed in
  the app: a switch, a number with its steps, a line, a list. No terminal, no password.
- The warning stays. What opens this PC more asks first; "No" is the answer that is ready. What closes something does not ask.
- The row says "Turning on..." or "Saving..." until the companion runs with the new settings. When the companion does not
  accept a change, nothing is changed; when it stops with it, the settings before come back, unless the change only
  closed something. The app says which.
- A change signs the phone page out and ends a running camera view. The page says it, and changes made close
  together are written once.
- "Reach this PC from anywhere" still shows the commands of Tailscale, another program; the last button turns the row on.
- A new run of `setup.sh` keeps these choices. Before, it dropped ten of them, `device_bound_actions` and
  `allow_lock = false` included.

What the administrator owns (`/etc/soos/daemon.toml`) is step 2: one Save, one password.

## 2. How it is built

- `soos_settings::edit`: a pure edit of the text, read again before it is given back.
- `soos-remote check-config`: the rules of the start for one file, one fixed line.
- `soos_gui_onboarding::own_settings`: `Waiting` groups the changes in the window, the writer runs on the thread of the
  features: lock, owner and mode, the value that was shown, the candidate, the check, the rename, the restart, the way back.
- `settings_state`: `Turn::Own`, `Acts::Number`, `asked` (what goes off in the same write).
- The question of a row names what goes off in the same write, and asks for that too (review F55).
- `camera_mode`, `camera_source` and `ipc_camera` moved to `soos-gui-onboarding` unchanged: `crates/gui/src` was 700 lines
  under BL7.

`toml_edit` is a new direct dependency of `soos-settings`, at the version that was already in `Cargo.lock` below `toml`.

## 3. Contracts that changed

The first two rows are in section 11 of GitHub #920. The others follow from the same decision and are listed for the owner.

| Contract | Before | Now |
|---|---|---|
| OBT6, DUI62 | the phone features go off in the app and on by a shown command | written by the app both ways; what they need closes the row |
| ADR 2026-10-13 item (3) | "on" is a command | amended by ADR 2026-12-28 |
| OBT (editor), GAK2, GAK3, GAK5 | `disable_remote_keys` | the same cases on `soos_settings::edit`; only the value moves, so `allow_unlock=true` becomes `allow_unlock=false` without new spaces |
| GAK4 | another table in the file is refused | it stays byte for byte; the companion decides if it accepts it |
| GAK6 | the "off" command does not name `[android]` | there is no such command |
| GRR7, GRR9 | off by the executor, on by a command | the app both ways; the camera view waits for the service in its row |
| GRR1 to GRR6, OBT24 | through `DisableRemote` | the same assertions through the new writer |
| DUI62 (position) | "Find it over the Internet" had to go off first, by hand | both go off in one write |
| DUI59 | two dependencies | three |
| SPL13 | who may use `soos-companion-state` | `soos-gui-onboarding` added, for its lock and its folder check |
| CWD2, CWD3 | the app has no switch for the failed-password alerts | no text may say so |

Fixtures: the executor suites used the account 1000; they use the account that runs the tests, since the writer checks
the owner of the file.

## 4. Checks

See the pull request for the figures of the gate. Tests were written before the writer. Thirteen faults were then put in
the code one by one, and each makes a test fail: the shown value not compared, no second look before the rename, any
answer accepted, the old file put back after a change that only closed, no way back, a file that others can write, root
allowed, the file of another program overwritten by the way back, no time between two writes, no question, a question at each
step of a number, no wait at the close, the window closed after a failure. "Root" and "time between two writes" were not
caught at first: another barrier hid them. Their tests now ask for the exact message, and for the time alone.

The independent review then found two faults that no test looked at, and three smaller ones: a line whose number was
written by hand outside of its ends asked for a change by itself, at each frame (F54); turning the ring off turned the
intruder alarm off without a word (F55); a question compared with the value that was read, not with the one on its way
(F56); a press on close in one exact frame passed the question about the paused service (F57); two pages did not name
the ten keys that setup keeps (F58). Each fault of the code was put back, and its new test fails.

## 5. Not checked

- A phone, a real companion and a real restart: the owner's trial.
- The commands of Tailscale: they are shown, the app never runs them.
