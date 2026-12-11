# Walkthrough 339 — Retire the legacy push sender user unit

- **Date**: 2026-12-11
- **Issue**: GitHub #752 (follow-up of #605, review finding RPSHB-01, tracking #477; no backlog id) — **Branch**: `chore/retire-legacy-push-sender-unit`
- **Owner decision**: 2026-12-10, #605 Q4 a (document the user unit as unprotected and plan its removal; this change is that removal)
- **ADR**: 2026-12-11 "Retirement of the Legacy Push Sender User Unit" (amends ADR 2026-10-23 "Push Sender as a Sandboxed System Service")
- **Matrix criteria**: LPR1–LPR6 (PSS10, RSH1, RMC71 and RMC73 rows updated)

## 1. Context

The Web Push sender runs as the sandboxed system service `soos-push-sender@<uid>.socket` /
`soos-push-sender@.service` since ADR 2026-10-23. The older user unit `packaging/soos-push-sender.service`
stayed as a "root-free alternative": `scripts/install_remote.sh` built and installed it with its binary under
`~/.local/bin`, and `soos-remote` fell back to its socket `$XDG_RUNTIME_DIR/soos-push/push.sock` whenever the
system socket did not exist. That unit cannot get the egress IP filter planned for the system unit (#605): a
user service manager cannot attach the cgroup BPF program of `IPAddressDeny=` / `IPAddressAllow=` and ignores
those directives without a word. It also exits `226/NAMESPACE` on Ubuntu 23.10 and later. The fallback meant a
process listening on that per-user path, under the user's own uid, received every push request (endpoint and
encrypted payload) whenever the system service was absent.

## 2. Change

- `packaging/soos-push-sender.service`: removed.
- `scripts/install_remote.sh`: builds `-p soos-remote` only and installs its binary and unit only. A new
  `retire_legacy_sender` runs on install, update and `--uninstall`: when the unit, its `default.target.wants`
  link or `~/.local/bin/soos-push-sender` exists it runs `systemctl --user disable --now soos-push-sender.service`
  (best effort) and removes the three files, then says so; with nothing to retire it makes no `systemctl`
  call. The update try-restarts `soos-remote.service` alone. The next steps no longer offer
  `systemctl --user enable --now soos-push-sender`.
- `crates/remote/src/push.rs`: `push_socket_candidates` returns one candidate in each branch: the system socket
  `/run/soos-push/<uid>/push.sock` (peer uid 0) for the derived default, the explicit `push_socket_path`
  (peer uid = owner) otherwise. `crates/remote/src/config.rs` documents that the derived default only marks
  "no explicit path". `crates/remote/src/main.rs` is unchanged (an open colleague PR edits it); its comment
  on `push_wiring` still mentions the old fallback and should be refreshed when that PR lands.
- `scripts/setup.sh`: `installed_fingerprint` hashes the two companion files; the try-restart after an update
  names `soos-remote.service` alone; the plan line and the push sender `[SKIP]` messages no longer mention a
  user unit left in place; the "push is off" hint for the user unit is gone. The migration of a still-enabled
  user unit (`systemctl --user disable --now`) is kept for safety.
- `Docs/REMOTE_COMPANION.md` §2d: the fallback sentence and the user-unit drop-in recipe are replaced by a
  "user unit is retired" paragraph; the install section, the `push_socket_path` row and the troubleshooting
  table follow.

## 3. Tests

- New `tests/invariants/src/legacy_push_sender_retirement_contract.rs` (LPR1–LPR6). LPR2–LPR4 run the real
  `install_remote.sh` in a scratch checkout with stub `cargo` and `systemctl` on `PATH` (no host command is
  run) and an empty or seeded home.
- `crates/remote/tests/push_system_socket_tests.rs`: new `test_lpr5_default_path_never_tries_the_runtime_socket`.

### Test changes required by the issue

- `test_pss10_candidates_for_the_default_path`: expects one candidate (system socket) instead of two.
- `remote_push_contract`: `test_rmc_s35_sender_unit_is_sandboxed` lost its exact line set of the removed unit
  and became `test_rmc_s35_remote_unit_keeps_af_unix_only` (the `soos-remote.service` check is unchanged);
  `test_rmc_s39_push_is_documented` needs `soos-push-sender@` instead of the removed enable command;
  `test_rmc_s40_installer_installs_the_sender_without_enabling_it` became
  `test_rmc_s40_installer_never_enables_the_sender` (no build or install needles; uninstall and
  print-only checks unchanged).
- `remote_security_hardening_contract`: RSH1 reads the system unit, which carries the same lines (assertions
  unchanged); RSH12 no longer checks the removed unit's `ExecStart=`.
- `push_sender_system_contract::test_pss1_system_units_are_exact`: asserts the legacy unit is absent instead of
  kept.
- `install_lifecycle_contract::test_ilc11_*`: the try-restart line names `soos-remote.service` alone.
- `setup_user_phase_contract::test_set_u17_install_remote_uses_cargo_target_dir`: the sender binary is no longer
  installed. Setup-only changes: the `install_remote.sh` stubs of the setup harnesses and the copied repository
  files drop the sender unit.

## 4. Deferred

The binary's no-argument user mode (`RunMode::User`, `probe_sandbox`, `evaluate_sandbox`, `home_from_exe`,
`bind_socket`, `SENDER_EXE_HOME_RELATIVE`, rows RSH11 and RSH12) stays in `crates/push-sender`. Nothing starts it
any more and it still refuses to run outside the old sandbox (exit 78). Its removal is a separate push-sender
change. The issue text also listed RSH9, which is the unrelated preview placement row, so it is unchanged.
