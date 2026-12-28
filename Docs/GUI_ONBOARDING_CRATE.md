# `soos-gui-onboarding` Crate — What the Desktop App Reads and Changes

## 1. Purpose

`soos-gui-onboarding` (`crates/gui-onboarding`) is the part of the desktop app that touches this PC without drawing
anything (GitHub #920): the features and their switches, the state of `soos-daemon`, the administrator actions, the
reading of every setting, the preferences of the app and the note that says that the guided tour was seen.

ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`, `soos-gui` and `soos-admin-cli`" named this cut in advance, for
the day when `soos-gui` would pass the size limit of `AGENTS.md` "Crate Granularity". The Settings page of GitHub #920
was that day: `crates/gui/src` had 20,515 lines before the cut.

Only `soos-gui` depends on it. `soos-gui` re-exports its modules under the names that they had
(`soos_gui::privileged`, `soos_gui::onboarding`, …), so no caller changed.

It is a business crate: `#![forbid(unsafe_code)]`, workspace lints, no egui, no Tokio, no socket. It starts a program
only through `Command` with an absolute path and a fixed list of arguments (`/usr/bin/pkexec`, `/usr/bin/systemctl` and
the `~/.local/bin/soos-remote` of the account), never through a shell.

## 2. Modules

| Module | Role |
|---|---|
| `daemon_control` | State of `soos-daemon` (`systemctl show`), read by its own thread: `DaemonMonitor`, `DaemonState`, `PollThrottle` |
| `privileged` | The administrator actions of the window (list, delete and save a profile, pause and resume the service) through `pkexec`, one at a time (`TaskRunner`); bounded output; the template goes through standard input, never through an argument; `password_not_given` tells a closed password window (126, 127) from a failure; `pkexec_command` never lets `pkexec` ask in a terminal, and `NO_PASSWORD_WINDOW` names a session without a password window (GitHub #1047) |
| `feature_control` | State and change of each feature (`FeatureAction`, `FeatureRunner`, `probe_snapshot`), and the restart of the phone companion with its confirmation |
| `draft` | The settings of the PC that wait for Save, and the command that saves them: see section 3.2 |
| `own_settings` | Writes the settings of the person (`remote.toml`, `lights.toml`): see section 3.1 |
| `camera_mode`, `camera_source`, `ipc_camera` | The pictures of the service and of the camera that the app opens itself, moved here from `soos-gui` as they were (GitHub #920.6), so that `soos-gui` stays under the size limit |
| `onboarding` | The nine features of the tour: words, states, what a switch may do (`toggle_route`), the pages of the tour, the note that it was seen, and the bounded readers and writers of the person's own files |
| `intruder_switch`, `lock_eyes_switch` | The intruder alarm (GitHub #743) and the eyes of the lock screen (GitHub #840) |
| `phone_link` | The code that links a phone: runs `soos-remote phone`, reads the symbol (`Picture`), and follows it until a phone is linked or the code expires (`PhoneLink`, `Step`). What holds the code is wiped and prints nothing. Rules L1 to L8: `AI/architect_spec_desktop_interface.md` section 9 |
| `phones` | The linked phones and the devices that receive the alerts, read from `soos-remote passkeys list` and `push list` (`Phone`, `Device`), and what takes an access away (`PhoneChange`, `change`). Rules P1 to P7: section 10 of the same spec |
| `proximity_status`, `hwkey_status`, `sonar_status` | The states of the nearby phone, of the security key and of the sonar that Live shows, read from `/run/soos` and `daemon.toml` |
| `settings_state` | What the Settings page shows and does: see section 3 |
| `preferences` | The person's choices for the app itself: see section 4 |

`build.rs` compiles in the path of `soos-enroll` and `soos-admin` (`SOOS_BINDIR`, matrix AFC7).

## 3. Settings (`settings_state`)

`Reader` reads on its own thread: `daemon.toml` of the service, `remote.toml` and `lights.toml` of the person, the flag
files, the two user services, the alarm, the eyes, the design of the lock screen and, while the companion runs, the two
lists of phones. Its result is a `Reading`: the values and facts of
`soos_settings::Known`, plus what the features snapshot already knew. The interface thread never reads a file nor starts
a program. A second request while a reading runs is kept and read once, afterwards.

| Item | Role |
|---|---|
| `Reading::row(entry)` | What the row says (`Says`: nothing, a value, or a note such as "Needs Notify my phone") and offers (`Acts`: nothing, a switch, a number with its range, a choice, a text, or the two buttons "Turn on" and "Turn off" when the state is not known). `row_with` is the row while a value is on its way |
| `Reading::turn(entry, on)` | What a click does: `Do(FeatureAction)`, `Own(Value)` for a file of the person, `Draft(Value)` for what waits for Save, `Show(Sheet)` for what this version only does by command, `No(reason)` |
| `Reading::own`, `Reading::asked` | Whether a value can be written now, and the changes of that write: the value, and what cannot stay on with it in the same file |
| `Reading::save`, `Reading::missing_half` | Whether a value of the administrator can wait for Save; the other half of a row, in the service or in the file of the person, that the app can turn on |
| `Reading::question(entry, on)`, `question_to(entry, value)` | The question asked first when the change stops something else or lowers a protection |
| `Reading::sheet(entry, on)` | The commands to copy, in order. The app never runs them |
| `on_page(known, entry)` | Leaves out the rows of the catalogue that this version of the app cannot do yet: nothing is offered that does not work |
| `done(action)` | What is said once a change has succeeded |

Rules:

- What was not read is **not known**. It is never shown as a default, as on or as off.
- `daemon.toml` that only root can read is "Protected"; opening the page never asks for a password.
- After a change of `remote.toml` the phone companion must start again; until systemd confirms it, the values of that
  file are not known.
- A setting of the person is written by the app, both ways, after its question when it lowers a protection
  (ADR 2026-12-28 "The App Writes the Settings of the Person"). A row whose need is not met stays closed.
- "Reach this PC from anywhere" needs Tailscale first, which is another program: its commands are shown, and the last button
  turns the row on. Turned off, "Find it over the Internet" goes off in the same write, and the command that removes
  the public address is shown.
- An app that runs as root never changes the files of the person.

### 3.1 Writing (`own_settings`)

`Waiting` (in the memory of the window) holds what was asked. A change waits 0.7 s for the next one, so several of them are
one write, and two writes keep 3 s between them: systemd starts a unit at most five times in ten seconds. Then
`FeatureAction::SaveOwn` runs on the thread of the features:

1. The file and its folder must be the person's own and not writable by others; a link is never followed; the
   lock file `remote.toml.bak-app.lock` keeps a second window out. Root is refused before anything is read.
2. Every change carries the value that the page showed. If the file holds another one, nothing is written.
3. `soos_settings::edit` makes the new text, which goes to `remote.toml.bak-app` (0600).
4. `soos-remote --config <that file> check-config` must answer exactly `soos-remote-config: accepted`. An older companion
   does not know the command: nothing is written and the message says to update soos.
5. The file takes the place of the old one by a rename, if that one still holds the text that was read.
6. The companion restarts if it was running, and the app looks whether it stays up. When it stopped, the previous text
   is put back and it starts again, unless the changes only closed something: those stay, because
   putting the old file back would open it again.

A restart that is not confirmed is not a failure: the rows are then not known until it is. Closing the window waits
for a change on its way, at most 15 s. No message repeats what a file holds. Audit: section 11.4 of
`AI/architect_spec_desktop_interface.md`; matrix DUI140 to DUI149.

### 3.2 Saving the settings of the PC (`draft`)

`Draft` holds the wanted values of the rows of the administrator, in memory. Nothing is written and nothing asks for a password
before Save. A value that is the one of this PC leaves the draft by itself; what cannot stay on goes in with the change.

| Item | Role |
|---|---|
| `Draft::want`, `changes`, `settle`, `forget` | Adds a change; gives the list, what protects less first; drops what this PC has by now |
| `Reading::planned(&draft)` | The page as if the draft were saved. The rows of the administrator are drawn from it; the others, and the words beside the sections, stay what is so now |
| `Reading::told`, `Reading::better` | One change in words, from and to, with its question; what goes well with the draft and the person decides |
| `FeatureAction::SaveSystem` | `pkexec soos-admin settings apply`, the list on standard input, `--lower-protection` when a change protects less. The answer is the one line of `soos_settings::Answer`; without it nothing is said to be saved |
| `FeatureAction::SetLostMode` | `pkexec soos-admin lost-mode arm` or `clear`, at once |

What the command does with the list: `Docs/DAEMON.md` section 1.10. Rules and audit: section 12 of
`AI/architect_spec_desktop_interface.md`; matrix DUI150 to DUI163.

## 4. Preferences (`preferences`)

`$XDG_CONFIG_HOME/soos/gui-preferences.json` (or `~/.config/soos/…`), mode 0600, in a folder that belongs to the person:

| Key | Values | When it is missing |
|---|---|---|
| `opening_animation` | `true`, `false` | `true` |
| `reduce_motion` | `true`, `false` | the desktop decides |
| `shown_at_start` | what the Live page draws on the face, four `true` or `false` | the face box and the landmarks |

A file that is too large, is not JSON or is not a plain file gives the defaults; a value of the wrong type gives the
default of its key only. Writing happens on a short-lived thread, through a new file renamed over the old one, never
through a symbolic link. The command line (`--reduce-motion`) and `SOOS_REDUCE_MOTION` come before the choice made here.
The file holds no name, no picture and nothing about faces.

## 5. Tests

The tests of these modules stay in `crates/gui/tests/it/` (`feature_control_tests.rs`, `own_settings_tests.rs`, `draft_tests.rs`, `onboarding_*_tests.rs`,
`intruder_switch_tests.rs`, `lock_eyes_switch_tests.rs`, `settings_state_tests.rs`): they reach the modules through
`soos_gui`, which also proves that the names of the public interface did not change. Matrix DUI60 to DUI63 and the rows
of the features named above.
