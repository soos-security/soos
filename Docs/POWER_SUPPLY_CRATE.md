# `soos-power-supply` Crate — Battery Level Reader of the Remote Companion

## 1. Purpose

`soos-power-supply` (`crates/power-supply`) holds the bounded, read-only reader of the kernel power-supply class
(`/sys/class/power_supply`) behind the battery line of the remote companion `soos-remote`, and the bounded runtime
that schedules its reads. It is PR 4 of the split of `soos-remote` (GitHub #671, spec
`AI/architect_spec_split_remote_daemon.md` sections 4 to 6, ADR 2026-12-10 "Split of `soos-remote` Into Domain
Crates", ADR 2026-12-12 "Extraction of `soos-power-supply` From `soos-remote`", matrix SPL1–SPL14). The code was moved
verbatim from `crates/remote/src/battery.rs`; no bound, message or behaviour changed. The feature itself is described
in `Docs/REMOTE_COMPANION.md` (section "Battery level") and ADR 2026-10-07 "Live Battery Level in `soos-remote`".

It is a leaf business crate: `#![forbid(unsafe_code)]`, no logging, no write, no network, no `zbus` and no Tokio
`process`. It has no soos dependency. Only `soos-remote` depends on it (SPL2).

## 2. Modules

| Module | Role | Moved from |
|---|---|---|
| `lib` | the 8 constants of the reader: `POWER_SUPPLY_ROOT` (the only `"/sys` literal of the companion family), `MAX_POWER_SUPPLIES` 64, `MAX_BATTERIES` 8, `MAX_POWER_SUPPLY_NAME_LEN` 64, `MAX_SYSFS_VALUE_BYTES` 32, `MAX_SYSFS_MICRO_DIGITS` 19, `BATTERY_READ_TIMEOUT_MS` 500, `BATTERY_SAMPLE_INTERVAL_MS` 5000, and the compile-time relations among them | `crates/remote/src/lib.rs` |
| `battery` | the public view types, the exact parsers, the aggregation, `SysfsBattery` (regular files only, `O_NOFOLLOW \| O_NONBLOCK`, ten allowlisted attributes) and `BatteryRuntime` (blocking pool, one read in flight, single-flight gate, cache, sampler) | `crates/remote/src/battery.rs` |
| `fake_sysfs` | test-only (feature `fake-sysfs`): `FakeSysfs` (a tempdir standing for the class directory), `ScriptedBattery`, `GateRelease`, `Tracked` and the `present` helper | `crates/remote/tests/common/battery.rs` |

## 3. Compatibility with `soos-remote`

`soos-remote` keeps every moved path working through re-exports (spec rule 2): `soos_remote::battery` is the moved
module and the 8 constants stay reachable at the `soos_remote` crate root. The compile-time relations that involve the
companion's own constants (`BATTERY_SAMPLE_INTERVAL_MS < SSE_KEEPALIVE_MS`,
`BATTERY_READ_TIMEOUT_MS < RUNTIME_SHUTDOWN_TIMEOUT_MS`) stay in `crates/remote/src/lib.rs`, with
`RUNTIME_SHUTDOWN_TIMEOUT_MS` (it bounds the companion's runtime shutdown, not the reader).

## 4. Test-only feature

`fake-sysfs` is never a default feature and is enabled only from `[dev-dependencies]` tables (owner answer Q5 of
GitHub #671, the pattern of `soos-ring/mock-audio` and `soos-web-crypto/soft-authenticator`, pinned by SPL14): by the
crate itself for its own integration tests, and by `soos-remote`, whose `tests/common/battery.rs` re-exports the
module for `battery_server_tests.rs`. It pulls in the optional `tempfile` dependency; a production build has neither.

## 5. Tests

`crates/power-supply/tests/battery_tests.rs` (18 tests), moved from `crates/remote/tests/` with its test bodies
unchanged (only the `use` lines changed). It builds without `zbus`, the companion server or any other soos crate.
The server-level battery suites (`battery_server_tests.rs`, `battery_routes_tests.rs`, `battery_config_tests.rs`) stay
in `soos-remote`, because they drive the companion's server, routes and configuration.

```sh
cargo test --locked -p soos-power-supply --all-features
```

## 6. Dependencies

`tokio` (timers, `watch`, `Notify`, `Mutex` and the blocking pool), `nix` (open flags) and `serde` (the view's JSON
shape), all from `[workspace.dependencies]`; `tempfile` only as the optional dependency of `fake-sysfs`. The spec's
estimate also listed `tracing` and `thiserror`: the moved code uses neither (the reader never logs and has no error
type), so they are not declared.
