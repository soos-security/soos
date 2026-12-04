# Walkthrough 281 — `soos-admin` Spawns Helpers by Absolute Path

- **Date**: 2026-12-03
- **Issue**: GitHub #646 `XSUB-01` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/admin-absolute-programs`

## 1. Context & Objectives

`soos-admin` runs as root (`sudo soos-admin add-user`, the setup root phase) but spawned
`usermod`, `journalctl` and `systemctl` by bare name, so `execvp` searched the inherited
`PATH`. With `su` without `-` or a sudoers file without `secure_path`, a planted binary in a
caller-controlled `PATH` directory ran as root. `soos-gui` (GitHub #314) and `soos-remote`
already used absolute paths.

## 2. Changes

- `crates/admin-cli/src/programs.rs` (new): `USERMOD_PROGRAM` (`/usr/sbin/usermod`, present on
  Debian, Ubuntu, Fedora, openSUSE and, through the `/usr/sbin` link, Arch),
  `JOURNALCTL_PROGRAM` and `SYSTEMCTL_PROGRAM` (`/usr/bin`).
- `user.rs`, `logs.rs`, `status.rs`: spawn through these constants; `journalctl` also runs
  with a cleared environment (`LANG=C.UTF-8` only).
- `nix/package.nix`: rewrites the three paths to `/run/current-system/sw/bin`, like the GUI's.
- `Docs/PACKAGING_AND_PROVISIONING.md` §6.

## 3. Tests

`crates/admin-cli/tests/absolute_program_tests.rs`: the constants are absolute and name the
right program; no source file under `crates/admin-cli/src` spawns a string-literal program or
resolves `systemctl` by name; `journalctl` runs from the constant with `env_clear`.

## 4. Security Notes

No new privilege, input or output. A distribution that ships `usermod` outside `/usr/sbin`
now fails `add-user` with a clear spawn error instead of running whatever `PATH` finds.
