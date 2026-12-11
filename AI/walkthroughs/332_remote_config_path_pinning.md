# Walkthrough 332 — Pin the remote companion's configuration path in its user unit

- **Date**: 2026-12-11
- **Issue**: GitHub #533 (security review 2026-11-10, finding G204-01, merged duplicate SETBB-02, tracking #477; severity LOW after verification) — **Branch**: `fix/remote-config-path-pinning`
- **Owner decisions**: 2026-12-10, #533 Q1 a (drop-in with an absolute `--config`), Q2 a (skip the companion phase on an environment mismatch), Q3 a (GUI left to GUI-04 #549), Q4 a (`passkeys list` names the paths), Q5 a (no `check-config`; a start-up `info` line)
- **ADR**: 2026-12-11 "Remote Companion Configuration Path Pinned in the User Unit"
- **Matrix criteria**: CPP1–CPP8

## 1. Context

`soos-remote.service` started `%h/.local/bin/soos-remote` without `--config`, so the service resolved
`remote.toml` and its passkey store from the systemd user manager's `XDG_CONFIG_HOME`/`HOME`. Setup,
`install_remote.sh`, `soos-gui` and the `passkeys` CLI resolve the same expression from their own
environment. With `XDG_CONFIG_HOME` exported only in a shell profile (or only in `environment.d`), setup
validated and reported one file (`[DONE]`) while the Internet-facing service kept loading another, and
`passkeys list` could read an empty store next to the wrong file.

## 2. Change

- `scripts/install_remote.sh`: installs the drop-in `soos-remote.service.d/soos-config-path.conf` next to
  the unit (`ExecStart=` reset, then `ExecStart=<HOME>/.local/bin/soos-remote --config <remote.toml>`,
  mode 0644, temporary file and rename, refused through a link). Paths outside letters, digits and
  `. _ / @ + -` are refused before the build, since `ExecStart=` would interpret spaces, `%` and `$`.
  `--uninstall` removes the drop-in and its directory.
- `scripts/setup.sh`: the same path rule (companion skipped as "unsafe path"); `check_manager_environment`
  reads `systemctl --user show-environment` (bounded) after the identity check, and in the "kept" branch
  of a user file without identity, and skips the companion when the manager's `HOME` or effective
  configuration directory differs or cannot be read. Per owner decision Q2 a this skips only the
  companion phase (`companion_skip_manager`: a `[WARN]` line with the reason, even with companion
  options), the rest of setup runs and keeps its exit status; a run that asks for no companion work
  never queries the manager. After
  `install_remote.sh` the unit is started or restarted only when the installed drop-in is byte-equal to
  `render_remote_dropin`; the drop-in is part of `installed_fingerprint`, so an update that adds it
  restarts a running unit.
- `crates/remote/src/main.rs`: `info!(config_path, credentials_path, "configuration loaded")` before the
  service starts; `passkeys list` prints `Configuration:` and `Passkey store:` lines, or
  `Passkey store not found at <path>.`; `passkeys remove` errors carry the store path.
- Docs: `Docs/REMOTE_COMPANION.md` (install, uninstall, passkey management),
  `Docs/PACKAGING_AND_PROVISIONING.md` (companion skip reasons and the drop-in check),
  `Docs/GUI_APPLICATION.md` (what is left to GUI-04).

## 3. Tests

- `tests/invariants/src/remote_config_path_pinning_contract.rs` (CPP1–CPP3, CPP8) runs the real
  `install_remote.sh` against a fake HOME with stub `cargo` and `systemctl`.
- `tests/invariants/src/setup_user_phase_contract.rs` (CPP4–CPP5). Setup-only harness changes: the stub
  `systemctl --user show-environment` answers the caller's `HOME`/`XDG_CONFIG_HOME` by default
  (`STUB_MANAGER_ENV`, `STUB_MANAGER_ENV_RC` override it), and the stub `install_remote.sh` writes the
  drop-in like the real one (`STUB_DROPIN_CONFIG` writes another path). The same two stub changes are made
  in `setup_deps_contract.rs`. `is_read_only_call` now also counts `systemctl --user show-environment` as
  read-only (the issue requires setup to ask the manager, a read-only query, during the dry run).
- Follow-up on the same branch (CI of PR #764): the first version refused the whole run (preflight
  error, exit 2) when companion options met an unreadable manager environment, which aborted the
  Docker case A1 of `tests/docker/setup_root_preview_test.sh`, whose emulated `systemctl --user` had
  no `show-environment`. Setup now skips only the companion; the Docker emulation answers
  `show-environment` with the test user's own `HOME`, as a real user manager does, so A1 still runs
  the companion. CPP4 asserts the skip-and-continue behaviour, and
  `test_cpp4_unreadable_manager_environment_skips_only_the_companion` covers a failed query and a
  manager without `HOME` (with `--camera-view on`: no companion file, no camera view section, exit 0)
  and a run without companion work that never queries the manager.
- `crates/remote/tests/phone_command_tests.rs` (CPP6–CPP7) runs the binary: the CLI output with and
  without a store, and the start-up line.

## 4. Not done here

- `soos-gui` still resolves `remote.toml` from its own environment (owner decision Q3 a, GUI-04 #549).
- The NixOS module declares its own unit; it is not pinned by this change.
- A hand-placed unit or drop-in of higher precedence that resets `ExecStart` again is not detected
  (ADR residual).
