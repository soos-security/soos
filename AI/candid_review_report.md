# Candid Review Report

- **Date**: 2026-12-12 (re-review after the rebase onto `2d5e3e44`, PR #764, and the rustfmt commit `cc3cbdcb`)
- **Target Branch**: `fix/pam-peer-auth-and-service-scope`
- **Base (merge-base)**: `2d5e3e44`
- **Reviewed-Diff-Fingerprint**: `7f0a364d7f6b2d7c5ae2df3bb81d95d9e16008f536679abc853d0020f74920ff`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/walkthroughs/351_pam_daemon_peercred.md, AI/walkthroughs/352_lost_mode_dead_man_rule.md, Docs/DAEMON.md, Docs/IPC_PROTOCOL.md, Docs/PAM_MODULE.md, crates/daemon/src/config.rs, crates/daemon/src/dead_man.rs, crates/daemon/src/dispatcher.rs, crates/daemon/src/lib.rs, crates/daemon/src/main.rs, crates/daemon/src/presence/worker.rs, crates/daemon/tests/dead_man_presence_tests.rs, crates/daemon/tests/dead_man_rule_tests.rs, crates/daemon/tests/face_service_scope_tests.rs, crates/daemon/tests/stalled_conversation_tests.rs, crates/pam/Cargo.toml, crates/pam/src/config.rs, crates/pam/src/ipc.rs, crates/pam/src/lib.rs, crates/pam/tests/common/mod.rs, crates/pam/tests/daemon_peer_cred_tests.rs, crates/pam/tests/deadline_uid_tests.rs, crates/pam/tests/ipc_tests.rs, crates/pam/tests/pam_feedback_tests.rs, crates/pam/tests/pam_handle_tests.rs, crates/pam/tests/pam_silent_tests.rs, crates/pam/tests/pcx_client_tag_tolerance_tests.rs, crates/pam/tests/remote_host_tests.rs, crates/pam/tests/request_before_conversation_tests.rs, crates/pam/tests/response_expiry_tests.rs, crates/pam/tests/setcred_password_succeeded_tests.rs, crates/pam/tests/strict_decode_tests.rs, crates/pam/tests/uid_resolution_fail_closed_tests.rs, crates/pam/tests/wire_tag_tests.rs, tests/invariants/src/daemon_docs_contract.rs, tests/invariants/src/lib.rs, tests/invariants/src/pam_daemon_peer_contract.rs

## 1. Executive Summary

Two changes. (1) GitHub #731: `pam_soos.so` reads `SO_PEERCRED` of the server end right after
`connect_with_timeout` and before the nonce or any byte is written, in both client exchanges
(`authenticate_before_with_progress`, `notify_event`), and refuses any UID other than
`PamConfig::daemon_uid` (default `DAEMON_UID` = 0) with `IpcError::UntrustedDaemon` mapped to
`PAM_IGNORE`. The expected UID can be changed only in code or through the opt-in, never-default
`test-daemon-uid` feature. (2) GitHub #486/#570: an opt-in dead-man rule
(`[lost_mode] auto_arm_after_hours`, 0 = off) arms the existing root-clearable lost-mode latch
after N hours on `CLOCK_BOOTTIME` without a face `Allow`, a presence unlock, or a root-peer
`PasswordSucceeded`.

**Rebase check (onto PR #764).**
- The 39-file diff covers the same files as before the rebase. #764 touched only
  `crates/remote`, scripts, packaging, docs and other invariant modules; none of them is a PAM or
  daemon source file of this branch.
- Nothing was lost or duplicated:
  - Each of the two ADR entries appears exactly once in `AI/DECISIONS.md`.
  - The DPK1–DPK11 and DMR rows have no duplicate ID in `AI/VERIFICATION_MATRIX.md`.
  - The matrix diff has no removed lines.
  - `mod pam_daemon_peer_contract;` is declared once in `tests/invariants/src/lib.rs`, with no
    duplicate module name.
  - Walkthroughs 351 and 352 follow #764's 350 without a collision.
- After the rebase, no file under `scripts/`, `packaging/`, `tests/docker/`, `tests/distro/`,
  `.github/` or the root `Cargo.toml` names `test-daemon-uid` or `daemon_uid=`, so DPK9 still
  holds. The `expected_daemon_uid` of #764 in `crates/remote/src/camera_ipc.rs` is a separate
  client and outside the DPK9 scan.

**Delta `cc3cbdcb`** (`cargo fmt --all` output only): rustfmt moves the unchanged four-line `pam_daemon_peer_contract` block (doc comment, `#[cfg(all(test, unix))]`, `mod`) to its sorted position in `tests/invariants/src/lib.rs`. The module is still declared exactly once, and no other change was made.

No CRITICAL or MAJOR finding. Four MINOR/SUGGESTION items, none of which fails open.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- **Removed or changed assertions**: **none**.
- **New escape hatches**: 28 `#[cfg_attr(not(feature = "test-daemon-uid"), ignore = "...")]`
  attributes on C-entry tests that need a daemon answer from a test-user mock. Each one has the
  feature condition, so `--all-features` (CI, `save.sh`) runs them all. They have no
  unconditional `#[ignore]` and no `#[cfg(any())]`, and their bodies and assertions are
  unchanged. Without the feature they would pass vacuously on the new refusal. **Accepted.**
- **Setup-only changes**: the fixtures' expected daemon UID is set to the test user's EUID
  (`daemon_uid` field or the `daemon_uid=` argument). No assertion is touched. **Accepted.**
- `tests/invariants/src/daemon_docs_contract.rs`: the table list grows from 12 to 13 with
  `LostModeConfigFile`, which extends the contract.
- **New tests**: DPK1–DPK7 (real `SO_PEERCRED`), DPK8–DPK11 (static), DMR1–DMR17, and the
  inline boundary and proptest tests. All of them use tempdirs and injected clocks; none runs a
  privileged host command.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Impostor listener at `socket_path`**: the listener gets zero bytes, because
  `verify_daemon_peer` runs before any write (`crates/pam/src/ipc.rs`, both exchanges). PASS.
- **`daemon_uid=1000` in `/etc/pam.d` on a production build**: the stub turns it into
  `UnknownArgument` and the UID stays 0. PASS.
- **Production reach of `test-daemon-uid`**: no default feature, not named by any packaging,
  install, Docker, distro or CI file, and used only in debug test builds (the same exposure as
  `fault-injection`). PASS.
- **Daemon service user**: `User=root`, and the Docker and distro mock daemons run as root.
  PASS.
- **`auto_arm_after_hours` values**: `-1`, `8761`, `"24"` and `1.5` are rejected with the key
  named, not the value; `0` means off. PASS.
- **Clearing lost mode**: no new path. The rule only arms the latch (DMR12). PASS.
- **Countdown reset by an unprivileged peer**: refused; only a root peer can reset it (DMR15).
  PASS.

### PAM Concurrency & Deadlines
One non-blocking `getsockopt`, with no thread and no Tokio. syslog only, nothing on stdout or
stderr. PASS.

### Panic Safety & Fail-Closed
- The new PAM code has no `unwrap`/`expect`.
- Unreadable or short credentials give `UntrustedDaemon`, which returns `PAM_IGNORE`.
- The `unsafe` block sits in the `pam` adapter crate with a SAFETY comment.
- The dead-man stamp fails closed: an invalid, oversized or non-regular stamp counts from
  boot, and a stamp from the future is clamped to now.
- If arming fails after the window has expired, `enforce` returns `true`.
- A poisoned mutex is recovered, not a panic.

PASS.

### Test Integrity & Anti-Weakening
See §2. DPK4 and DPK5 would catch an inverted check; DMR6, DMR13 and DMR16 would catch a rule
that never arms. PASS.

### Memory, Bounds & Secrets
- Stamp read: 32-byte cap, `symlink_metadata`, and a regular-file check.
- Stamp write: `create_new` at 0640, then `rename`.
- Logs: UIDs and the window in hours only.

PASS.

### Supply Chain & Automation
No dependency or workflow change. PASS.

### English-Only Policy
PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/daemon/src/dead_man.rs` (`record_success` and `write_stamp`): the mutex is
  released before the stamp is written, and the temporary name `dead-man-stamp.tmp` is fixed.
  If the dispatcher and the presence worker record a success at the same time, one write can
  fail or an older value can land last. The worst case is a warning or a stamp that is slightly
  too old, which errs toward arming sooner. The in-memory countdown stays correct.
- **[MINOR]** `crates/daemon/src/dead_man.rs` (`record_success`, `enforce`): synchronous tmpfs
  I/O runs on Tokio worker threads; `spawn_blocking` would be cleaner.
- **[SUGGESTION]** `crates/daemon/src/dispatcher.rs` (`apply_password_succeeded`): a root-peer
  `PasswordSucceeded` for any account resets the countdown, not only the owner's.
- **[SUGGESTION]** `crates/daemon/src/dispatcher.rs` (step 8f-1): an `Allow` from a face match
  that straddles the window expiry still records a success. The gap is at most one request
  deadline.
- **Remaining (out of scope, already in the ADR)**: `soos-admin test-pam` does not check the
  daemon end yet.

## 5. Final Verdict

**VERDICT: APPROVED**
