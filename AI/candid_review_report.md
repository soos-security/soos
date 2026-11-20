# Candid Review Report

- **Date**: 2026-11-20
- **Target Branch**: `chore/unit-hardening`
- **Base (merge-base)**: `0cce947`
- **Reviewed-Diff-Fingerprint**: `d2b9788765548dd8682d04638b1ff63a7df55f9bfa38164a977759513e9d2f02`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_unit_hardening.md`, `AI/walkthroughs/270_unit_hardening.md`,
  `Docs/MEMORY_PROTECTION_AND_SWAP.md`, `Docs/PACKAGING_AND_PROVISIONING.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/daemon/Cargo.toml`, `crates/daemon/src/main.rs`,
  `crates/daemon/src/mlock.rs`, `crates/daemon/tests/core_dump_protection_tests.rs`,
  `crates/daemon/tests/systemd_hardening_tests.rs`, `crates/remote/Cargo.toml`,
  `crates/remote/src/config.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`,
  `crates/remote/src/process_guard.rs`, `crates/remote/tests/config_permission_tests.rs`,
  `crates/remote/tests/process_guard_tests.rs`, `packaging/soos-daemon.service`,
  `packaging/soos-remote.service`, `tests/docker/systemd_unit_acceptance_test.sh`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/unit_hardening_contract.rs`

## 1. Executive Summary

Security review 2026-11-10 batch 15 (GitHub #492): #519 DRUN-01 (partial), #520 DRUN-02,
#593 RCAMB-02, #596 RCFG-01 (partial, accepted residual), #598 RCFG-03. The diff adds
`LimitCORE=0` to both units and a start-up `setrlimit(RLIMIT_CORE, 0, 0)` plus
`PR_SET_DUMPABLE 0` in both binaries (safe `nix` calls, no `unsafe`), `MemorySwapMax=0` and a
namespace-free seccomp subset to the `soos-remote` user unit, 18 `-`-prefixed
`InaccessiblePaths=` entries over root manager and varlink sockets in the daemon unit, and owner,
mode, `O_NOFOLLOW` and parent-directory checks on `remote.toml` (new `ConfigError::Insecure`,
exit 78). The two partial findings carry a written rationale (ADR 2026-11-20, walkthrough 270
section 9, Docs residual sections). No PAM code is touched. No existing test assertion is
changed. No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing from step 3)

Test files touched:
- `crates/daemon/tests/core_dump_protection_tests.rs` (new)
- `crates/daemon/tests/systemd_hardening_tests.rs` (additions only: one helper and three tests)
- `crates/remote/tests/config_permission_tests.rs` (new)
- `crates/remote/tests/process_guard_tests.rs` (new)
- `tests/docker/systemd_unit_acceptance_test.sh` (the expected-property array line is extended
  with `"LimitCORE=0"`, and one `InaccessiblePaths` check is added): strictly additive
- `tests/invariants/src/lib.rs` (new module registration) and
  `tests/invariants/src/unit_hardening_contract.rs` (new)

Removed or changed assertions (`^-` lines with assert, `#[test]`, proptest or should_panic):
**none**. New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): **none**.
Inline `mod tests` changes: **none**. The only removed line under `tests/` is the Docker array
line, re-added with one more expected value (stricter). No contract migration was needed; the
batch-3 default-migration exception is not used.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Caveat G302-02: looked for any directive in `packaging/soos-remote.service` that implies
  `PrivateUsers=` in a user manager. The added lines are `LimitCORE=` (rlimit),
  `MemorySwapMax=` (cgroup), `SystemCallFilter=`, `SystemCallErrorNumber=` and
  `RestrictNamespaces=` (seccomp only); none needs a mount or user namespace. UHD9 locks the
  whole forbidden family (Protect*, Private*, *Paths=, TemporaryFileSystem=, Root*, MountFlags=,
  CapabilityBoundingSet=). PASS.
- Seccomp allow list against needs: `soos-remote` spawns only `journalctl`
  (`crates/remote/src/journal.rs:852`); `execve`/`clone3`, `prctl`, `setrlimit`, sockets and
  epoll are in `@system-service`; a single allow-list line (UHD8) prevents a later deny list
  from removing them. PASS.
- `PR_SET_DUMPABLE 0` side effects: a non-dumpable process gets a root-owned `/proc/<pid>`.
  The daemon identifies the companion through `/proc/<pid>/cgroup` (`preview_peer.rs`,
  `session_policy.rs:461`), which is mode 0444 and not ptrace-gated, so the camera-view origin
  check keeps working. The daemon's own `/proc/self/fd/<fd>` use (`socket.rs:174`, `:199`) is
  same-thread-group access, which the kernel allows regardless of dumpability. `soos-remote`
  reads no procfs path. PASS.
