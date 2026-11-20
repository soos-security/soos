# Walkthrough 270 — Unit Sandboxing and Core-Dump Protection

- **Date**: 2026-11-20
- **Issue**: GitHub #492 (security review 2026-11-10, batch 15; tracking #477), findings #519 `DRUN-01`, #520 `DRUN-02`, #593 `RCAMB-02`, #596 `RCFG-01`, #598 `RCFG-03` (no backlog id) — **Branch**: `chore/unit-hardening`
- **Matrix criteria**: UHD1–UHD11 (UHD12 is the Docker acceptance under systemd as PID 1, CI job `systemd-unit`)
- **ADR**: "[2026-11-20] Unit Sandboxing and Core-Dump Protection" (amends ADR 2026-10-06 Web Push item (3); completes ADR 2026-09-30 "Swap Protection Is `mlockall` Only")

## 1. Context & Objectives

Five LOW hardening findings on the two long-running services:

- `soos-daemon` runs as UID 0 and could reach the root manager and varlink sockets under
  `/run/systemd`, so code running inside it could ask PID 1 for an unsandboxed unit (#519);
- neither service suppressed core dumps, so a native crash would hand keys, decrypted
  templates or camera frames to systemd-coredump (#520, #593); the companion could also swap
  frame-derived memory (#593);
- the Internet-facing `soos-remote` user unit had only eight hardening lines (#596);
- `remote.toml`, the authorization source, was loaded without the owner, mode and symlink
  checks every store next to it has (#598).

The batch caveat `G302-02` binds the design: in a per-user manager every `Protect*`,
`Private*`, `*Paths=` or `TemporaryFileSystem=` directive implies `PrivateUsers=`, which stops
the camera view and fails with `226/NAMESPACE` where unprivileged user namespaces are refused.

## 2. Architect Design

Spec: `AI/architect_spec_unit_hardening.md`.

- **Daemon unit**: `InaccessiblePaths=` (each entry with `-`) over `/run/systemd/private`,
  `/run/systemd/io.systemd.Manager` and 16 other root varlink sockets the daemon never uses;
  `LimitCORE=0`. Kept reachable: notify, journal, userdb (NSS lookup of the `soos` group),
  `/run/systemd/sessions` (session policy), the system bus (presence `UnlockSession`).
- **Daemon code**: `soos_daemon::mlock::disable_core_dumps() -> CoreDumpProtection`
  (`setrlimit(RLIMIT_CORE, 0, 0)` then `prctl::set_dumpable(false)`, safe `nix`), called in
  `main.rs` before `enable_swap_protection`.
- **Companion unit**: `LimitCORE=0`, `MemorySwapMax=0`, `SystemCallFilter=@system-service`,
  `SystemCallErrorNumber=EPERM`, `RestrictNamespaces=yes` — the namespace-free subset only.
- **Companion code**: new module `soos_remote::process_guard` with the same
  `disable_core_dumps()` contract, called first in `main`.
- **`remote.toml`**: `load_config_with_android_for_uid(path, runtime_dir, uid)` opens with
  `O_NOFOLLOW`; on the open descriptor it requires a regular file owned by `uid` without
  group/other write bits; the directory must be owned by `uid` and not group/world-writable;
  otherwise the new `ConfigError::Insecure` (exit 78). `load_config` and
  `load_config_with_android` keep their signatures and pass `getuid()`.

## 3. Plan Evaluation

`AI/plan_evaluator_report.md`: `VALIDATION_VERDICT: APPROVED`. Verified against code: the
daemon reads only `/proc/<pid>/cgroup` (0444) of peers, so a non-dumpable companion stays
classifiable; the daemon resolves the `soos` group through NSS, so userdb must stay reachable;
the existing unit invariants only require lines, so the additions are compatible; the existing
config tests write 0644 files in 0700 tempdirs, which the new rule accepts; `nix` 0.29 provides
safe `set_dumpable`/`get_dumpable` and `setrlimit`/`getrlimit`; `@system-service` contains
`execve`, `clone3`, `vfork`, `pidfd_open`, `prctl`, `setrlimit`, `prlimit64`, `socket` and
`sched_getaffinity`; systemd.exec(5) lists no implicit `PrivateUsers=` for `SystemCallFilter=`,
`RestrictNamespaces=`, `Limit*=` or `MemorySwapMax=`.

## 4. Tester Contract

Written before the implementation; every test failed first (missing directives, missing
functions or `ConfigError::Insecure`):

| Row | Test |
|---|---|
| UHD1–UHD3 | `crates/daemon/tests/systemd_hardening_tests.rs`: `test_unit_hides_root_manager_control_sockets`, `test_unit_keeps_notify_journal_userdb_sessions_and_bus`, `test_unit_disables_core_dumps` |
| UHD4 | `crates/daemon/tests/core_dump_protection_tests.rs` (2 tests) |
| UHD6 | `crates/remote/tests/process_guard_tests.rs` (2 tests) |
| UHD10 | `crates/remote/tests/config_permission_tests.rs` (7 tests: modes 0620/0602/0660/0666/0622 refused, 0600/0640/0644/0400 accepted, link and dangling link refused, 0770/0707/0777/1777 directory refused, 0755 accepted, foreign uid refused, `NotFound`/`Unreadable` unchanged, fixed message) |
| UHD5, UHD7–UHD9, UHD11 | `tests/invariants/src/unit_hardening_contract.rs` |

Red run: 2 of the new daemon unit tests failed on the missing directives, the daemon and
remote test files did not compile (`disable_core_dumps`, `process_guard`,
`load_config_with_android_for_uid`, `ConfigError::Insecure` absent), and 4 of 5 invariants
failed (UHD9 is a guard that holds on the old unit too). During the green phase the new
`config_permission_tests` were corrected to pass a runtime directory (without it the parse
step refuses with `NoRuntimeDir`, so the accepted cases could not pass); no assertion changed.

**No existing test was modified.**

## 5. Auditor Constraints

1. No `unsafe`: both guards use safe `nix` (`#![forbid(unsafe_code)]` kept in `soos-remote`;
   the daemon's `main.rs` stays `forbid`).
2. No `unwrap`/`expect` in production; a refused `setrlimit` or `prctl` logs one fixed-text
   `warn` line and never stops the service.
3. Nothing host-specific is logged: no path, uid or mode value appears in the warnings or in
   `ConfigError::Insecure`.
4. The `remote.toml` checks run on the open descriptor (`fstat`), with `O_NOFOLLOW`; both reads
   of `main.rs` go through the same loader.
5. Every `InaccessiblePaths=` entry carries `-`; nothing covers an account-guard source
   (`presence_unlock_contract::test_pau_unit_keeps_the_account_guard_sandbox` unchanged).
6. No user-unit directive that implies `PrivateUsers=` (UHD9).
7. `Cargo.lock` unchanged (only `nix` features added to an existing dependency).

Clearance: CLEARED.

## 6. Implementation

- `packaging/soos-daemon.service`: `InaccessiblePaths=` block and `LimitCORE=0`, with comments.
- `crates/daemon/src/mlock.rs`: `CoreDumpProtection`, `disable_core_dumps`; `main.rs` calls it.
- `crates/remote/src/process_guard.rs` (new), `lib.rs` (`pub mod process_guard`), `main.rs`
  (first call in `main`, `warn` on an incomplete outcome).
- `crates/remote/src/config.rs`: `ConfigError::Insecure`, `load_config_with_android_for_uid`,
  `check_config_dir`.
- `packaging/soos-remote.service`: the five namespace-free lines, with comments.
- `crates/{daemon,remote}/Cargo.toml`: `nix` features `process`, `resource`.
- `tests/docker/systemd_unit_acceptance_test.sh` part 4: expects `LimitCORE=0` and an
  `InaccessiblePaths=` entry for `/run/systemd/private`.
- Docs: `Docs/MEMORY_PROTECTION_AND_SWAP.md` (core-dump suppression, hibernation residual),
  `Docs/PACKAGING_AND_PROVISIONING.md` §8.1 (two table rows, containment residual),
  `Docs/REMOTE_COMPANION.md` (§2f "No recording", §5 file checks, §7 troubleshooting row,
  §8 residual of the user-unit sandbox).

## 7. Candid Review

Not part of this run: an independent reviewer writes `AI/candid_review_report.md` against the
fingerprint of this diff before the push.

## 8. Verification Results

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`: clean.
- `cargo test --locked --all-features -p soos-daemon -p soos-remote -p soos-invariants`
  (`--test-threads=4`): all green.
- `systemd-analyze verify` on both units: no warning.
- The companion's new directives were also checked against a real user manager: the
  `process_guard_tests` binary ran green as a transient user service with exactly the unit's
  hardening lines (`systemd-run --user --wait -p ...`), so the user manager accepts them
  without a namespace and `setrlimit`/`prctl` pass the seccomp filter.
- UHD12 (Docker, systemd as PID 1) runs in CI.

## 9. Known Limitations / Deferred

- **#519 (partial)**: the system bus stays reachable for presence and PID 1 accepts
  `StartTransientUnit` from UID 0, so the sandbox does not contain a compromised daemon. The
  real fix (non-root daemon UID with a minimal `UnlockSession` helper, or an unprivileged
  camera/inference worker) is an architecture change of L effort, deferred to its own issue and
  ADR. A socket created after the daemon started is not hidden.
- **#596 (partial, accepted residual)**: the filesystem sandbox of the companion needs a per-uid
  system template like the push sender's (ADR 2026-10-23) and a redesign of the daemon's
  `[preview] remote_view` origin check; deferred. Seccomp does not stop `connect()` to other Unix
  sockets or `open()` of the owner's files. Recorded in `Docs/REMOTE_COMPANION.md` §8.
- **#593**: `MemorySwapMax=0` is ignored where the memory controller is not delegated to the
  user manager; hibernation images contain all memory of both services (encrypted swap or no
  hibernation).
- **#598**: a `remote.toml` linked by a dotfile manager is now refused (exit 78) on purpose; the
  troubleshooting row explains the fix.
- A check of the installed units on a real host is pending.
