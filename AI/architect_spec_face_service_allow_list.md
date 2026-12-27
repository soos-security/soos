# Architect Spec: Face Only for Known Login and Lock-Screen Services

- **Issue**: GitHub #927 (audit 2026-12-24, finding F-001); completes GitHub #512 `DIPC-04`
- **Branch**: `fix/elevation-allow-list`
- **Amends**: ADR 2026-12-03 "Face Is Opt-In For Privilege-Granting Services"
- **Extends**: `AI/architect_spec_face_service_scope.md` sections 2.1, 2.6 and 7

## 1. Problem

Under the shipped `[auth] elevation = "deny"`, dispatcher step 6f refuses a face `Auth` only when the
service is one of four names (and three aliases). The face line sits in the shared auth stack, so every
other privilege tool whose PAM file includes that stack still gets a face `Allow`: `doas`, `please`, and
also `chsh` and `chfn` (stock on Debian and Ubuntu, both include `common-auth`).

## 2. Owner decisions (2026-12-26)

1. **Allow list**, not a longer deny list. Under `"deny"`, only known login and lock-screen services
   (and the `soos-admin` diagnostic) reach the face; every other name falls through to the password.
2. **A dedicated key** for a lock screen that is not on the list, so that nobody has to reopen `sudo` for
   it. The key refuses `sudo`, `su`, `runuser`, `polkit-1`, `doas` and `please`.

## 3. Types and constants (`crates/protocol/src/service.rs`)

```rust
pub const ELEVATION_SERVICES: [&str; 6] = ["sudo", "su", "runuser", "polkit-1", "doas", "please"];
pub const FACE_SERVICES: [&str; 23] = [ /* section 4 */ ];
pub const MAX_EXTRA_FACE_SERVICES: usize = 16;

/// Exact, case-sensitive match on FACE_SERVICES; no alias, no prefix or suffix rule.
pub fn is_face_service(service: &str) -> bool;

/// 1..=MAX_SERVICE_LEN bytes of [A-Za-z0-9._-], no leading '.', and not an elevation service
/// (aliases included).
pub fn is_valid_extra_face_service(service: &str) -> bool;
```

`doas` and `please` join `ELEVATION_SERVICES` because that list now means "names that can never be in the
extra list and that never open a session". It is no longer what the default policy relies on.

## 4. The list

Every name is the string the program passes to `pam_start`, read in its upstream source on 2026-12-26,
except where stated.

| Kind | Services |
|---|---|
| Console and display managers | `login`, `gdm-password`, `sddm`, `lightdm`, `plasmalogin`, `greetd`, `ly`, `lxdm` (Arch file list), `cosmic-greeter` (also its lock screen) |
| Lock screens | `hyprlock`, `swaylock`, `swaylock-plugin`, `gtklock`, `waylock`, `i3lock`, `physlock`, `vlock`, `kde`, `xscreensaver`, `xfce4-screensaver`, `mate-screensaver`, `cinnamon-screensaver` (name of the package; the build constant was not read) |
| Diagnostic | `soos-admin` (default service of `soos-admin test-pam`; not a PAM host) |

GNOME's lock screen uses `gdm-password`. Quickshell's `PamContext` uses `login` unless the shell sets
`config`; a shell that sets its own name needs the extra key. `hyprlock` falls back to `su` when
`/etc/pam.d/hyprlock` is missing, and is then refused, as before.

Left out on purpose: `sshd` and `remote` (remote logins, already refused by the local-session policy),
autologin, greeter, fingerprint and smart-card services (no face rule), `chsh`, `chfn`, `passwd`, `cron`,
`cups`, `screen`, and the module's fallback name `pam_soos`.

## 5. Configuration (`[auth] extra_face_services`)

`AuthConfig` gains `extra_face_services: Vec<String>` (default empty) and loses `Copy`.

| Value | Meaning |
|---|---|
| absent or `[]` | only `FACE_SERVICES` |
| up to 16 valid names | added to the list, exact match |
| more than 16 names, or any name that fails `is_valid_extra_face_service` | hard config error naming the key, never the value; the daemon does not start and `--check-config` reports it |
| wrong TOML type | hard config error (`serde`) |

`"allow"` keeps accepting every service; the extra key then changes nothing.

## 6. Dispatcher step 6f

`Auth` && `elevation == Deny` && !`auth.accepts_face(service)` answers `Unavailable` / `PolicyRefused`
(PAM: `PAM_IGNORE`, password). Same place, same answer and same cost as today: after wire validation,
`SO_PEERCRED`, the local-session policy, lost mode and the proximity gate; before the attempt
reservation, the key relay and any camera wake.

The refused name used to be one of seven constants. It is now chosen by the peer, so the log line prints
it with `Debug` (`?`), which escapes control characters; it is already bounded to `MAX_SERVICE_LEN`.
The line names the key an owner needs for a lock screen.

## 7. Invariants

1. The check only refuses: it can never grant what an earlier step refused.
2. Unknown means password. No error path of the check reaches the pipeline.
3. The decision stays in the daemon; the PAM module is unchanged.
4. `FACE_SERVICES` and `ELEVATION_SERVICES` (aliases included) are disjoint.
5. A refusal never starts the security key relay (`wants_key` answers `None` for it), in every key mode.
6. `elevation = "allow"` gives the same answers as before.

## 8. Residual risks

- A root-written `service=` argument on a PAM line, or a privilege tool that calls itself `login`, still
  passes: the daemon sees only a name. Both need root or a tool built that way.
- A non-PAM client can claim a listed name; it obtains a verdict for itself only, as before.

## 9. Side effect

A `doas` or `please` accepted under `"allow"` is no longer recorded as the last way the session was opened
(`UnlockGrants`, GitHub #921), exactly like `sudo`. The verdict is unchanged.

## 10. Upgrade impact

A lock screen that is not on the list loses the face until its name is added. The password always works,
and the daemon's log line gives the exact name to add.

## 11. Size

`crates/daemon/src` was at 19,862 lines of the 20,000 allowed by BL7 when this was written (19,437 after GitHub #1031): the rules live in `soos-protocol` and
the daemon gets only the wiring.

## 12. Test hooks

- `crates/protocol/src/service.rs` unit and property tests.
- `crates/daemon/tests/it/face_service_scope_tests.rs` (real socket and dispatcher).
- `crates/daemon/tests/it/auth_elevation_config_tests.rs` (loader).
- `tests/docker/systemd_unit_acceptance_test.sh` part 7: the real `doas`, the real module and the real
  daemon under systemd, with `"allow"` as the control run. It runs in CI only when Docker is present.

Existing tests changed: the struct literal `AuthConfig { elevation: .. }` gets `..AuthConfig::default()`
in four fixtures, because the struct has a new field. No assertion changes.
