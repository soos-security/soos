# hyprlock Crash During Auto-Unlock: Investigation Report

- **Date**: 2026-12-03
- **Host**: Arch Linux, Hyprland with HyDE, `hyprlock v0.9.7`, `hypridle`, `soos-daemon` as a system service
- **Follows**: `Docs/SDDM_HYPRLOCK_SETUP_REPORT.md`
- **Status**: **Open.** No crash was captured yet; one concrete suspect found in the user's idle configuration; nothing changed on the host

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
