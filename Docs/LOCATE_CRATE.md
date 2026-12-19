# `soos-locate` Crate — On-Request Position of the PC

## 1. Purpose

`soos-locate` (`crates/locate`) gives the phone companion one position of the PC when the owner asks for
it from the phone (GitHub #679, ADR 2026-12-12 "Locate the PC on Request From the Phone: a Narrow
Exception to the No-Location Rule", matrix LOC1 to LOC8 and LOC-S1 to LOC-S9, user-facing description
`Docs/REMOTE_COMPANION.md` section 2p "Locate this PC").

It is a small leaf business crate: `#![forbid(unsafe_code)]`, no logging (no `tracing` dependency), no file
I/O, no environment read. Its normal dependencies are `thiserror`, `serde` (the `Serialize` bound of the D-Bus
call bodies), `tokio` (the deadline and the gate's instants), `zbus` (the version every other soos zbus user
locks), `zeroize` and its only soos dependency, `soos-locate-types` (`Docs/LOCATE_TYPES_CRATE.md`), the I/O-free
crate that defines `LocateMode`, `LocateError` and `LocateOutcome` since GitHub #671 (owner decision of
2026-12-19 on LOC-S1, matrix LOC-S11); `soos-locate` re-exports the three at their former paths. The `mock` feature (off by default, never in a
production build) adds the scripted source. Only `soos-remote` depends on it; no push crate does, so a push
payload builder cannot take a position (LOC-S1, LOC-S5).

## 2. Modules

| Module | Role |
|---|---|
| `lib` | the constants (`LOCATE_DEADLINE_MS` 15 000, `LOCATE_MIN_INTERVAL_MS` 10 000, `SYSTEM_BUS_ADDRESS`, `MAX_ACCURACY_M` 1 000 000), the re-exports of `LocateMode` (`off` / `on_request`), `LocateError` and `LocateOutcome` (defined in `soos-locate-types`), and `From<GateRefusal> for LocateOutcome` |
| `fix` | `Fix`: the bounded, redacted position and its only rendering, `response_body` |
| `gate` | `LocateGate` and its `InFlight` guard: one fix in flight, one start per 10 s |
| `source` | the `PositionSource` seam and `locate_within`, the deadline of one fix |
| `geoclue` | `GeoClueSource`, the GeoClue2 adapter on the pinned system bus, and `fix_from_properties` |
| `mock` | `ScriptedSource` (feature `mock`): counts fixes, answers a fix, an error or never |

## 3. The fix

`Fix::new(latitude, longitude, accuracy_m, fixed_at_unix_s)` accepts finite degrees within `-90..=90` and
`-180..=180` and a finite accuracy within `0..=MAX_ACCURACY_M` metres; anything else is `LocateError::NoFix`.

A fix cannot reach a log line, a store or a notification:

- its fields are private, with no accessor;
- `Debug` prints `Fix(<redacted>)` and reads no field; there is no `Display`, `Clone`, `Copy` or serde
  implementation;
- the fields are wiped (`zeroize`) when the fix is dropped;
- `response_body()` is the only rendering: `{"result":"located","latitude":…,"longitude":…,"accuracy_m":…,
  "fixed_at":…}` with six decimals of a degree (about 0.1 m), the accuracy rounded up to whole metres and the
  fix time in Unix seconds. `soos-remote` calls it in `server/locate_handlers.rs` only, to build the HTTP
  answer.

## 4. Errors, outcomes and the gate

`LocateError` is a closed enum without data:

| Variant | Meaning | HTTP | Word |
|---|---|---|---|
| `Unavailable` | no system bus, GeoClue absent or stopped, a transport failure or a call timeout | 503 | `locate_unavailable` |
| `Denied` | GeoClue refused the program (`AccessDenied`) | 503 | `locate_denied` |
| `Timeout` | no position within 15 s | 504 | `locate_timeout` |
| `NoFix` | GeoClue answered without a usable position | 503 | `locate_no_fix` |

`LocateOutcome` is the only value of the companion's audit line (`answered`, `unavailable`, `denied`,
`timeout`, `no_fix`, `refused`, `rate_limited`, `busy`).

`LocateGate::check(now)` is the pre-check (nothing recorded); `begin(now)` returns an `InFlight` guard and
records the start. While a guard lives the gate answers `GateRefusal::Busy` (`409 locate_busy`); within 10 s
of the last start it answers `TooSoon` (`429 rate_limited`). The guard frees the gate when dropped, so a
cancelled request (a closed connection, a shutdown) never leaves it busy. The instants are
`tokio::time::Instant`, driven by the paused clock in tests.

## 5. The GeoClue2 adapter

`GeoClueSource::new()` performs no I/O. Each `fix()` is one short session on a **new** connection to
`unix:path=/run/dbus/system_bus_socket` (never an environment-derived bus; the same rule as the other zbus
users of soos), with every call bounded by `CALL_TIMEOUT_MS` (3 s) and a bounded unsolicited-message queue:

1. `org.freedesktop.GeoClue2.Manager.CreateClient` → the client object path;
2. `Properties.Set` of `DesktopId` (`soos-remote`) and `RequestedAccuracyLevel` (8, exact);
3. `Client.Start`;
4. `Properties.Get(Location)` every 250 ms until it names a location object, at most `MAX_POLLS` (60) times;
5. `Properties.GetAll` of the location object → `Latitude`, `Longitude`, `Accuracy`, `Timestamp` (`(tt)`),
   checked by `fix_from_properties` into a `Fix`;
6. `Client.Stop` (best effort), then the connection is dropped.

No object server, no well-known name and no signal match is ever registered. `AccessDenied` and `AuthFailed`
error replies are `Denied`; every other failure is `Unavailable`; a malformed or out-of-range location is
`NoFix`. The whole fix is also bounded by the caller: `soos-remote` runs it through
`locate_within(source, 15 s)`, which drops the pending future (and its connection) at the deadline.

GeoClue decides whether the program may ask: the `[soos-remote]` section of its configuration
(`allowed=true`, `system=true`), or a GeoClue agent of the owner's session. What the provider learns (the
BSSIDs of nearby Wi-Fi networks and the PC's public IP address) is stated in `Docs/REMOTE_COMPANION.md`
section 2p and in the ADR.

## 6. Tests

- `crates/locate/tests/locate_tests.rs` (LOC1 to LOC8): the mode words, the fix bounds and body, the redacted
  `Debug`, the 15 s deadline under the paused clock, the typed errors and outcomes, the gate (busy, interval,
  a guard dropped by an aborted task), the GeoClue location decoder, the lazy pinned source.
- `crates/remote/tests/it/locate_server_tests.rs` (RLOC1 to RLOC12): the routes end to end with a scripted
  source.
- `tests/invariants/src/remote_locate_contract.rs` (LOC-S1 to LOC-S9): the static rules above.

Only real hardware with GeoClue can verify an actual position (matrix row LOC-H1, owner check).
