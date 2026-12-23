# `soos-presence-core` Crate — Presence State of the Root Daemon

## 1. Purpose

`soos-presence-core` (`crates/presence-core`) holds the pure logic and file readers of presence auto-unlock (GitHub
#323): the `[presence]` configuration and its bounds, the presence constants, the lock-period tracker and candidate
selection, the per-lock-period cap of presentation-attack vetoes, the display gate input from sysfs DRM connectors,
the account guard (`pam_faillock` tally and `/etc/shadow` expiry), the presence kill-switch flag files and the
lost-mode latch. It is PR 10 of the split of `soos-daemon` (GitHub #671, spec
`AI/architect_spec_split_remote_daemon.md` sections 4 to 6, owner answer Q4, ADR 2026-12-12 "Extraction of
`soos-presence-core` From `soos-daemon`", matrix SPL1–SPL10, SPL16 and SPL17); its follow-up moved the kill switch and
the lost-mode latch (ADR 2026-12-12 "Kill Switch and Lost-Mode Latch Join `soos-presence-core`", walkthrough 384). The
modules were moved verbatim from `crates/daemon/src`; no bound, message, log line or behaviour changed. The behaviour
itself is described in
`Docs/DAEMON.md` (presence auto-unlock).

It is a business crate: `#![forbid(unsafe_code)]`, no Tokio, no `zbus`, no ONNX Runtime, no camera and no store. It
depends on `soos-admission` (the `SessionRecord` of a logind snapshot and the session-ID check), `soos-policy` (the
`AttentionConfig` of `[presence] attention*`), `nix` (`flock` of the tally, the realtime clock), `libc` (open flags of
the bounded reads), `zeroize` (the shadow and tally buffers) and `thiserror`. Only `soos-daemon` depends on it (SPL2).

## 2. Modules

| Module | Role | Moved from |
|---|---|---|
| `lib` | the presence constants (bounds, timeouts, default paths, flag names), `PresenceSettle`, `presence_settle_window`, `reconnect_backoff` and `PresenceError` | `crates/daemon/src/presence/mod.rs` (`PresenceError` is new) |
| `config` | `PresenceConfig`, `PresenceFaceDistanceConfig`, `PresenceAttentionConfig`, `AttentionMode` and their bounds | `crates/daemon/src/presence/config.rs` |
| `account` | `AccountGuard`, `SystemAccountGuard`, `UserName`, `PasswordLock` and the pure faillock, PAM-stack and shadow parsers | `crates/daemon/src/presence/account.rs` |
| `display` | `DisplayProbe`, `SysfsDisplayProbe`, `classify_connectors` | `crates/daemon/src/presence/display.rs` |
| `period` | `PeriodLedger` and `PRESENCE_MAX_SPOOF_VETOES_PER_LOCK` | `crates/daemon/src/presence/period.rs` |
| `tracker` | `LockTracker`, `LockEntry`, `select_candidate` | `crates/daemon/src/presence/tracker.rs` |
| `switch` | `PresenceSwitch`, the kill-switch flag files (`disabled`, `presence.disable`) plus the lost-mode clause | `crates/daemon/src/presence/switch.rs` (follow-up) |
| `lost_mode` | `LostMode` (two locations since GitHub #908: `with_state_dir`, `adopt_runtime_latch`), `LostModeArm` (`ArmedUntilReboot` fallback), `LostModeLockEdge` (the pure edge of the lock on arming), `LostModeSign` (the decision of the lock-screen sign), `authorize_lost_mode`, `LostModeDenied`, `LOST_MODE_FLAG`, `LOST_MODE_FLAG_MODE`, `LOST_MODE_STATE_DIR`, `LOST_MODE_STATE_DIR_MODE`, `LOST_MODE_LOCK_ATTEMPTS` | `crates/daemon/src/lost_mode.rs` (follow-up) |
| `session_state` | `SessionId`, `LogindSessionState` | the two types of `crates/daemon/src/presence/logind.rs` |
| `skip_reason` | `SkipReason` | the enum of `crates/daemon/src/presence/worker.rs` |
| `clock` | `nanos_from_clock`, the `clock_gettime` reading of the account guard | the body of `soos_daemon::pipeline::current_monotonic_nanos_from_clock` |
| `sonar` | `SonarConfig` and its bounds, `SonarVerdict`, `SonarObservation`, `SonarInbox`, `CameraPlan`, `CameraReason`, `SonarScheduler`: the pure hybrid camera scheduler of the experimental sonar (#819 PR 3, `Docs/DAEMON.md` §6.7); it only answers whether the camera may stay off on a tick of the absence watch, never a lock or an unlock | new (#819 PR 3) |

Every constant is defined once in the daemon family (SPL7); `crates/daemon/src/presence/mod.rs` defines none.

`PRESENCE_MIN_FACE_RATIO_OFF` was `soos_vision::MIN_FACE_RATIO_OFF`; the core cannot depend on `soos-vision` (ONNX
Runtime), so it is the literal `0.0` and `crates/daemon/src/presence/mod.rs` pins it equal to the vision value with a
compile-time assertion.

## 3. Compatibility with `soos-daemon`

`soos-daemon` keeps every moved path working through re-exports (spec rule 2): `pub use soos_presence_core::{account,
config, display, period, switch, tracker};` and every constant, `PresenceSettle`, `presence_settle_window`, `reconnect_backoff`
and `PresenceError` in `crates/daemon/src/presence/mod.rs`; `SessionId` and `LogindSessionState` in
`presence/logind.rs`; `SkipReason` in `presence/worker.rs`; `pub use soos_presence_core::lost_mode;` in
`crates/daemon/src/lib.rs`, so `soos_daemon::lost_mode::LostMode` and `soos_daemon::presence::switch::PresenceSwitch`
still resolve. `soos_daemon::pipeline::current_monotonic_nanos_from_clock`
delegates to `soos_presence_core::clock::nanos_from_clock`.

What stays in the daemon: the logind adapter (`presence/logind.rs`, `zbus`) and the worker (`presence/worker.rs`, Tokio
and the face pipeline), as well as the dead-man rule (`dead_man.rs`) and the dispatcher that arm the latch.

`PresenceError` has the variants `Clock(String)`, `Config(String)` and `Io(std::io::Error)` with the messages of the
`DaemonError` variants they replace (`Clock error: …`, `Configuration error: …`, `I/O error: …`). `LostMode::arm`
returns `PresenceError::Io`; the dispatcher stores it as `DaemonError` with one `.into()`, and the dead-man rule and
the dispatcher log the same `I/O error: …` text as before the move. `crates/daemon/src/error.rs` maps each one to that
`DaemonError` variant, so a rejected `[presence]` key still fails `DaemonConfig` loading with the byte-identical
message (SPL17). Per owner answer Q4, the account guard's injectable realtime clock (`with_realtime_fn`) is typed
`fn() -> Result<u64, PresenceError>`, and `PresenceConfig::validate` and `PresenceFaceDistanceConfig::validate` return
`PresenceError`.

## 4. Tests

| File | Tests |
|---|---:|
| `tests/it/presence_account_tests.rs` | 62 |
| `tests/it/presence_display_tests.rs` | 13 |
| `tests/it/presence_followups_pam_conf_tests.rs` | 11 |
| `tests/it/sonar_scheduler_tests.rs` (#819 PR 3, SPI3–SPI4) | 10 |
| unit tests of `src/lost_mode.rs` | 10 |

The suites moved from `soos-daemon` (`presence_account_tests` was a separate test binary of its allow-list; it holds
no process-global state) into one `tests/it` target, with their test bodies unchanged except the clock-seam error type
of owner answer Q4 (`DaemonError` → `PresenceError`); `presence_display_tests` (follow-up) changed only its `use`
lines (`soos_daemon::presence` → `soos_presence_core`). The presence suites that drive the worker or the logind adapter,
or use the daemon's shared test helpers, stay in `soos-daemon`. The crate builds and tests without ONNX Runtime, the
camera, the stores, Tokio or `zbus`:

```sh
cargo test --locked -p soos-presence-core --all-features
```
