# Candid Review Report

- **Date**: 2026-12-10
- **Target Branch**: `fix/daemon-socket-dir-mode`
- **Base (merge-base)**: `6b4c002`
- **Reviewed-Diff-Fingerprint**: `9a718025ba9ac20d6fdd2f4f1a8db2d25de94fd511617c8e6e9698072249b8ce`
- **Audited Files**: AI/VERIFICATION_MATRIX.md, AI/walkthroughs/308_socket_dir_mode.md, Docs/DAEMON.md, crates/daemon/src/config.rs, crates/daemon/src/socket.rs, crates/daemon/tests/socket_dir_mode_tests.rs

## 1. Executive Summary

The change makes the daemon fail closed on a group- or other-writable socket directory (unless sticky) and on
`[socket] enforce_root_owner = false` outside the mock-camera harness (GitHub #513, DIPCB-01). The diff is small,
matches the issue, and breaks no shipped layout or harness found. No finding above SUGGESTION.

## 2. Test Changes (mechanical listing)

- Touched test files: only the new `crates/daemon/tests/socket_dir_mode_tests.rs` (added).
- Removed or changed assertions: none. New `#[ignore]`, `should_panic`, tolerance escape hatches: none. Inline test modules touched: none.
- The claim "no existing test changed" is confirmed by the patch.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Shipped layout: `RuntimeDirectoryMode=0750` (packaging/soos-daemon.service:40), Debian postinst and Arch install `chmod 0750 /run/soos`,
  scripts/install.sh (0750 root:soos), tests/docker/test_suite.sh:171, tests/distro/{arch,debian,fedora}*_test.sh and
  tests/physical/pam_integration_test.sh:209 all use 0750: pass the new check. PASS.
- Daemon tests build their directories with `tempfile::tempdir()` (0700) or an explicit 0750 (socket_hardening_tests.rs:30): pass.
- Sticky world-writable directory such as `/tmp`: a non-owner cannot rename or unlink the daemon's root-owned socket, and the socket
  node itself stays 0660 root:soos, so impersonation by rename is closed. Residual: before the daemon starts, an attacker could pre-create
  the node; the existing stale-node handling and fail-closed bind apply and are unchanged. PASS.
- The mask `0o022` plus sticky `0o1000` and `mode & 0o7777` in the message are correct; setgid/setuid bits do not bypass. PASS.
- `enforce_root_owner = false` rule mirrors `enforce_active_session`; placed before sub-validation; `use_mock_camera` read from the same file.
  Every in-repo user of `enforce_root_owner = false` in TOML (config_tests.rs:33, check_config_tests.rs:291) also sets
  `use_mock_camera = true`; struct-literal users (socket_tests.rs, socket_hardening_tests.rs) bypass `validate`. No docker/distro/packaging
  template sets the key. PASS.
- Scenario: `daemon.toml` with `socket_dir = "/tmp"` + real camera + root owner is still accepted (sticky); intended.

### PAM Concurrency & Deadlines
No PAM crate change. PASS.

### Panic Safety & Fail-Closed
No unwrap/expect/indexing added in production; both new checks return errors (fail closed). PASS.

### Test Integrity & Anti-Weakening
New tests cover modes 770/730/720/775/777/702 refused (all but 777 and 702 would have passed under the old code, so the test fails against it) and 700/750/755/1770/1777 accepted, plus the config rule both ways. PASS.

### Memory, Bounds & Secrets
No allocations, secrets or logging added. PASS.

### Supply Chain & Automation
No Cargo, CI or script changes. PASS.

### English-Only Policy
All added text is English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/daemon/src/socket.rs:79-82` — the mode check ignores POSIX ACLs (a `setfacl` write grant on a 0750 directory would
  not be seen). Out of scope for #513; could be noted in Docs/DAEMON.md or a follow-up.
- **[SUGGESTION]** `AI/walkthroughs/308_socket_dir_mode.md:25` — the deeper fix (PAM client checking the server `SO_PEERCRED`) is deferred;
  make sure a follow-up issue is linked in the PR.

## 5. Final Verdict
Gate evidence: daemon tests socket_dir_mode, socket, socket_hardening, config, check_config all green; clippy -D warnings clean; soos-invariants matrix_citations, walkthrough, daemon_docs 39 passed.
**VERDICT: APPROVED**
