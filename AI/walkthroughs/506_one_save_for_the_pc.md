# Walkthrough 506 — One Save for the settings of the PC (GitHub #920.6, step 2)

Branch `feat/gui-one-save`, on top of `feat/gui-own-settings`. ADR 2026-12-28 "One Save and One Administrator Password for
the Settings of the PC". Spec and security audit: `AI/architect_spec_desktop_interface.md` section 12. Matrix DUI150–DUI163.

## 1. What changes for a person

- Every row with a shield can be changed on the page. It says "Not saved yet", and a bar at the bottom counts what waits.
- "Save" shows each change, from what is so to what will be. What protects less comes first and says it. Then the system
  asks for the administrator password, once for all of them.
- When the service does not start with the new settings, those from before come back, and the app says it.
- "Discard" forgets the changes. Closing the window with changes that wait asks first.
- Unlock when I arrive is turned on whole: the service, the account and the flag file. Before, the app showed what to write.
- See the camera from my phone turns on its two halves: the one of the phone after its question, the one of the service with Save.
- Lost mode is turned on and ended in the app.

Still a command: turning the ultrasonic sensing on (it is measured first), a camera chosen by name, the notice on the lock
screen, adding or revoking a security key, pairing over Bluetooth, the login file of GNOME, the location service, and the
protection of the stored faces.

## 2. How it is built

- `soos_settings::request`: the list, what may be in it, and the answer. Both sides use it.
- `soos-admin settings apply` (`settings_text`, `settings_apply`): the edit, the check, the order, the way back.
- `soos_gui_onboarding::draft`: what waits, the page as if it were saved, the words of the question.
- `soos-gui`: the bar, the question, the field of the contact, the question at the close.

No new dependency outside of the workspace: `soos-admin-cli` now uses `soos-settings`.

## 3. Contracts that changed

They follow from the decision "change what you want, then one Save" and are listed for the owner.

| Contract | Before | Now |
|---|---|---|
| DUI50 (`catalogue.txt`) | a mode that requires the key waits for the registered key and for its drop-in | the command looks at the key and writes the drop-in; the page asks for the login file only |
| DUI53 (modes of the key) | the three needs in turn | the login file, then Face unlock |
| DUI61 (GNOME) | the row says "On" | the row has its switch |
| DUI62 (each change by its way) | what the administrator owns has no control | every row has one, but three that the test names |
| DUI62 (arrival kept off by the service) | shows a command | one `SaveSystem` that turns it on everywhere |
| DUI62 (unknown arrival) | "Turn off" only | "Turn off" and "Turn on" |
| DUI62 (paused rows) | a value of the service has no control | it has its steps |
| DUI116 (window) | the switch acts at once, and waits for the new state | the switch waits for Save, and Save waits for the new state |

## 4. Checks

See the pull request for the figures of the gate. Nineteen faults were put in the code one by one, and each makes a
test fail. In the command: the shown value not compared, a lower protection without the word, a mode without a key, the file not
checked first, no way back, root as the account, a paused service started, the file of another owner accepted, a name
twice, the ultrasonic sensing turned on. In the app: the word for a lower protection left out, an exit code taken for a success, the
draft lost after a failure, no question at the close, a switch that acts at once, a warning hidden by "Not saved yet",
rows under the bar, lost mode ended while the service is paused, the phone over the bar.

## 5. What the independent review found

F65 to F78; all are corrected, each of the first seven with a test.

- F65: `pkexec` keeps the file mask of its caller, so root could make the folder of the drop-ins open to everybody. The command
  now sets its own mask, gives the folder its mode and refuses one that others can write (rule T18).
- F66: a contact that was being typed was lost by a click on Save, on another row or on another section. It now goes in the
  draft first.
- F67: only `inactive`, `failed` and `deactivating` count as paused; a state that cannot be read saves nothing (rule T9).
- F68: a number asked for together with the end of its switch is refused, and the page takes it out of the draft (rule T19).
- F69: the way back of the Wi-Fi rule leaves the part for airplane mode that was there before.
- F70: a plain stick counts as a key only where the new file accepts it.
- F71: an incomplete way back writes the changes and the account in the journal.
- F72 to F75: words of the spec, of a comment and of `Docs/DAEMON.md`, and the question before closing, which now
  waits until the PC was read again after a save.
- F76 to F78 (second round): the state of the service is read after the file was checked; a contact that the lock screen cannot
  show says why before a save or a close goes on; the words for a missing key also fit a plain stick.

The fixtures of `remote.toml` also give their files a mode of their own, so that the tests pass with any file mask.

## 6. Not checked

- The real command as root on a real `/etc/soos`: the owner's trial. The tests run it over a folder, with a fake `systemctl`.
- NixOS, and an installation with another prefix than `/usr`: by reading, nothing is saved there and the answer says why.
