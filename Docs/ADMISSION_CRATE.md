# `soos-admission` Crate — Admission Logic of the Root Daemon

## 1. Purpose

`soos-admission` (`crates/admission`) holds everything the root daemon `soos-daemon` decides about a connecting peer
before any camera or model work: the local-session binding of facial `Auth` requests, the real UID behind a root peer,
the `/etc/subuid` reader, the per-peer connection limits, the `PasswordFailed` event gate, the cgroup classification of
preview peers and the rejection log throttle. It is PR 5 of the split of `soos-daemon` (GitHub #671, spec
`AI/architect_spec_split_remote_daemon.md` sections 4 to 6, ADR 2026-12-10 "Split of `soos-daemon`: Admission Crate and
Test-Binary Consolidation", ADR 2026-12-12 "Extraction of `soos-admission` From `soos-daemon`", matrix SPL1–SPL10 and
SPL15). The modules were moved verbatim from `crates/daemon/src`; no bound, message, log line or behaviour changed. The
behaviour itself is described in `Docs/DAEMON.md` and `Docs/IPC_PROTOCOL.md` (Steps 6 and 6b, peer limits, event gate).

It is a business crate: `#![forbid(unsafe_code)]`, no Tokio, no `nix`, no `zbus`, no camera, no model and no store. It
depends on `soos-policy`, `soos-protocol`, `libc`, `tracing` and `thiserror` only. Only `soos-daemon` depends on it
(SPL2) and `soos-presence-core` (PR 10 of the split, the logind session types), which `soos-daemon` depends on in turn.

## 2. Modules

| Module | Role | Moved from |
|---|---|---|
| `session_policy` | `LocalSessionPolicy`, `LogindSource`/`SystemLogind`, the `/proc/<pid>/cgroup` placement parsers and `DEFAULT_PROC_ROOT` (`/proc`) | `crates/daemon/src/session_policy.rs` |
| `session` | `SessionValidator` and `DEFAULT_LOGIND_SESSIONS_DIR` | `crates/daemon/src/session.rs` |
| `peer_origin` | `classify_root_peer_origin`, `ProcPeerUidSource` (bounded `O_NOFOLLOW` read of `/proc/<pid>/status`) and its unit tests | `crates/daemon/src/peer_origin.rs` |
| `subordinate_ids` | bounded `/etc/subuid` parser and reloading source | `crates/daemon/src/subordinate_ids.rs` |
| `limits` | `PeerLimitsConfig`, `PeerConnectionLimiter`, `PeerAccount` and the `DEFAULT_*` limits | `crates/daemon/src/limits.rs` |
| `event_gate` | `EventGate` of `PasswordFailed` events (remote-login services, per-service and per-account quotas) | `crates/daemon/src/event_gate.rs` |
| `preview_peer` | `classify_preview_peer_cgroup` and `REMOTE_COMPANION_UNIT` | `crates/daemon/src/preview_peer.rs` |
| `log_throttle` | `LogThrottle` of rejection log lines | `crates/daemon/src/log_throttle.rs` |
| `peercred` | the `PeerCredentials` value type (uid, gid, pid) | the struct of `crates/daemon/src/peercred.rs` |
| `unlock_grants` | `UnlockGrants`: the last yes of soos for each account, in memory, with `GRANT_TTL_MS` (30 s) and `GRANT_MAX_ACCOUNTS` (16). No log, no clock, no `Debug`; nothing is decided from it | new (GitHub #921, ADR 2026-12-26 "Last Way of Opening, Kept in the Memory of the Daemon") |
| `lib` | `AdmissionConfigError` | new (spec section 4) |

The constants stay in the modules that define them (the daemon's `lib.rs` held none), each defined once in the daemon
family (SPL7).

## 3. Compatibility with `soos-daemon`

`soos-daemon` keeps every moved path working through re-exports (spec rule 2): `pub use soos_admission::limits;` and
the same for the seven other modules in `crates/daemon/src/lib.rs`, and `pub use soos_admission::peercred::PeerCredentials;`
in `crates/daemon/src/peercred.rs`. `get_peer_credentials` (the `getsockopt(SO_PEERCRED)` query on a Tokio
`UnixStream`), `verify_peer_credentials` (it returns `DaemonError`) and `mod mlock` stay in the daemon (DUS1–DUS3
unchanged).

`PeerLimitsConfig::validate` returns `AdmissionConfigError`, whose `Display` is the message alone. `crates/daemon/src/error.rs`
maps it by `From` to `DaemonError::Config` carrying that message, so a rejected `[peer_limits]` section still fails
`DaemonConfig` loading with the byte-identical `Configuration error: …` text (SPL15).

The `tracing` events of the moved modules now carry the target `soos_admission::…` instead of `soos_daemon::…`. The
daemon prints no target (`with_target(false)`) and its default filter is a level (`log_level`), so the log lines are
unchanged; only a hand-written `RUST_LOG` directive naming the `soos_daemon` target would have to name `soos_admission`
too.

## 4. Tests

| File | Tests |
|---|---:|
| `src/peer_origin.rs` (unit tests, `peer_origin::tests`) | 20 |
| `tests/event_gate_tests.rs` | 8 |
| `tests/session_followups_tests.rs` | 6 |
| `tests/subordinate_ids_tests.rs` | 6 |
| `tests/admission_config_error_tests.rs` (new, pins the configuration messages) | 2 |
| `tests/unlock_grants_tests.rs` (GitHub #921) | 2 |

The three integration files moved from `crates/daemon/tests/` with their test bodies unchanged (only `use` lines
changed). The admission suites that drive the dispatcher (`peer_limits_tests`, `admission_limits_tests`,
`session_policy_tests`, `root_invoker_cap_tests`, …) stay in `soos-daemon`. The crate builds and tests without ONNX
Runtime, the camera, the stores or `zbus`:

```sh
cargo test --locked -p soos-admission --all-features
```
