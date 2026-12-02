# Architect Spec — Unit Sandboxing and Core-Dump Protection

- **Issue**: GitHub #492 (security review 2026-11-10, remediation batch 15, tracking #477)
- **Findings**: #519 `DRUN-01`, #520 `DRUN-02`, #593 `RCAMB-02`, #596 `RCFG-01`, #598 `RCFG-03`
- **Branch**: `chore/unit-hardening` (GitHub-only review findings: not registered in `BRANCH_TO_ISSUE`)
- **Base**: `origin/main` `0cce947`
- **Matrix rows**: UHD1-UHD12 (component `unit-hardening`)
- **Walkthrough**: `AI/walkthroughs/270_unit_hardening.md`

## 1. Scope and fix-design caveats

Five LOW hardening findings on the two long-running services. The batch caveat `G302-02`
and the verifier corrections bind the design:

- C1: in the **user** unit `packaging/soos-remote.service`, every `Protect*`, `Private*`,
  `*Paths=`, `TemporaryFileSystem=`, `Root*=` and `MountFlags=` directive implies
  `PrivateUsers=` (systemd.exec(5), per-user managers). That breaks the camera view (the daemon
  recognises the companion by its user-unit cgroup and uid), the system push sender on some
  hosts, and fails with `226/NAMESPACE` where unprivileged user namespaces are refused
  (ADR 2026-10-23). `CapabilityBoundingSet=` is excluded too (batch plan). Only the
  namespace-free subset may be added: `SystemCallFilter=`, `SystemCallErrorNumber=`,
  `RestrictNamespaces=`, resource limits (`LimitCORE=`) and cgroup controls (`MemorySwapMax=`).
- C2: `prctl(PR_SET_DUMPABLE, 0)` alone is not a core-dump control on systemd hosts
  (`fs.suid_dumpable=2` with a piped `core_pattern` still dumps). The effective controls are
  `LimitCORE=0` in the unit and `setrlimit(RLIMIT_CORE, 0)` in-process; the dumpable flag is
  kept as ptrace hardening only.
- C3: the daemon must keep `/run/systemd/notify` (`Type=notify`), the journal sockets,
  `/run/systemd/userdb` (NSS lookup of the `soos` group), `/run/systemd/sessions` (session
  policy), the system bus `/run/dbus/system_bus_socket` (presence `UnlockSession`) and every
  account-guard source (`presence_unlock_contract::test_pau_unit_keeps_the_account_guard_sandbox`).
- C4: `remote.toml` checks run on the opened descriptor (`fstat`), keep exit 78, and cover
  both reads of `main.rs` by living in the loader.

## 2. Design

### 2.1 DRUN-01 (#519) — hide root manager control sockets (partial)

`packaging/soos-daemon.service` gains `InaccessiblePaths=` entries, each with the `-` prefix
(a socket absent on the running systemd version is skipped), for the root-only manager and
varlink control sockets the daemon never uses:

`/run/systemd/private`, `/run/systemd/io.systemd.Manager`, `/run/systemd/io.systemd.Login`,
`/run/systemd/io.systemd.Credentials`, `/run/systemd/io.systemd.sysext`,
`/run/systemd/io.systemd.Import`, `/run/systemd/io.systemd.SysUpdate`,
`/run/systemd/io.systemd.SysInstall`, `/run/systemd/io.systemd.Repart`,
`/run/systemd/io.systemd.FactoryReset`, `/run/systemd/io.systemd.CryptEnroll`,
`/run/systemd/io.systemd.BootControl`, `/run/systemd/io.systemd.Hostname`,
`/run/systemd/io.systemd.ManagedOOM`, `/run/systemd/io.systemd.MuteConsole`,
`/run/systemd/io.systemd.AskPassword`, `/run/systemd/machine`,
`/run/systemd/io.systemd.StorageProvider`.

Residual (documented in `Docs/PACKAGING_AND_PROVISIONING.md` §8.1 and the ADR): the system
bus stays reachable for presence, and PID 1 accepts `StartTransientUnit` from a UID-0 sender
without polkit, so the unit sandbox limits accidents and narrows the pivot but does **not**
contain a compromised daemon. The real fix (non-root daemon UID plus a minimal `UnlockSession`
helper, or an unprivileged camera/inference worker) is an L-effort architecture change and is
deferred to its own issue/ADR.

### 2.2 DRUN-02 (#520) — no core dump of the daemon

- Unit: `LimitCORE=0`.
- Code: `soos_daemon::mlock::disable_core_dumps() -> CoreDumpProtection` (safe `nix` calls:
  `setrlimit(RLIMIT_CORE, 0, 0)`, then `prctl::set_dumpable(false)`). `CoreDumpProtection`
  has `core_limit_zero: bool` and `non_dumpable: bool` and `is_complete()`. A refusal is logged
  at `warn` with fixed text; it never stops the daemon (defense in depth, like `mlockall`).
- `main.rs` calls it before `enable_swap_protection` (before any key, template or frame exists).
- Docs: `Docs/MEMORY_PROTECTION_AND_SWAP.md` gains Layer 3 (core dumps) and the hibernation
  residual (locked pages still enter a hibernation image: use encrypted swap or disable
  hibernation).

