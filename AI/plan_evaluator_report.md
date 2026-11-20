# Plan Evaluation Report
- **Date**: 2026-11-20
- **Issue**: GitHub #492 — unit sandboxing and core-dump protection (security review 2026-11-10, batch 15; findings #519, #520, #593, #596, #598; no `AI/BACKLOG.md` id)
- **Branch**: `chore/unit-hardening`
- **Base commit**: `0cce947`
- **Spec**: `AI/architect_spec_unit_hardening.md`

Read: the five finding issues (summaries, recommendations, verifier corrections, caveat
`G302-02`), `packaging/soos-daemon.service`, `packaging/soos-remote.service`,
`crates/daemon/src/mlock.rs`, `crates/daemon/src/main.rs`, `crates/remote/src/main.rs`,
`crates/remote/src/config.rs`, `crates/remote/src/credentials.rs` (store checks),
`crates/daemon/src/session_policy.rs`, `crates/daemon/src/socket.rs`, the unit invariants
(`remote_companion_contract`, `remote_push_contract`, `remote_passkey_contract`,
`remote_offline_contract`, `presence_unlock_contract`, `installer_templates_contract`),
`tests/docker/systemd_unit_acceptance_test.sh`, systemd.exec(5).

## 1. Coverage Matrix

| Acceptance line / TDD test | Spec element | Status |
|---|---|---|
| #519 regression: unit hides `/run/systemd/private` (`InaccessiblePaths=`) | §2.1, UHD1 | Covered |
| #519 keep `/run/systemd/notify` reachable (verifier) | §1 C3, UHD2 | Covered |
| #519 real-systemd refusal of `StartTransientUnit` from inside the sandbox | §2.1 residual: bus kept for presence, refusal impossible without the daemon split | Deferred (L effort, documented residual) |
| #520 unit contains `LimitCORE=0` | §2.2, UHD3 | Covered |
| #520 dumpable/RLIMIT_CORE after start (verifier: RLIMIT_CORE is the effective one) | §2.2, UHD4, UHD5 | Covered |
| #520 memory document names the core-dump control and hibernation | §2.2, UHD11 | Covered |
| #593 unit `LimitCORE=0` and `MemorySwapMax=0` | §2.3, UHD8 | Covered |
| #593 `main.rs` calls `set_dumpable(false)` before the server starts | §2.3, UHD6, UHD7 | Covered |
| #593 §2f "No recording" amended | §2.3, UHD11 | Covered |
| #596 seccomp-only subset (verifier: namespace-free list) | §2.4, UHD8 | Covered |
| #596 mount sandbox (`ProtectHome=tmpfs`, `ProtectSystem=strict`, `PrivateDevices=yes`, `InaccessiblePaths=` docker.sock) | Excluded by caveat `G302-02` / C1 in a user unit; UHD9 forbids it | Deferred (accepted residual, ADR amended) |
| #598 symlink and `0620` config refused | §2.5, UHD10 | Covered |
| #598 owner, parent directory, fstat on the fd, both `main.rs` reads | §2.5, UHD10 | Covered |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| daemon unit has no `LimitCORE=` / `InaccessiblePaths=` | `packaging/soos-daemon.service` | absent | Yes |
| daemon reads `/proc/<pid>/cgroup` only (0444, unaffected by a non-dumpable peer) | `crates/daemon/src/session_policy.rs:461,471` | `join("cgroup")` | Yes |
| daemon resolves the `soos` group through NSS (userdb must stay reachable) | `crates/daemon/src/socket.rs:140` | `Group::from_name` | Yes |
| daemon uses `/proc/self/fd/N` (same-process access, allowed when non-dumpable) | `crates/daemon/src/socket.rs:174,199` | yes | Yes |
| account-guard sources must not be hidden | `presence_unlock_contract.rs:1054-1076` | `/run/dbus`, `/etc/shadow`, … | Respected (no listed path under them) |
| remote unit sandbox = 8 directives, `AF_UNIX` only | `packaging/soos-remote.service` | yes | Yes |
| remote unit invariants only require lines, never forbid seccomp/limits | `remote_companion_contract.rs:710`, `remote_push_contract.rs:533`, `remote_passkey_contract.rs:414`, `remote_offline_contract.rs:118` | required lines + `ProtectHome` ban | Yes (additions compatible) |
| `load_config_with_android` opens without `O_NOFOLLOW`, checks `is_file` only | `crates/remote/src/config.rs:1028-1042` | yes | Yes |
| stores use process `getuid()` and `mode & 0o077` / parent `0o022` | `crates/remote/src/credentials.rs:405,432`, `main.rs:150` | yes | Yes |
| setup creates the config dir under `umask 077` and refuses a group/world-writable one; writes the file 0600 | `scripts/setup.sh:2056,3221,3242` | yes | Yes |
| existing config tests write files under the test umask (0644 at 022) in a 0700 tempdir | `crates/remote/tests/config_tests.rs:525`, `android_app_tests.rs:386` | yes | Yes (accepted by the new rule) |
| `nix` 0.29 offers safe `prctl::set_dumpable`/`get_dumpable` (feature `process`) and `resource::setrlimit`/`getrlimit` (feature `resource`) | registry source `nix-0.29.0` | yes | Yes |
| `@system-service` contains `execve`, `clone3`, `vfork`, `pidfd_open`, `prctl`, `setrlimit`, `prlimit64`, `socket`, `sched_getaffinity` | `systemd-analyze syscall-filter` | yes | Yes |
| `SystemCallFilter=`, `RestrictNamespaces=`, `Limit*=`, `MemorySwapMax=` carry no implicit `PrivateUsers=` note | systemd.exec(5) | none | Yes |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario: masking `/run/systemd/userdb` would break `Group::from_name("soos")` on
  hosts that resolve groups through nss-systemd and the socket bind would fail. The spec keeps
  userdb, notify, journal and sessions reachable (C3) and UHD2 pins it.
- Failure scenario: a socket created after the daemon started is not masked. Accepted: the
  listed sockets exist from early boot; the residual is documented.
- The bus pivot remains (§2.1); the plan states it instead of claiming containment. Correct.

### Pillar 2 — PAM deadline & concurrency
- No PAM change. `disable_core_dumps` is two non-blocking syscalls at start-up.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario: `setrlimit` refused under a foreign seccomp drop-in → the services must
  still start (defense in depth). The plan logs `warn` and continues; no `unwrap`.
- `remote.toml` failures keep exit 78 (`ConfigError` → `EXIT_CONFIG`), never a default config.

### Pillar 4 — Dependencies
- Only new `nix` features on an existing dependency; `Cargo.lock` unchanged; no `unsafe`.

### Pillar 5 — Data confidentiality
- The new warnings have fixed text; no path, uid or mode value of the host is logged.

### Pillar 6 — Test integrity
- Every new test fails before the implementation (missing directives, missing functions,
  missing `ConfigError::Insecure`). No existing test is modified; the stricter loader accepts
  every file the existing tests write (0644 file in a 0700 tempdir).
- Test power: UHD10 uses `0620` (group write only) and `0602` (other write only) so a check of
  `0o002` or `0o020` alone fails one case; the owner case runs through the explicit-uid entry
  point, so a check that ignores the owner fails.

## 4. Findings

| Id | Severity | Finding | Resolution |
|---|---|---|---|
| P1 | minor | `MemorySwapMax=0` is silently ignored without memory delegation to the user manager | documented residual (§2.3) |
| P2 | minor | #519 and #596 can only be partially fixed inside this batch | deferral recorded in the ADR, walkthrough and PR body with reasons |

VALIDATION_VERDICT: APPROVED
