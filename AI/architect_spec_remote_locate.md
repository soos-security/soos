# Architect Spec — Locate the PC on Request From the Phone (GitHub #679)

Branch `feat/remote-locate-pc`. ADR 2026-12-12 "Locate the PC on Request From the Phone: a Narrow Exception to
the No-Location Rule". Owner decisions of 2026-12-12 on the issue: the #359 "no location" rule is relaxed for
this opt-in, on-request case; allowed at any time (lost mode compatible, not required); GeoClue with the
distribution's default provider; coordinates plus an "Open in maps" link, no embedded map, no tiles.

## 1. New crate `soos-locate` (`crates/locate`)

Leaf business crate, `#![forbid(unsafe_code)]`, no soos dependency, no `tracing`, no file I/O.
Dependencies: `thiserror`, `serde`, `tokio`, `zbus`, `zeroize` (all locked already, `deny.toml` unchanged).
Feature `mock` (off by default).

```rust
pub const LOCATE_DEADLINE_MS: u64 = 15_000;
pub const LOCATE_MIN_INTERVAL_MS: u64 = 10_000;
pub const SYSTEM_BUS_ADDRESS: &str = "unix:path=/run/dbus/system_bus_socket";
pub const MAX_ACCURACY_M: f64 = 1_000_000.0;

pub enum LocateMode { Off /* default */, OnRequest }       // parse("off" | "on_request")
pub enum LocateError { Unavailable, Denied, Timeout, NoFix } // status(), word(); no data
pub enum LocateOutcome { Answered, Unavailable, Denied, Timeout, NoFix, Refused, RateLimited, Busy }

pub struct Fix { /* private f64 lat, lon, accuracy; u64 unix s */ }
impl Fix { pub fn new(..) -> Result<Fix, LocateError>; pub fn response_body(&self) -> Vec<u8>; }
// Debug = "Fix(<redacted>)"; no Display, Clone, Copy, serde; Drop zeroizes.

pub trait PositionSource: Send + Sync { fn fix(&self) -> FixFuture<'_>; }
pub async fn locate_within(&dyn PositionSource, Duration) -> Result<Fix, LocateError>; // Timeout

pub struct LocateGate;  // check(now), begin(self: &Arc<Self>, now) -> InFlight (RAII)
pub enum GateRefusal { Busy /* 409 locate_busy */, TooSoon /* 429 rate_limited */ }

pub mod geoclue { pub struct GeoClueSource; pub fn fix_from_properties(..) -> Result<Fix, LocateError>; }
#[cfg(feature = "mock")] pub mod mock { pub struct ScriptedSource; pub enum Script { Fix(..), Fail(..), Hang } }
```

GeoClue session per fix: new connection to the pinned address (calls bounded 3 s), `CreateClient`,
`Set(DesktopId = "soos-remote")`, `Set(RequestedAccuracyLevel = 8)`, `Start`, poll `Location` every 250 ms
(at most 60 times), `GetAll` of the location object, `Stop`, drop. `AccessDenied`/`AuthFailed` → `Denied`;
other failures → `Unavailable`; bad location → `NoFix`.

## 2. `soos-remote`

- `remote.toml`: `locate = "off" | "on_request"` (in `LoadedConfig::locate`, not `RemoteConfig`, so the
  existing struct literals of the test suites stay as they are); unknown → `ConfigError::InvalidLocate`;
  `on_request` without `rp_id` → `ConfigError::LocateRequiresRpId` (exit 78).
- `ServerState::with_locate(mode, source)` keeps the source only for `on_request`; `main.rs` builds
  `GeoClueSource` only for `on_request`.
- `locate_funnel = true|false` (default `false`, needs `on_request` and `allow_funnel`): while `false`,
  Funnel callers get `403 locate_tailnet_only` (the `camera_view_funnel` rule; added after the candid review).
- Routes `POST /api/auth/locate/options` (`locate-options`) and `POST /api/locate` (`locate`, assertion
  body): in `requires_tailnet_session` (and not Funnel-public), CSRF of the passkey routes, purpose
  `ChallengePurpose::Locate` (tailnet caller pool, per-session Funnel pool). With `off`, `visible()` maps both
  paths to `Route::NotFound` for every method before any other check.
- Handlers in `server/locate_handlers.rs` (keeps `server.rs` small): CSRF → `rp_id` → body present → host →
  lockout → gate pre-check → bounded body → assertion (`Locate`, UV) → counter → gate `begin` → one fix
  under 15 s → `response_body()` or the error word.
- Audit: `audit::locate_request(LocateOutcome)` → `INFO remote location request outcome=<word>`; refusals
  rate gated (5 s). No push.

## 3. Web app

A hidden `section.card.locate` (class-based, no new ids) shown with the status card; a delimited block of
`app.js` (`// --- locate this PC (GitHub #679` … `// --- end locate this PC`) holds every locate line: the
passkey step-up, the position text, and the "Open in maps" button whose handler alone builds a `geo:` URI from
the in-memory position. No third-party URL, no storage, no new asset; CSP unchanged.

## 4. Invariants and security bounds

No coordinate type reaches a logger (redacted `Debug`, no `Display`, handler log lines take no value); the
push payload builders cannot take a coordinate (`soos-push-core` has no `soos-locate` dependency); nothing is
written to disk; every wait is bounded (3 s per call, 15 s per fix, 60 polls); `PAM`, the daemon and the
other crates are untouched.

## 5. Contract change (old → new)

ROA-S3 (`remote_offline_contract.rs`): `latitude`/`longitude` banned in the whole `app.js` → banned in
`app.js` outside the locate block; inside the block every other needle stays banned. Allow-lists of the
`soos-remote` manifest (`remote_battery_contract.rs`, `remote_companion_contract.rs`) gain `soos-locate`;
the business-crate list gains `locate`.

## 6. Out of scope

Setup integration (the Advanced flow is being reworked in #707.8; documented as a manual key), continuous
tracking, history, geofencing, positions in notifications, maps or tiles, offline PCs, paid providers.
