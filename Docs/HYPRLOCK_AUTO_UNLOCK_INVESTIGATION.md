# hyprlock Crash During Auto-Unlock: Investigation Report

- **Date**: 2026-12-03
- **Host**: Arch Linux, Hyprland with HyDE, `hyprlock v0.9.7`, `hypridle`, `soos-daemon` as a system service
- **Follows**: `Docs/SDDM_HYPRLOCK_SETUP_REPORT.md`
- **Status**: **Reproduced (2026-12-03 16:45).** Root cause is a lock/unlock race, not a crash: hyprlock freezes in `Authenticating` after two lock cycles in a row. Mitigation untested; nothing changed on the host

## 1. Symptom (reported by the owner)

Sometimes `hyprlock` crashes during soos presence auto-unlock. The owner enabled Remote Control for
the session so a freeze during tests can be reported live and the journal checked at that moment.

## 2. Evidence checked

| Check | Result |
|---|---|
| `journalctl -b` for `hyprlock`, `presence`, `UnlockSession`, `LockedHint`, `segfault` | Only `Presence auto-unlock of locked local sessions started` (daemon start). No presence scan, no unlock, no crash line this boot. |
| `coredumpctl` | No `hyprlock` entry. Only old `spotify` SIGSEGV entries from October. |
| `journalctl --user -u hyde-lockscreen.service` | No entries this boot, no signal/kill lines in the last 7 days. |
| `~/.cache/hyprland` crash reports | none found |
| Session `LockedHint` now | `false` (the session is unlocked) |

Conclusion: the journal holds **no trace of a crash yet**. The reproduction has to happen while the
journal is watched (see section 5).

## 3. Suspect 1: SIGKILL of the locker on unlock

`~/.config/hypr/hypridle.conf` (HyDE) defines:

```
$LOCK_CMD   = hyde-shell lockscreen.sh
$UNLOCK_CMD = sh -c 'sleep 3 && pkill -9 $(hyde-shell lockscreen --get)'
general { lock_cmd = $LOCK_CMD  unlock_cmd = $UNLOCK_CMD }
```

`hypridle` runs `unlock_cmd` when logind emits `Unlock` (`loginctl unlock-session`, and also the
`UnlockSession` call that the soos presence worker makes on a face match,
`Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5). The command waits 3 s and then **SIGKILLs hyprlock**.

The soos documentation says the opposite for hyprlock: forward the unlock with
`pkill -x -USR1 hyprlock`, which makes the locker unlock and exit cleanly (§5.5). A locker that is
killed with SIGKILL while the session is still locked cannot send its unlock request to the
compositor; Hyprland then shows its "lockscreen crashed" state and keeps the session locked until a
new locker is started. This matches "hyprlock crashes after an auto-unlock" and is **a hypothesis,
not a confirmed cause**: if the locker has already exited cleanly after receiving the unlock, the
`pkill -9` does nothing, so the outcome depends on timing.

## 4. Suspect 2: nothing sets `LockedHint` for hyprlock

`hyprlock` does not set the logind `LockedHint`, and the HyDE launcher
(`~/.local/lib/hyde/lockscreen.sh`, started as `hyde-lockscreen.service` through `app.sh`) does not
either. The soos presence worker only scans while `LockedHint` is true (§5.5, "`swaylock`, `hyprlock`
... do not set `LockedHint`"). With the stock HyDE setup presence therefore has no trigger, and an
observed auto-unlock may come from another path (face request at the password prompt after Enter,
or a custom wrapper not found on this host). Which path produced the crashes is unknown.

## 5. Next steps

1. **Reproduce with the journal open** in another terminal or over Remote Control:
   ```bash
   journalctl -f -u soos-daemon
   journalctl --user -f -u hyde-lockscreen.service -u hypridle
   ```
   Lock with `loginctl lock-session`, unlock by face, and note timestamps if it crashes or freezes.
2. After a crash, collect: `coredumpctl list | grep hyprlock`,
   `coredumpctl info hyprlock`, `journalctl -b --since "-10 min"` and the Hyprland crash report.
3. **Candidate fix to test (not applied):** in `hypridle.conf`, replace the SIGKILL by the clean
   signal documented by soos:
   ```
   $UNLOCK_CMD = sh -c 'pkill -x -USR1 hyprlock'
   ```
   and, to give presence a trigger, wrap the locker so it sets the hint around hyprlock
   (`Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5: `busctl ... Session SetLockedHint b true/false` with a
   trap that clears it, never `exec` the locker). HyDE may overwrite `hypridle.conf` on update, so
   keep a copy of any change.
