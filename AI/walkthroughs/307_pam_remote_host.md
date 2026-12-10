# Walkthrough 307 — PAM module stays silent for remote clients

- **Date**: 2026-12-10
- **Issue**: GitHub #562 (review finding PAM-05, tracking #477; no backlog id) — **Branch**: `fix/pam-remote-host-silent`
- **Matrix criteria**: PRH1, PRH2, PRH3

## 1. Context

`pam_soos.so` never read `PAM_RHOST`, so every remote PAM host (sshd, xrdp, cockpit) contacted the daemon, which
refused it through its session binding, and the module sent "[soos] Looking for face..." and "[soos] Face verification
unavailable." through the conversation. OpenSSH keyboard-interactive relays these to the client before
authentication: an Internet client learned that soos is installed and whether the daemon runs.

## 2. Change

- `crates/pam/src/lib.rs`: `PamFeedback::remote_host` (default `None`, so test doubles compile unchanged; the
  `PamHandle` adapter reads `PAM_RHOST`) and `is_remote_host`. In `authenticate_flow`, after the disable flags and
  before the UID resolution, any connection or message, a remote client gets `PAM_IGNORE` and a syslog info line.
- `Docs/PAM_MODULE.md` §2 documents the pre-check; the daemon session binding stays authoritative.

## 3. Tests

`crates/pam/tests/remote_host_tests.rs`: remote values never contact a non-blocking listener and send no message;
absent, empty and loopback values still get the daemon's verdict; the classifier.

## 4. Verification

- `cargo test -p soos-pam --all-features --no-fail-fast`: all green; clippy clean.
- `cargo test -p soos-invariants -- pam`: 106 passed.