### 2.3 RCAMB-02 (#593) — no swap or core dump of camera frames in the companion

- Unit: `LimitCORE=0`, `MemorySwapMax=0` (needs the memory controller delegated to the user
  manager, the cgroup v2 default; without it systemd ignores the setting and the residual is
  documented).
- Code: new module `soos_remote::process_guard` with `disable_core_dumps() -> CoreDumpProtection`
  (same contract as 2.2, safe `nix`, `#![forbid(unsafe_code)]` kept). `main.rs` calls it first,
  before the root refusal, argument parsing and the config read; a refusal is a `warn` line.
- Docs: `Docs/REMOTE_COMPANION.md` §2f "No recording" names the controls and the residual
  (hibernation, a host without memory delegation).

### 2.4 RCFG-01 (#596) — namespace-free seccomp subset (partial, accepted residual)

`packaging/soos-remote.service` gains `SystemCallFilter=@system-service`,
`SystemCallErrorNumber=EPERM`, `RestrictNamespaces=yes`. `@system-service` keeps `execve`,
`clone3`/`vfork` (journalctl), `prctl`, `setrlimit`/`prlimit64`, `socket`/`connect` (Unix
sockets) and `sched_getaffinity` (Tokio). No directive of C1 is added. The filesystem/mount
sandbox (per-uid system template like ADR 2026-10-23, with a redesign of the daemon's
companion origin check) stays deferred; ADR 2026-10-06 item (3) is amended to record why and
that the seccomp subset is now applied.

### 2.5 RCFG-03 (#598) — `remote.toml` owner, mode and symlink checks

`config.rs`:

- `pub fn load_config_with_android_for_uid(path, runtime_dir, uid)`: opens with
  `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`; `ELOOP` → `ConfigError::Insecure`; `fstat` of the open
  file: not a regular file → `Unreadable` (unchanged), owner ≠ `uid` or `mode & 0o022 != 0`
  → `Insecure`; the parent directory (`.` for a bare name) must be a directory owned by `uid`
  with `mode & 0o022 == 0`, else `Insecure`; then the unchanged bounded read and parse.
- `load_config_with_android(path, runtime_dir)` and `load_config` keep their signatures and
  call it with `nix::unistd::getuid()` (the uid the stores use).
- New variant `ConfigError::Insecure`, message
  `"configuration file is a symbolic link, or it or its directory is not owned by the service user or is group/world-writable"`;
  exits 78 like every `ConfigError`.
- Group/other **read** bits stay accepted (a 0644 file written under umask 022 is valid).
- Docs: `Docs/REMOTE_COMPANION.md` §5 and troubleshooting.

## 3. Acceptance (tests written first)

| Row | Contract | Test |
|---|---|---|
| UHD1 | daemon unit hides `/run/systemd/private` and `/run/systemd/io.systemd.Manager` with `-` | `systemd_hardening_tests::test_unit_hides_root_manager_control_sockets` |
| UHD2 | daemon unit never hides notify, journal, userdb, sessions, the system bus | `systemd_hardening_tests::test_unit_keeps_notify_journal_userdb_sessions_and_bus` |
| UHD3 | daemon unit `LimitCORE=0` | `systemd_hardening_tests::test_unit_disables_core_dumps` |
| UHD4 | `disable_core_dumps` sets RLIMIT_CORE 0/0 and non-dumpable | `core_dump_protection_tests::*` (daemon) |
| UHD5 | daemon `main.rs` calls `disable_core_dumps` before `enable_swap_protection` | `unit_hardening_contract::test_uhd5_daemon_disables_core_dumps_before_secrets` |
| UHD6 | remote `disable_core_dumps` | `process_guard_tests::*` (remote) |
| UHD7 | remote `main.rs` calls it before config load | `unit_hardening_contract::test_uhd7_remote_disables_core_dumps_first` |
| UHD8 | remote unit `LimitCORE=0`, `MemorySwapMax=0`, seccomp subset | `unit_hardening_contract::test_uhd8_remote_unit_namespace_free_hardening` |
| UHD9 | remote unit carries no `PrivateUsers=`-implying directive | `unit_hardening_contract::test_uhd9_remote_unit_never_implies_private_users` |
| UHD10 | `remote.toml` symlink / mode / owner / parent refused | `config_permission_tests::*` |
| UHD11 | docs, ADR, walkthrough | `unit_hardening_contract::test_uhd11_docs_adr_walkthrough` |
| UHD12 | real systemd: daemon unit loads `LimitCORE=0` and the `InaccessiblePaths=` entries and still reaches readiness | `tests/docker/systemd_unit_acceptance_test.sh` part 4 / part 2 (CI job `systemd-unit`) |

## 4. Security invariants touched

No new IPC, no password, no logging of frames or keys (fixed-text warnings only), no
`unwrap`/`expect` in production paths, no `unsafe` (all calls through safe `nix`), `forbid(unsafe_code)`
kept in `soos-remote`, no PAM change.
