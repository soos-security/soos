# Walkthrough 308 — Fail-closed socket directory checks

- **Date**: 2026-12-10
- **Issue**: GitHub #513 (review finding DIPCB-01, tracking #477; no backlog id) — **Branch**: `fix/daemon-socket-dir-mode`
- **Matrix criteria**: SDM1, SDM2, SDM3

## 1. Context

`pam_soos.so` trusts whatever listens on the socket path; only the mode of `/run/soos` stops a non-root process from
renaming the socket and answering `Allow`. The daemon refused only a world-writable directory, so a mis-provisioned
`0770 root:soos` directory passed, and `[socket] enforce_root_owner = false` was accepted with a real camera. The
shipped unit (`RuntimeDirectoryMode=0750`) is safe; the defect was the missing fail-closed check.

## 2. Change

- `crates/daemon/src/socket.rs` `open_and_validate_directory`: refuse `mode & 0o022` unless the sticky bit is set.
- `crates/daemon/src/config.rs` `DaemonConfig::validate`: refuse `enforce_root_owner = false` unless
  `use_mock_camera = true`, like `enforce_active_session`.
- `Docs/DAEMON.md` socket table updated.
- Deferred (deeper fix named in the issue): the PAM client checking the server's `SO_PEERCRED`.

## 3. Tests

`crates/daemon/tests/socket_dir_mode_tests.rs` (new): refused and accepted modes, and the configuration rule. Every
existing configuration with `enforce_root_owner = false` already sets `use_mock_camera = true`; no test changed.

## 4. Verification

- `cargo test -p soos-daemon --no-default-features --features system-onnxruntime --no-fail-fast`: all green; clippy clean.
