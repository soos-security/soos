# Walkthrough 279 — Face Is Opt-In For Privilege-Granting Services

- **Date**: 2026-12-03
- **Issue**: GitHub #512 (`DIPC-04`, security review 2026-11-10, batch 9 / #486, part of
  tracking issue #477) — no backlog id (GitHub-only review finding) — **Branch**:
  `fix/face-elevation-default`
- **Matrix criteria**: FSS10, FSS11 (amended)
- **ADR**: "[2026-12-03] Face Is Opt-In For Privilege-Granting Services" (completes ADR
  2026-09-30 "Local Session Binding for Facial `Auth`", amendment 2026-12-02)

## 1. Context & Objectives

PR #674 shipped the mechanism: `[auth] elevation` (`allow` | `deny`) and the dispatcher's
step 6f, with the default left at `allow` pending an owner ruling. The owner has ruled:
privilege-granting services are opt-in, the default is `deny`.

Why it matters: `sudo` suppresses PAM module output, so with `allow` any process running as
the user can run `sudo` while the owner is in front of the camera and receive a silent root
approved by the owner's face. That is the entry point of CH-LOCAL-02 (HIGH): silent root, then
every biometric template decrypted with the adjacent `master.key`, then a swapped PAD model
and manifest for a photo-unlock backdoor.

## 2. What changed

- `crates/daemon/src/config.rs`: `DEFAULT_ELEVATION_POLICY` and `ElevationPolicy::default()`
  are `Deny`; `AuthConfig::default()` reads the constant, so there is one source of truth.
- `crates/daemon/src/dispatcher.rs`: comment and refusal log line updated; the log names the
  key to set. No logic change: step 6f already canonicalises through
  `soos_protocol::service::is_elevation_service` (the #560 alias table, shared with the PAM
  module), which is the reason no second matcher was written.
- Enforcement stays in the daemon on the `service` field, not in the PAM module: the daemon
  is the trust boundary, and a PAM-side-only check is bypassable by a caller that sets the
  field itself.
- Docs and text: `Docs/DAEMON.md` (`[auth]` table, example), `Docs/NIXOS.md`
  (`services.soos.settings`), `Docs/NETWORK_LOCK.md` (polkit prompt is password-only by
  default), `README.md`, `AI/ARCHITECTURE.md`, GUI onboarding text, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`.

## 3. Escape hatch

```toml
# /etc/soos/daemon.toml, then: systemctl restart soos-daemon
[auth]
elevation = "allow"
```

NixOS: `services.soos.settings = { auth.elevation = "allow"; };`.

## 4. Upgrade impact (stated plainly)

After the upgrade and a daemon restart, face `sudo`, `su`, `runuser` and polkit prompts stop
working until the owner adds the key above. PAM ignores the module and the password prompt
appears; nothing is migrated or announced. Lock screens, GDM and console login keep face.

## 5. Test accounting

- **Specification changed**: `test_dipc04_default_is_allow` became
  `test_dipc04_default_is_deny`; `test_dipc04_absent_or_empty_gives_the_default` and
  the `"deny"`/`"allow"` doc comments follow the new default;
  `test_dipc04_allow_default_lets_sudo_through` was replaced by
  `test_dipc04_explicit_allow_lets_every_elevation_service_through` (same property, now
  reached by opt-in, over all seven names). New: `test_dipc04_shipped_default_refuses_every_elevation_service`,
  `test_dipc04_shipped_default_does_not_affect_non_elevation_services`,
  `test_dipc04_documented_toml_example_reenables_sudo`.
- **Fixture only**: 34 `service: "sudo"` sites in 24 daemon test files (`Auth` requests that
  exercise the pipeline, admission, timing, evidence, rate limit or wire framing) now use
  `swaylock`. Under the new default they would be refused at step 6f; the ones expecting a
  refusal would have passed for the wrong reason. Event-only sites (`event_gate_tests`,
  `password_failed_evidence_offload_tests`) are not `Auth` requests and are untouched.

## 6. Residual risks

`allow` re-opens CH-LOCAL-02 for an owner who opts in. The switch is one key for four
services. The daemon cannot verify `service` for a non-PAM client, but only the `sudo` PAM
stack's own module turns a verdict into root. A privilege tool outside the four-name list is
not scoped.
