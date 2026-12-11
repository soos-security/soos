# Walkthrough 344 — Dedicated soos polkit actions and `soos-admin face|presence`

- **Date**: 2026-12-11
- **Issue**: GitHub #758 (review finding GUI-08, part B; follow-up of #553, tracking #477) — **Branch**: `feat/gui-polkit-actions`
- **Owner decisions**: Q3, Q4 and Q5 of 2026-12-10 on #553
- **Matrix criteria**: GPA1–GPA12

## 1. Context

Every privileged soos-gui operation ran `pkexec <absolute program> <args>` and therefore showed the generic
`org.freedesktop.policykit.exec` dialog ("run a program as the super user"). The face and presence switches ran
`pkexec /usr/bin/touch` and `pkexec /usr/bin/rm -f --` on `/etc/soos/disabled` and `/etc/soos/presence.disable`
(assumption AS-2 of ADR 2026-10-13). A dedicated action cannot be bound to `touch` or `rm`: an
`org.freedesktop.policykit.exec.path` annotation there would put a soos message on every `pkexec rm`. The owner chose
(Q3) dedicated `soos-admin` subcommands, (Q4) a shipped `org.soos.policy` with `exec.path`, `auth_admin` without
`_keep` and soos messages, and (Q5) one action per binary.

## 2. Change

- `crates/admin-cli/src/feature_switch.rs` (new): `FeatureSwitch::{Face, Presence}`, `disable_feature` (creates the
  flag with `O_CREAT | O_EXCL`, then `fchmod` 0644; an existing entry of any type is already "off" for the daemon and
  is left as it is) and `enable_feature` (unlinks the flag, a link itself, never its target). Both idempotent.
- `crates/admin-cli/src/args.rs`, `main.rs`, `error.rs`: `soos-admin face|presence enable|disable`, no path option,
  refused before any change when the caller is not root (`AdminCliError::FeatureSwitch`).
- `crates/gui/src/feature_control.rs`: `system_flag_command` now returns
  `pkexec <bindir>/soos-admin face|presence disable|enable`; the error texts name the feature. `TOUCH_PROGRAM` and
  `RM_PROGRAM` are removed from `crates/gui/src/privileged.rs`.
- `packaging/polkit/org.soos.policy` (new): `org.soos.admin` (`/usr/bin/soos-admin`) and `org.soos.enroll`
  (`/usr/bin/soos-enroll`), `auth_admin` for any, inactive and active subjects.
- Installed as `/usr/share/polkit-1/actions/org.soos.policy` by `packaging/arch/PKGBUILD`,
  `packaging/rpm/soos.spec` (`%files` too) and `scripts/install.sh` (the Debian package's install step), only with
  the `/usr` prefix; `scripts/uninstall.sh` removes it without following a symbolic link.
- `AI/DECISIONS.md` (ADR 2026-10-13 amendment for #758, AS-2 closed), `Docs/GUI_APPLICATION.md` ("Dedicated polkit
  actions"), `Docs/PACKAGING_AND_PROVISIONING.md`.

## 3. Decisions taken without the owner

- The policy is installed only with the `/usr` prefix: polkit reads only `/usr/share/polkit-1/actions`, and the
  annotations name `/usr/bin`. Another prefix keeps the generic dialog instead of a templated policy file.
- The daemon pause switch keeps `pkexec /usr/bin/systemctl` and the generic dialog: binding an action to `systemctl`
  would relabel every `pkexec systemctl`. A future `soos-admin` daemon subcommand can move it under `org.soos.admin`.
- Audit trail: polkit's journal entry for the authorised `pkexec` command line plus the subcommand's `[OK]` line
  naming the flag path; no new logging channel.

## 4. Tests

- `crates/admin-cli/tests/feature_switch_tests.rs` (new, GPA1–GPA5): parsing, fixed paths equal to the daemon
  constants, create/remove/idempotence/mode, symbolic links, non-root refusal (skipped as root so a test never
  changes the host `/etc/soos`).
- `crates/gui/tests/feature_control_tests.rs`: `test_gpa6_no_gui_path_runs_coreutils_under_pkexec` (new). Two
  existing assertions changed because the issue requires the new behaviour: `test_obt_programs_are_absolute` no
  longer pins `TOUCH_PROGRAM`/`RM_PROGRAM` (removed) and checks they are gone;
  `test_obt_system_flag_commands_are_fixed_pkexec_vectors` pins the `soos-admin` vectors instead of touch/rm.
- `tests/invariants/src/polkit_actions_contract.rs` (new, GPA7–GPA12): a dependency-free XML reader checks the
  policy structure (and `xmllint --noout` when installed); the installer runs only against a staging directory.

Red phase: the invariants contract failed (7 of 7, no policy file) and the admin-cli tests did not compile (no
`feature_switch` module) before the implementation.

## 5. Verification

`cargo fmt --all -- --check`, `cargo clippy --locked -p soos-admin-cli -p soos-gui -p soos-invariants --all-targets
--all-features -- -D warnings`, `cargo test --locked -p soos-admin-cli -p soos-gui --all-features` and
`cargo test --locked -p soos-invariants --all-features`; the full workspace gate runs in the pull request CI. The
owner's host check (a real Polkit dialog showing the soos message after a package install) is not automated.