4. If the crash survives that change, capture the hyprlock backtrace and report it upstream
   (hyprlock 0.9.7). If soos is at fault, open an issue with the journal lines only (no frames, no
   embeddings).

## 6. Notes

- The soos daemon never touches the locker process; it only calls logind `UnlockSession`
  (`Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5). A hyprlock crash is therefore on the locker or
  idle-hook side until a log shows otherwise.
- `/etc/soos/presence.disable` (presence only) or `/etc/soos/disabled` switch auto-unlock off
  without a restart, which is a quick way to test whether the crash depends on it.

## 7. Reproduction captured on 2026-12-03 (two locks in a row, then freeze)

Journal timeline (local time, `loginctl lock-session` then face unlock, twice within about 2 s):

| Time | Event |
|---|---|
| 16:45:36.7 | hypridle: `Got Lock from dbus`, starts `hyde-shell lockscreen.sh`, hyprlock starts |
| 16:45:37.5 | soos: `Face verification consensus reached` (cold camera, 7 captures); hyprlock `Face recognized. Unlocking...` |
| 16:45:38.3 | hyprlock `Unlocking session`, `Unlocked, exiting!`; hypridle `Wayland session got unlocked`. **First cycle clean.** |
| 16:45:38.96 | second `Got Lock from dbus`, new hyprlock (PID 21551) starts |
| 16:45:39.15 | hyprlock PAM starts at once: `[soos] Looking for face...` (no Enter needed) |
| 16:45:39.255 | soos: consensus reached after **3 captures** (camera still warm); `Face recognized. Unlocking...` |
| 16:45:39.259 | hyprlock: `Locking session`, then **`WARN Unlock called, but not locked yet. This can happen when dpms is off during the grace period.`** |
| 16:45:39.276 | `onLockLocked called`; hypridle `Wayland session got locked` |
| 16:45:40.43 | hyprlock `Authenticating`: last state logged. The unlock was dropped and nothing retries |
| after | no `Unlocking session`, no exit; the label commands keep running (`Started hyprlock.sh` every second), so hyprlock is **alive but frozen on the lock screen** |

Not seen: no `SIGSEGV`, no coredump, no `pkill`, no `Main process exited`. The SIGKILL suspect of
section 3 is **not** what happened here (the first cycle exited cleanly with no kill).

### Root cause (supported by the log, fix not yet tested)

`hyprlock 0.9.7` starts its PAM conversation immediately, so the soos face check runs while the
lock is still being acquired. With a warm camera (idle timeout 10 s) the match completes in about
100 ms, so the PAM success arrives **before** the session is locked. hyprlock then calls unlock
too early, logs `Unlock called, but not locked yet`, ignores it, finishes locking and stays in
`Authenticating` with no further PAM attempt. The first cycle works because a cold camera needs
about 0.8 s, which is longer than the lock setup. It is the interaction of an instant match with a
locker that drops an early unlock.

### Side observation (unrelated to soos)

At the same time the kernel logs a Wi-Fi firmware crash loop (`rtw89_8852ce`: `SER catches error`,
`firmware failed to ack`, `Hardware restart was requested`). It is not linked to hyprlock but is a
system instability to keep in mind while testing.

### Impact (owner report, corrected)

Password entry does **not** work in this state: the owner reports that the password input of the
lock screen is dead (the machine itself is not frozen). This fits the log: hyprlock stays in
`Authenticating` after the dropped unlock, and the locker does not accept input while it believes an
authentication is in progress. An earlier note in this report said the password still worked; that
was a misreading and is corrected here. The only way out is a TTY (section below). No password
attempt appears in the journal, which is consistent with input being disabled.

### Recovery when frozen

From a TTY (`Ctrl+Alt+F2`) as the user:
`XDG_RUNTIME_DIR=/run/user/1000 pkill -x -USR1 hyprlock` (clean unlock). A last resort is
`pkill -x hyprlock` from the TTY, which can leave Hyprland on its "lockscreen crashed" screen.

### Candidate mitigations (untested)

1. Give hyprlock a short grace before PAM can succeed (for example a `sleep 0.5` in the lock
   wrapper before `hyprlock`, or the hyprlock `general:grace` option), to be validated.
2. Keep the camera cold between locks (lower `idle_timeout_secs` in `[pipeline]`), which only
   narrows the window.
3. Report upstream to hyprlock: an unlock requested before the lock is acquired is dropped instead of
   being applied once locked.
4. Possible soos follow-up: an optional minimum delay before a presence or PAM face `Allow` is
   returned to a screen locker. Not designed; would need an ADR.

## 8. Recovery and a second hyprlock core dump (2026-12-03 16:52 to 16:53)

- 16:52:37 the owner opened a TTY (`Getty on tty3`); the first login attempt failed
  (`FAILED LOGIN 1`, `pam_faillock` `deny = 3`), the second succeeded (16:52:52). soos refused face
  for `login` as designed (`caller_session_unresolved`, root PAM host with no logind session).
- 16:53:02 the stuck lock-screen process was terminated
  (`hyde-Hyprland-lockscreen.scope` ended after 7 min 23 s wall clock and 42.8 s of CPU; the
  scope was busy for those 7 minutes because the label commands kept running).
- 16:53:06 `systemd-coredump`: **a second `hyprlock` (PID 62992) died with SIGABRT**. It belongs to
  `session-4.scope`, the TTY session, with the plain command line `hyprlock`, so it is a copy that
  was started from the TTY (no Wayland display there), not the lock screen of the Hyprland session.
  The trace is `main` calling `abort` (`hyprlock + 0x2452b`, no symbols), which is what a locker does
  when it cannot connect to a compositor. **Considered unrelated to the race**: it does not
  reproduce the frozen `Authenticating` state. The core is kept in
  `/var/lib/systemd/coredump/core.hyprlock.1000.*.62992.*.zst` for later inspection.
- Hyprland (PID 2086) is still running afterwards and no `lockscreen crashed` line was logged.

Caution when testing: avoid more than two wrong passwords in a row (faillock `deny = 3`, 10 min).

## 9. Session wrap-up (2026-12-03, about 17:00)

- **After the TTY recovery the owner could not get back into Hyprland.** The compositor (PID 2086)
  and the graphical session (logind session 2, tty1, `Active=no` only because the owner was on tty3)
  were still alive. The stuck locker had been ended with a plain terminate (`Terminated` in the
  journal), not with `SIGUSR1`. A session-lock client that disappears without sending its unlock
  leaves Hyprland in its locked "lockscreen crashed" state, which refuses input until a new locker
  takes over. Recovery commands given: `loginctl activate 2`, then
  `hyprctl keyword misc:allow_session_lock_restore 1` and `WAYLAND_DISPLAY=wayland-1 hyprlock` from
  the TTY with `XDG_RUNTIME_DIR` and `HYPRLAND_INSTANCE_SIGNATURE` set. Xwayland keymap warnings at
  16:57 show the session came back to life. The owner chose to reboot by hand.
- **Lesson:** always end a stuck hyprlock with `pkill -x -USR1 hyprlock`, never with a plain
  `pkill`; consider `misc:allow_session_lock_restore = true` in the Hyprland config so a dead locker
  can be replaced (a user config change, not applied by this project).
- **Mitigation not applied yet.** The `[pipeline] idle_timeout_secs = 1` and `warmup_frames = 15`
  test was proposed but `/etc/soos/daemon.toml` still holds only `[preview]` and
  `[pipeline] sensor_preference = "prefer_rgb"`. A wrapper `sleep` before hyprlock was ruled out:
  the race is inside hyprlock.
- **Open items:** test the cold-camera mitigation after the reboot; report the dropped early unlock
  to hyprlock upstream; decide on a soos minimum-delay option (needs an ADR).
