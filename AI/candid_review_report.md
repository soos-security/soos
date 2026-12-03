# Candid Review Report

- **Date**: 2026-12-03
- **Target Branch**: `fix/admin-absolute-programs`
- **Base (merge-base)**: `af393bd`
- **Reviewed-Diff-Fingerprint**: `fc2815501e056284783e98b92a1e0efb5037bc710978c7534cd3661dc496b2b1`
- **Audited Files**: `AI/walkthroughs/281_admin_absolute_programs.md`, `Docs/PACKAGING_AND_PROVISIONING.md`, `crates/admin-cli/src/lib.rs`, `crates/admin-cli/src/logs.rs`, `crates/admin-cli/src/programs.rs`, `crates/admin-cli/src/status.rs`, `crates/admin-cli/src/user.rs`, `crates/admin-cli/tests/absolute_program_tests.rs`, `nix/package.nix`

Static review only.

## 1. Executive Summary

The change fixes GitHub #646 (XSUB-01): `soos-admin` no longer resolves `usermod`, `journalctl` or `systemctl` through the inherited `PATH`. Three absolute-path constants live in `programs.rs` and are used at the three spawn sites; `journalctl` additionally runs with `env_clear()` plus `LANG=C.UTF-8`. The paths are correct on Debian/Ubuntu (`/usr/sbin/usermod`, which is not in `/usr/bin` there), Fedora, openSUSE and Arch (`/usr/sbin` is a link to `/usr/bin`); `journalctl` and `systemctl` are in `/usr/bin` everywhere. `env_clear` does not break `journalctl`: it runs with `--no-pager` and piped stdout/stderr, so no pager, colour or terminal variable is needed; an unset `TZ` falls back to `/etc/localtime`. The Nix `substituteInPlace` block matches the exact string literals in `programs.rs` (including the double quotes), uses the same backslash-continuation style as the GUI block, and `--replace-fail` will catch drift. Only tests were added, no `unwrap`/`expect` in production code, everything is English. No CRITICAL or MAJOR issue.

## 2. Findings

1. **MINOR** - `test_xsub01_no_spawn_by_bare_program_name` uses a non-recursive `read_dir` on `src/` and a textual `Command::new("` match: a future `src/<subdir>/x.rs`, `Command::new( "x")` (formatting variant), `std::process::Command::new` through an alias, or a literal passed via a variable (as `status.rs` does with its `program` seam) would not be caught. The guard is a useful tripwire, not a proof; consider a recursive walk.
2. **MINOR** - `test_xsub01_journalctl_environment_is_cleared` slices the function body with `find("\n}\n")`, which depends on rustfmt layout; sound today, brittle against a refactor that moves the function. It also does not assert the `LANG` value.
3. **MINOR** - `LANG=C.UTF-8` relies on the locale existing: built into glibc 2.35+ and shipped by Debian/Ubuntu/Fedora/Arch/openSUSE; on an older glibc without it, `journalctl` silently falls back to the C locale, which is harmless for log text.
4. **SUGGESTION** - `status.rs` still accepts any program through the `inspect_systemd_unit_with` test seam (intentional, production caller passes the constant); `systemctl show` is not given `env_clear`, which is acceptable since it is a bounded property query, but clearing it too would be consistent hardening.
5. **SUGGESTION** - Walkthrough number 281 leaves a gap after 278 (279/280 presumably on other branches); confirm no collision at merge.
6. **SUGGESTION** - Nix: on NixOS `usermod` and `journalctl` resolve in `/run/current-system/sw/bin` only when `shadow` and `systemd` are in the system profile, which they are by default; no action needed.

**VERDICT: APPROVED**
