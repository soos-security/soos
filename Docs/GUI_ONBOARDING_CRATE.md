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
| `privileged` | The administrator actions of the window (list, delete and save a profile, pause and resume the service) through `pkexec`, one at a time (`TaskRunner`); bounded output; the template goes through standard input, never through an argument; `password_not_given` tells a closed password window (126, 127) from a failure |
| `feature_control` | State and change of each feature (`FeatureAction`, `FeatureRunner`, `probe_snapshot`); a key of `remote.toml` is only ever turned **off**, by an exact line edit checked by a parse and written atomically |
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
| `Reading::row(entry)` | What the row says (`Says`: nothing, a value, or a note such as "Needs Notify my phone") and offers (`Acts`: nothing, a switch, or the two buttons "Turn on" and "Turn off" when the state is not known) |
| `Reading::turn(entry, on)` | What a click does: `Do(FeatureAction)`, `Show(Sheet)` for what this version only does by command, `No(reason)` |
| `Reading::question(entry, on)` | The question asked first when the change stops something else or lowers a protection |
| `Reading::sheet(entry, on)` | The commands to copy, in order. The app never runs them |
| `on_page(known, entry)` | Leaves out the rows of the catalogue that this version of the app cannot do yet: nothing is offered that does not work |
| `done(action)` | What is said once a change has succeeded |

Rules:

- What was not read is **not known**. It is never shown as a default, as on or as off.
- `daemon.toml` that only root can read is "Protected"; opening the page never asks for a password.
- After a change of `remote.toml` the phone companion must start again; until systemd confirms it, the values of that
  file are not known.
- Turning something on for the phone is a command, never a click: the same rule as before (ADR 2026-10-13 "First-Run
  Onboarding Tour and GUI Feature Switches in `soos-gui`").
- "Reach this PC from anywhere" is not turned off while `locate_funnel` is on: `soos-remote` would refuse to start with
  the key that is left. The way to turn that one off is shown first. The file is checked again just before it is
  written, because its values may not be known on the page: it is then left as it is.
- An app that runs as root never changes the files of the person.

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

The tests of these modules stay in `crates/gui/tests/it/` (`feature_control_tests.rs`, `onboarding_*_tests.rs`,
`intruder_switch_tests.rs`, `lock_eyes_switch_tests.rs`, `settings_state_tests.rs`): they reach the modules through
`soos_gui`, which also proves that the names of the public interface did not change. Matrix DUI60 to DUI63 and the rows
of the features named above.
