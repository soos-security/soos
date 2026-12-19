# `soos-locate-types` Crate — Pure Types of Locate-on-Request

## 1. Purpose

`soos-locate-types` (`crates/locate-types`) holds the three pure enums of locate-on-request (GitHub #679,
`Docs/LOCATE_CRATE.md`): `LocateMode`, the `locate` key of `remote.toml`; `LocateError`, the closed error enum
without data; and `LocateOutcome`, the only value of the companion's audit line. They moved out of `soos-locate`
under the owner decision of 2026-12-19 on LOC-S1 (GitHub #671, ADR 2026-12-19 "Pure Locate Types in
`soos-locate-types` and Extraction of `soos-companion-audit` From `soos-remote`", matrix LOC-S11), so that a crate
extracted from `soos-remote` can name a mode or an outcome without reaching the GeoClue2 adapter.

LOC-S1 is unchanged for `soos-locate` itself: only `soos-remote` depends on it, so the position (`Fix`), the request
gate and the GeoClue2 adapter stay reachable from the companion only.

## 2. Rules (LOC-S11)

- `#![forbid(unsafe_code)]`; one source file, `src/lib.rs`, defining exactly the three enums and no struct;
- no I/O dependency: `thiserror` is its only dependency (no `tokio`, `zbus`, `nix`, `serde`, `zeroize` or
  `tracing`), with no feature, dev or build table;
- no file, environment, network, process or logging access, and no coordinate type;
- `soos-locate` re-exports the three enums at their former paths (`soos_locate::LocateMode`, …) and defines none of
  them again.

## 3. Public API

| Item | Role |
|---|---|
| `LocateMode` | `Off` (default) or `OnRequest`; `parse` accepts exactly `off` or `on_request`; `enabled` |
| `LocateError` | `Unavailable`, `Denied`, `Timeout`, `NoFix`; `status` (503 or 504) and `word` (`locate_…`) |
| `LocateOutcome` | `Answered`, `Unavailable`, `Denied`, `Timeout`, `NoFix`, `Refused`, `RateLimited`, `Busy`; `as_str` (the audit word) and `of` |

The items moved verbatim except one signature: `LocateOutcome::of` takes `&Result<T, LocateError>` for any `T`
instead of `&Result<Fix, LocateError>`, so the types crate never names the position type. Its only caller,
`server/locate_handlers.rs`, still passes `&Result<Fix, LocateError>` and the mapping is unchanged.
`From<GateRefusal> for LocateOutcome` stays in `soos-locate`, with the gate.

## 4. Dependents

`soos-locate` (re-exports) and `soos-companion-audit` (the outcome of the locate audit line,
`Docs/COMPANION_AUDIT_CRATE.md`).

```sh
cargo test --locked -p soos-locate --all-features
cargo test --locked -p soos-invariants --all-features remote_locate
```
