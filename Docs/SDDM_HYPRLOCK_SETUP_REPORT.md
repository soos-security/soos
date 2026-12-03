# SDDM and hyprlock Setup Report (Arch Linux)

- **Date**: 2026-12-03
- **Host**: Arch Linux (kernel 7.3.6), `sddm 0.21.0-7`, `hyprlock 0.9.7-4`, `soos-daemon` as a systemd system service
- **Follows**: `Docs/IR_CAMERA_POST_INSTALL_REPORT.md`, `Docs/IR_PAD_SPOOF_REPORT.md`
- **Status**: Applied on the host (2026-12-03): `system-auth` edited, face enrolled on the RGB sensor, `sudo` and face unlock confirmed working by the owner. SDDM and presence auto-unlock were not separately validated.

## 1. Current state

| Item | State |
|---|---|
| `pam_soos.so` | installed (`/usr/lib/security/pam_soos.so`) |
| soos rule in `/etc/pam.d/*` | **none**: `system-auth` is the stock pambase stack |
| Packaged snippet | `/usr/share/soos/pam/system-auth.snippet` exists (never placed in `/etc/pam.d`) |
| `/etc/soos/daemon.toml` | `[preview]` enabled for UID 1000, `[pipeline] sensor_preference` (see the PAD report; RGB is required for a passing PAD) |
| Enrolled face | none yet |

Both lockers reach the soos rule through the distribution base stack (`Docs/DISTRIBUTION_DEPLOYMENT.md` §5.3):

- `/etc/pam.d/hyprlock` → `login` → `system-local-login` → `system-login` → `system-auth`
- `/etc/pam.d/sddm` → `system-login` → `system-auth`

One edit of `/etc/pam.d/system-auth` therefore covers SDDM, hyprlock and also `sudo`.

## 2. Procedure

1. **Enroll first**, on the RGB sensor (the PAD rejects IR frames, see the PAD report):
   `sudo soos-enroll enroll ...`.
2. **Back up and edit `system-auth`** (§5.2 of the deployment guide). Keep a root shell open for the
   whole test so a mistake cannot lock the machine out:
   ```bash
   sudo -i
   cp /etc/pam.d/system-auth /etc/pam.d/system-auth.soos-backup
   cd <repo>
   diff /etc/pam.d/system-auth packaging/pam/arch/system-auth
   ```
   The diff must show exactly these four changes of the stock stack and nothing else:
   - insert `auth [success=4 default=ignore] pam_soos.so` after `auth required pam_faillock.so preauth`
   - insert `auth optional pam_soos.so event=password-failed timeout_ms=20` after the `pam_unix.so` line
   - `pam_systemd_home.so` jump `success=2` becomes `success=3`
   - `pam_unix.so` jump `success=1` becomes `success=2`

   If the diff matches, install the packaged result:
   `cp packaging/pam/arch/system-auth /etc/pam.d/system-auth`. If it shows anything else (a changed
   pambase), re-count the `success=4` jump by hand instead (the file must land on
   `auth optional pam_permit.so`).
3. **Test from the root shell**: `sudo -k; sudo true`, then lock with `loginctl lock-session` or run
   `hyprlock`.

Behaviour: a face match takes the same success path as a correct password (`pam_permit.so`,
`pam_env.so`, `pam_faillock.so authsucc`), a locked account still fails
(`pam_faillock.so preauth` runs first), and any non-match returns `PAM_IGNORE` so the password
still works.

## 3. hyprlock specifics

- Not validated on hardware: the PAM conversation is driven differently from `swaylock`, and the
  face check runs only when a password is submitted (Enter, including on an empty field).
- Automatic scan without a keypress needs presence auto-unlock (§5.5): wrap `hyprlock` in a script
  that sets `LockedHint` through `busctl ... Session SetLockedHint b true/false`, start it from
  `swayidle` (`lock` hook), and unlock with `unlock 'pkill -x -USR1 hyprlock'`. Lock with
  `loginctl lock-session`. Check with
  `busctl --system get-property org.freedesktop.login1 /org/freedesktop/login1/session/auto org.freedesktop.login1.Session LockedHint`.
- Scan-state label: append the block of `packaging/lockscreen/hyprlock-soos.conf` to
  `~/.config/hypr/hyprlock.conf` (needs `soos-lockstatus` on the locker's `PATH` and membership of
  the `soos` group; keep `update:500` or slower).
- Every empty-field Enter that is not a face match counts as one `pam_faillock` failure
  (default `deny = 3`, `unlock_time` 600 s), after which neither the face nor the password works
  until it expires. Presence also respects `pam_faillock` and expiry policy.

## 4. SDDM specifics

- No extra file to edit: SDDM goes through `system-login` and `system-auth`.
- Not validated on hardware: at login there is no active session yet, and the daemon applies a
  local-session binding rule to face requests (ADR 2026-09-30 "Local Session Binding for Facial
  `Auth`"). The expected worst case is `PAM_IGNORE` and a normal password login. This is unconfirmed;
  confirm on the machine before relying on it.
- Per-service switch that touches no PAM file: `sudo touch /etc/soos/sddm.disable`
  (`/etc/soos/disabled` disables every service, presence and soos-remote unlock).

## 5. Rollback

```bash
sudo cp /etc/pam.d/system-auth.soos-backup /etc/pam.d/system-auth
# or: scripts/uninstall.sh (restores the backup; refuses a stale one, GitHub #576)
```

Without touching PAM: `sudo touch /etc/soos/disabled`.

## 6. Verification checklist (to do)

1. `sudo soos-enroll enroll ...` succeeds on the RGB sensor.
2. The `diff` of step 2 shows only the four expected changes.
3. `sudo -k; sudo true` passes by face, and by password with the face absent.
4. `hyprlock`: Enter on an empty field unlocks by face; a wrong password fails once and logs one
   `PasswordFailed` event.
5. SDDM: a normal password login still works after a reboot of the display manager.
6. Optional: presence auto-unlock with the wrapper and the `swayidle` hooks (matrix PAU21, pending).
