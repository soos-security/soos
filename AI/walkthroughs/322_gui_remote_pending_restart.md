# Walkthrough 322 — GUI remote rows show Unknown until a restart is confirmed

- **Date**: 2026-12-10
- **Issue**: GitHub #549 (review finding GUI-04, severity INFO, tracking #477; no backlog id) — **Branch**: `fix/gui-remote-pending-restart`
- **Matrix criteria**: RPR1–RPR9

## 1. Context

The tour derived remote unlock, Internet access, push alerts, camera view and offline alerts only from the keys of
`remote.toml`. `disable_remote` writes the file before `systemctl --user try-restart`; when the restart failed or was
not confirmed, an error message said so, but after closing and reopening the tour the row showed "Off" while the old
`soos-remote` process could still hold `allow_unlock = true` in memory. The verifier's cheaper fix was chosen over a new
effective-configuration endpoint on the Internet-exposed service.

## 2. Change

- `crates/gui/src/feature_control.rs`: `SystemFeatureExecutor` records the `CLOCK_MONOTONIC` time of each `remote.toml`
  write and clears it on a successful restart. While set, its refresh reads `companion_start_command()`
  (`ActiveState`, `SubState`, `ExecMainStartTimestampMonotonic`, 3 s, 1 KiB) and clears the mark when the unit is
  stopped, failed, auto-restarting, or its main process started after the write; otherwise the keys become
  `RemoteConfigState::Unconfirmed`. A retry of an already-off switch while marked runs the restart again.
  `probe_snapshot` itself is unchanged (still one unit read).
- `crates/gui/src/onboarding.rs`: new `RemoteConfigState::Unconfirmed(RemoteKeys)`: the five rows show "Unknown",
  "off" still routes to the executor, and "on" for the camera view treats an unconfirmed
  `camera_view = true` like a confirmed one (only the daemon `[preview]` command is shown, review suggestion).
- `Docs/GUI_APPLICATION.md`: "Unconfirmed restart shows Unknown".

Monotonic timestamps compare the GUI write with systemd's own `CLOCK_MONOTONIC` start time, so wall-clock steps do not
matter. Residuals: the mark does not survive a `soos-gui` restart, and the mismatched `XDG_CONFIG_HOME` scenario (which
the verifier found needs a hand-installed unit) is not handled. `app.rs` was not touched (#550 works there in parallel).

## 3. Tests

`crates/gui/tests/remote_pending_restart_tests.rs` (new, 13 tests) with a fake user manager keyed by command. The red
phase was the missing API (`companion_start_command`, `parse_main_start_monotonic`,
`RemoteConfigState::Unconfirmed`); the original issue regression (failed `try-restart` then "Off") is
`test_549_failed_restart_marks_remote_rows_unknown`.

## 4. Verification

`cargo fmt --all -- --check`, `cargo clippy -p soos-gui --all-targets --all-features -- -D warnings`,
`cargo test -p soos-gui --all-features` and `cargo test -p soos-invariants --all-features`; the full workspace gate
runs in the pull request CI.
