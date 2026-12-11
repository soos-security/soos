# Walkthrough 351 — the PAM client authenticates the daemon end with `SO_PEERCRED`

- **Date**: 2026-12-11
- **Issue**: GitHub #731 (follow-up of #513, review finding DIPCB-01) — **Branch**: `fix/pam-daemon-peercred`
- **Matrix criteria**: DPK1–DPK11
- **ADR**: 2026-12-11 "PAM Client Authenticates the Daemon End With `SO_PEERCRED`"

## 1. Context

The fix for #513 hardened the daemon side of the socket: `soos-daemon` refuses a socket directory
that is writable by group or others (unless sticky) and refuses `[socket] enforce_root_owner = false`
outside test harnesses. The PAM client still trusted whatever listened on `socket_path`.
`crates/pam/src/ipc.rs` `connect_with_timeout` never looked at the server end, so the module's safety
still depended on how `/run/soos` was provisioned. That includes things the mode check cannot see, such
as a POSIX ACL (`setfacl`) that grants write access to an otherwise `0750` directory. A process able to
create the socket could answer `Allow` to every request.

## 2. Decision

The owner decisions file of 2026-12-10 has no section for #731. The issue's own proposal was applied,
and the open choices were settled under the owner's standing instruction to take the safest option
(recorded in the ADR):

- **Check**: right after the connect, before the nonce is drawn or a byte is written, read
  `SO_PEERCRED` of the server end. The kernel records it at `listen()` time, so the listener cannot
  forge it. If the UID is not the expected one (root), or the credentials cannot be read, the exchange
  stops: `PAM_IGNORE`, no conversation message, nothing sent, one warning line in the
  authentication log.
- **Events too**: the best-effort `PasswordFailed` and `PasswordSucceeded` events run the same check,
  so a password outcome, UID and service never reach an impostor.
- **Test injection**: the tests run unprivileged, so their mock daemons are owned by the test user.
  The expected UID is a `PamConfig` field (`daemon_uid`) that code sets. It is not a production PAM
  argument. The tests that drive the C entry point cannot set a field, so the opt-in feature
  `test-daemon-uid` adds the argument `daemon_uid=<uid>`. The feature follows the `fault-injection`
  model: never a default, never named by a build or packaging file.
- **Rejected**: a self dev-dependency that turns the feature on for every test build. With it,
  `cargo test --release` would leave a release `libpam_soos.so` that accepts `daemon_uid=` in
  `target/release`, the directory `scripts/install.sh` installs from. Also rejected: trusting the
  socket file's owner (an impostor owns its own file), a process-global override (production code able
  to lower the expected UID), and an environment variable (the invoker of a setuid PAM host controls
  it).

## 3. Change

- `crates/pam/src/config.rs`: `DAEMON_UID` (0) and `PamConfig::daemon_uid` (defaults to it).
  `apply_test_daemon_uid_arg` parses `daemon_uid=` only under `#[cfg(feature = "test-daemon-uid")]`.
  The production stub consumes nothing, so the argument is reported as unknown.
- `crates/pam/Cargo.toml`: the `test-daemon-uid = []` feature, documented as test-only.
- `crates/pam/src/ipc.rs`: `daemon_peer_uid` makes one `getsockopt(SO_PEERCRED)` call and treats a short
  structure as an error. `verify_daemon_peer` returns `IpcError::UntrustedDaemon { peer_uid,
  expected_uid }`. `authenticate_before_with_progress` and `notify_event` call it right after
  `connect_with_timeout`. `security_log_message` gives the warning line with both UIDs.
- `crates/pam/src/lib.rs`: `log_event_rejection` logs security rejections of the event path. Plain
  unavailability stays silent, as before.
- `Docs/PAM_MODULE.md` §2 item 6 (new; former item 6 is now 7) and `Docs/IPC_PROTOCOL.md` §8 step 5.
- `tests/invariants/src/pam_daemon_peer_contract.rs`: DPK8–DPK11.

## 4. Tests

- New `crates/pam/tests/daemon_peer_cred_tests.rs` (DPK1–DPK7). It was red before the
  implementation (missing field, functions and variant). An impostor UID is simulated as
  `euid + 1` against a listener the test owns. The genuine daemon is simulated with the test's own
  UID.
- **Setup-only changes to existing tests** (no assertion changed): every test that talks to a mock
  daemon now expects that daemon's UID, the test user. For the `PamConfig` literals and the
  `parse_cstrs` results, the setup sets `daemon_uid` to `fixture_daemon_uid()` (the effective UID). The
  C entry point argument lists append `daemon_uid=<euid>`. This applies to the `soos-pam` integration
  tests and to `crates/daemon/tests/stalled_conversation_tests.rs`. Without the feature, the 27 C
  entry point tests that need an answer from such a mock carry
  `#[cfg_attr(not(feature = "test-daemon-uid"), ignore = "...")]`. Otherwise they would pass vacuously
  on the new refusal. With `--all-features` (the workspace gate and CI) all of them run.
- The Docker PAM matrix is unchanged. Its mock daemon runs as root, which matches the default.

## 5. Remaining

`soos-admin test-pam` imitates the PAM client as a root diagnostic and does not check the daemon end
yet. That is a possible follow-up; it does not change what `pam_soos.so` accepts.