- Daemon `InaccessiblePaths=`: nothing the daemon uses is hidden; the notify socket
  (`Type=notify`), journal, userdb (NSS), `/run/systemd/sessions` and the system bus (presence)
  stay reachable (UHD2 asserts it). The unit uses no `LoadCredential=`, so hiding
  `io.systemd.Credentials` is safe. Every entry has the `-` prefix, so a socket missing on an
  older systemd cannot fail the start. The 18-entry count in the Docs matches the unit. PASS.
- `remote.toml` checks: owner and mode on the open descriptor (`fstat`), `O_NOFOLLOW` mapped
  from `ELOOP` to `Insecure`; the parent-directory rule is identical to
  `credentials::check_parent_dir`, so no install the stores already accept is newly refused;
  `scripts/setup.sh` already writes the file through `umask 077` + `mktemp` and refuses a
  group/world-writable config directory. Both start-up reads (`main.rs:191`, `:201`) go through
  the checked function, and no other crate calls `load_config`. Read bits are deliberately
  allowed (the verifier's optional warning on `0o044` is not adopted; acceptable). PASS.
- Scope: limited to the five findings of #492 (units, start-up of the two binaries,
  `remote.toml` loading, docs). PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is untouched; no blocking call is added to any PAM path. PASS (not applicable).

### Panic Safety & Fail-Closed
- New production code has no `unwrap`/`expect`/`panic!`/indexing; `disable_core_dumps` maps
  errors to booleans and logs; `check_config_dir` maps every I/O error to `Unreadable` or
  `Insecure`. Tried: a missing parent gives `Unreadable`; a directory given as the config path
  gives `Unreadable` (tested); a dangling link gives `Insecure` (tested). No error path leads to
  an accepted configuration or to any `Allow`/`PAM_SUCCESS`. PASS.

### Test Integrity & Anti-Weakening
- The new tests fail without the fix: the `systemd_hardening_tests` additions fail on the base
  unit (no `InaccessiblePaths=`, no `LimitCORE=`); UHD5, UHD7, UHD8 and UHD9 fail on the base
  unit and mains; `config_permission_tests` does not compile against the base (`Insecure` and
  `load_config_with_android_for_uid` are absent), and its 0620, 0602, symlink and 0777-directory
  cases return `Ok` with the base logic; the core-dump tests read back `getrlimit` and
  `get_dumpable` instead of trusting the returned struct. PASS.
- Run locally with the batch build environment: `cargo test -p soos-remote` (every binary
  0 failed), `cargo test -p soos-daemon --test systemd_hardening_tests --test
  core_dump_protection_tests --test swap_protection_tests` (6, 2 and 10 passed),
  `cargo test -p soos-invariants` (928 passed), `cargo clippy -p soos-remote -p soos-daemon -p
  soos-invariants --all-targets -- -D warnings` clean, `cargo fmt --check` clean. UHD12 (Docker,
  systemd as PID 1) was not run locally; the matrix marks it pending and CI runs it.

### Memory, Bounds & Secrets
- The read stays bounded by `MAX_CONFIG_BYTES + 1` after the new checks. The new log lines are
  fixed text plus two booleans; no path, login, key or frame is logged. The `Insecure` message
  is fixed English text (tested). No `unsafe` is added (`process_guard.rs` is in a
  `forbid(unsafe_code)` crate and uses safe `nix`). PASS.

### Supply Chain & Automation
- Only change: `nix` gains the `process` and `resource` features of the workspace-pinned
  version (no new crate, no new source). No workflow change. PASS.

### English-Only Policy
- Code, comments, docs, ADR, walkthrough and matrix rows are English. Added lines were scanned
  for user names, home paths and private review material: none found. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/remote/src/config.rs:1096` — `check_config_dir` re-stats the parent
  by path (a linked parent is followed). This matches `credentials::check_parent_dir`, and the
  file itself is checked on its descriptor, so it is acceptable; an `O_DIRECTORY | O_NOFOLLOW`
  open of the parent would be stricter if the stores are tightened together later.
- **[SUGGESTION]** `crates/remote/src/main.rs:151` — the incomplete-protection warning does not
  say which layer failed (the daemon variant logs both booleans); logging them would help
  diagnosis.
- **[SUGGESTION]** The `soos-remote` seccomp filter and `MemorySwapMax=0` have no runtime
  evidence yet (the Docker part 4 checks the daemon unit's loaded properties; the user unit is
  not started under systemd in CI). A real-host check of the camera view and the
  failed-password alerts under the new filter should be recorded before closing #593 and #596.

## 5. Final Verdict

**VERDICT: APPROVED**
