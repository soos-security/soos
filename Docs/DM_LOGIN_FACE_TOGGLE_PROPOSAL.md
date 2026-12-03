# Proposal: Opt-In Toggle for Face Login at the Display Manager (SDDM)

- **Date**: 2026-12-03
- **Type**: Feature suggestion (not implemented, no ADR yet)
- **Host observed on**: Arch Linux, `sddm 0.21.0-7`, `soos-daemon` as a systemd system service
- **Related**: `Docs/SDDM_HYPRLOCK_SETUP_REPORT.md`, `Docs/PAM_MODULE.md` (Local Session Binding), `AI/DECISIONS.md` (2026-09-30 "Local Session Binding for Facial `Auth`"), `crates/daemon/src/session_policy.rs`

## 1. Observation

With the soos rule in `/etc/pam.d/system-auth`, the SDDM login screen does call `pam_soos.so`
(`[soos] Looking for face...`) but the daemon always refuses face and the password is used:

```
WARN Local-session policy refused auth request; password fallback
     peer_uid=0 target_uid=1000 reason="caller_session_unresolved"
SDDM: "[soos] Face verification unavailable."
```

`sddm-helper` runs as root and belongs to no logind user session yet, and the target user owns no
active local session, so the daemon denies (`SessionDenial::CallerSessionUnresolved`,
`TargetNoLocalActiveSession`). This is the documented, intended fail-closed behaviour: the
password path always keeps working. Face works for `sudo`, `hyprlock` and any host process that
already lives in the user's session or user manager.

## 2. Proposal

Add an **opt-in** daemon setting that lets a display manager login use face verification, and
leave the current behaviour unchanged when it is not set.

```toml
# /etc/soos/daemon.toml
[session_policy]
display_manager_login = false     # default: off, today's behaviour
display_manager_services = ["sddm"]   # PAM_SERVICE names allowed when the toggle is on
```

Design constraints, so the toggle bypasses only the one check that blocks the greeter and nothing
else:

1. **Default off.** An absent section or `false` keeps every current denial.
2. **Narrow scope.** When on, only the `CallerSessionUnresolved` / `TargetNoLocalActiveSession`
   denials are relaxed, and only when all of the following hold:
   - the PAM service is in `display_manager_services` (a bounded list, for example at most 8 entries,
     validated names, never wildcards);
   - the peer is root and its cgroup is the display manager's own system unit (for example
     `sddm.service`), read once from `/proc/<pid>/cgroup` with the existing bounded reader;
   - the login is on a local seat (no remote session, no `ssh`/`sshd` service);
   - the target UID is an enrolled, non-system account.
3. **Everything else still applies:** PAD consensus and match thresholds, rate limits,
   `pam_faillock` ordering (`preauth` runs before `pam_soos.so`), the telemetry event on failure,
   and `PAM_IGNORE` fallback on every error.
4. **Fail closed.** Unreadable cgroup, unknown unit, malformed config, or an invalid service list
   is a startup error naming the key (never the value), like the other strict tables.
5. **Bypass switches that already exist stay authoritative:** `/etc/soos/sddm.disable`,
   `/etc/soos/disabled`, and an `[presence]`-independent runtime flag such as
   `/etc/soos/dm-login.disable` (taking effect within one second without a restart) turn the toggle
   off at once.

## 3. Risks and open questions

- **Threat model.** Today a face at the greeter is impossible, so it adds a login path on a locked
  machine. A printed photo or screen replay is the main attack. The PAD must hold for that path;
  the IR PAD is currently uncalibrated (`Docs/IR_PAD_SPOOF_REPORT.md`), so this suggestion should
  stay RGB-only or wait for GitHub #172.
- **Keyring and key material.** A face login does not provide the password, so
  `pam_gnome_keyring` / `pam_kwallet5` cannot unlock the user's keyring or wallet at login. Users
  would see a prompt later. This is a real usability cost and must be documented.
- **Session binding intent.** The 2026-09-30 decision exists to stop a non-local or foreign caller
  from using the daemon as a face oracle. Relaxing it for a root display-manager helper changes a
  security decision, so it needs an ADR and an explicit owner sign-off, not a quiet code change.
- **Unverified assumption.** Whether the greeter has a logind session of class `greeter` that could
  be used instead of the cgroup match was not checked on this host. If it exists, binding to that
  session may be a tighter rule than trusting the unit name.
- **Other display managers.** GDM already has a documented path (`soos-admin gdm enable`). LightDM
  and others would be added to the service list only after hardware validation.

## 4. Implementation outline (if accepted)

Follows the project's 4-phase TDD cycle on a topic branch, for example `feat/dm-login-toggle`:

1. **Architect**: config type, `SessionDenial` relaxation point in `session_policy.rs`, cgroup
   classification for the display manager unit, ADR amending "Local Session Binding".
2. **Tester**: tests first (red): toggle off keeps every denial; on with `sddm` and a matching
   cgroup allows only the two relaxed denials; a foreign cgroup, remote session, unlisted service,
   unenrolled target and malformed config all stay refused; a `PAM_IGNORE` fallback test for the
   new path.
3. **Auditor**: no panics, bounded reads and list sizes, no secrets or frames logged, English only.
4. **Developer**: minimal code to go green, docs in `Docs/DAEMON.md`, `Docs/PAM_MODULE.md` and the
   SDDM report, and a walkthrough in `AI/walkthroughs/`.

## 5. Decision needed

Whether the owner accepts relaxing the Local Session Binding for a display manager at all. If not,
the supported setup stays: password on SDDM, face on `hyprlock`, `sudo` and an open session, with
`sudo touch /etc/soos/sddm.disable` to silence the unavailable-face message at login.
