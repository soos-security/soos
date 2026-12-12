# Walkthrough 372 — BLE proximity: BlueZ adapter seam, pairing store and `soos-admin proximity status`

- **Date**: 2026-12-12
- **Issue**: GitHub #682 (second slice of part A of the proximity epic #681) — **Branch**: `feat/proximity-bluez-adapter`
- **Decisions**: no owner decision section exists for #682 or #681; open choices decided under the owner's delegation of 2026-12-10 (follow the issue's recommendation, safest option); follows ADR 2026-12-12 "BLE Proximity Token Foundation" exactly; new ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store"
- **Matrix criteria**: PXY16–PXY21 (new), PXY14 (widened)

## 1. Context

Walkthrough 360 delivered the ADR and the pure `soos-proximity` crate. The ADR fixed where the BlueZ
adapter runs (inside `soos-daemon`, system bus at the pinned address, a deadline on every call, fail
closed) and how the pairing is stored (one root-owned `0600` record under `/var/lib/soos/proximity/`).
This slice builds those two pieces and a read-only status command, and keeps the proximity gate off:
nothing in the daemon starts the monitor or reads its state.

## 2. Change

- **`soos-proximity`**: new pure module `record` (`encode_record`, `decode_record`, `RecordError`,
  `MAX_RECORD_LEN`, `RECORD_HEADER`): one canonical four-line text form of the pairing record, shared by
  the daemon and the admin CLI. Still `std` only, no I/O.
- **`soos-daemon`**: new module `proximity/` (`lib.rs` declares it; nothing else names it):
  - `adapter.rs`: the `BluezAdapter` trait (`connect`, `start_discovery`, `device_rssi`) and the
    payload-free `BluezError`;
  - `bluez.rs`: `ZbusBluez`, LE discovery filtered on the bonded identity address
    (`SetDiscoveryFilter` `Pattern`) and `Properties.Get` of `org.bluez.Device1.RSSI`, on the pinned
    `SYSTEM_BUS_ADDRESS`, every round trip under the zbus `method_timeout` and an explicit timeout;
  - `monitor.rs`: `ProximityMonitor`, every adapter call under `tokio::time::timeout` with a deadline
    clamped to `10..=500` ms; any failure or expiry calls `adapter_unavailable` (`Uncertain`); one
    `info` line per transition with the state names and cause only;
  - `store.rs`: `PairingStore` (`load`, `save`, `remove`): `symlink_metadata` and `O_NOFOLLOW`, owner
    and exact mode checks, bounded read, atomic save through a `create_new` `0600` temporary file,
    `sync_all`, `rename` and a directory sync.
- **`soos-admin-cli`**: `soos-admin proximity status [--dir]`, read-only: `not paired`, `paired`
  (random device id only), `INVALID`, or `unknown` (permission denied), with `Gate: off` and
  `Monitor: not running`; table and JSON.
- **Invariants**: `proximity_crate_contract::test_pxy14_no_consumer_and_never_pam` now allows exactly
  `soos-daemon` and `soos-admin-cli` as consumers (PAM still refused); new
  `proximity_adapter_contract` (PXY21): not wired, pinned bus and timeouts, every monitor call bounded,
  no sensitive value at a log call site, store primitives, ADR and docs.
- **Docs**: `Docs/PROXIMITY_CRATE.md` (record, adapter seam, store, status command), `Docs/DAEMON.md`
  section 8, `AI/MOCK_STRATEGY.md` (`MockBluez`), ADR, matrix rows.

## 3. TDD record

1. Tests first: `crates/proximity/tests/it/record_tests.rs`, `crates/daemon/tests/proximity_tests.rs`
   (one test binary for the adapter seam and the store, with the scripted `MockBluez`),
   `crates/admin-cli/tests/proximity_status_tests.rs`, the PXY14 change and the PXY21 contract. The
   proximity crate test binary failed to compile on the missing `record` items (red).
2. Implementation of the codec, the daemon module and the admin command until every test passed.

## 4. Design notes

- **The monitor owns the deadline.** A backend may hang in ways zbus does not bound (a lock, a
  connection setup); the monitor wraps each call itself, so the bound does not depend on the backend.
  The test double's `Hang` step is a future that never completes, and the tests assert the poll
  returns within a few deadlines with `Uncertain`.
- **Polling over `AdvertisementMonitor1`.** The issue left the advertisement monitor API "to verify".
  It needs an object exported by the daemon on the system bus, which is new attack surface; polling
  the `RSSI` property during filtered discovery needs none. It can replace polling later behind the
  same trait.
- **Errors fail closed.** A store the daemon cannot trust is an error, never "not paired"; the admin
  command reports it as `INVALID`. A failing adapter is `Uncertain`, never `Away` from silence.
- **No shared I/O crate.** The admin CLI duplicates the few read checks of the store rather than
  linking `soos-daemon`, as `lost-mode status` does; the codec is shared through the pure crate.

## 5. Still open on #682

`soos-admin proximity pair|unpair` (bonding through BlueZ, the soos GATT service check, the short
confirmation code, nothing stored on failure); starting the monitor in the daemon behind an opt-in
configuration key and exposing its state over IPC to `soos-admin` and the GUI; the Android foreground
service and GATT characteristic; the `cargo build --timings` critical path of the crate PR. The purge
of the store is already covered by `scripts/uninstall.sh --purge-data` (all of `/var/lib/soos`).
