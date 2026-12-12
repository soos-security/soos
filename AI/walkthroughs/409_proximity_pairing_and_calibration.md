# Walkthrough 409 — Proximity pairing and calibration

- **Date**: 2026-12-12
- **Issue**: GitHub #682 (epic #681), the last PC slice — **Branch**: `feat/proximity-pairing`
- **Owner decisions in force** (2026-12-12): the phone first; Bluetooth off or broken ignores the
  gate; the gate covers `sudo`, `su` and polkit. Everything else was decided under the delegation
  of 2026-12-10 (safest option) and recorded in the ADR.
- **ADR**: 2026-12-12 "Proximity Pairing, Calibration and the Phone Contract"
- **Spec**: `AI/architect_spec_proximity_pairing.md`
- **Matrix criteria**: PXY32–PXY40 (new)
- **Number**: 401–408 were claimed by parallel branches, so this walkthrough is 409.

## 1. Context

Walkthrough 405 wired the proximity gate and the walk-away lock into the daemon, but nothing could
write the pairing record: on real hardware the gate read `IGNORED (no phone paired)`. This change
adds `soos-admin proximity pair | unpair`, the per-phone calibration of the `Near` / `Away`
thresholds, and fixes the phone's side of the contract.

## 2. Change

- `soos-proximity` (pure, still `std` only):
  - `calibration`: `calibrate(samples) -> RssiThresholds` (desk median − 8 dB, clamped to
    −90..=−45; away 12 dB lower; at least 5 valid samples, at most 64; a desk below −82 dBm
    refused) and `RssiThresholds::new` / `apply`.
  - `record` v2: `PairingRecord`, `encode_pairing_record`, `decode_pairing_record`; canonical
    `near_dbm` / `away_dbm` lines after the v1 fields; uncalibrated records stay v1 byte for byte;
    `decode_record` reads both.
  - `gatt`: the service and public-key characteristic UUIDs of the phone contract.
- New crate `soos-bluez-pairing` (`crates/bluez-pairing`): the synchronous `PairingBluez` seam and
  `ZbusPairingBluez` — pinned system bus, every call bounded, a one-shot `DisplayYesNo` agent
  served by hand (no object server) that only answers the owner of `org.bluez`, numeric comparison
  only, GATT read, RSSI sampling, bond removal. Used only by `soos-admin-cli`.
- `soos-admin-cli`:
  - `proximity_pair::pair` / `unpair`, generic over `PairingBluez` and `PairingUi`;
  - `proximity::write_record` / `remove_record` / `read_record` (the store rules of the daemon,
    duplicated as for the read side);
  - `soos-admin proximity pair | unpair` (root only; terminal code prompt bounded to 60 s).
- `soos-daemon`: `PairingStore::load_record` / `save_record`, `gate::load_pairing_record`; the
  monitor runs with `PairingRecord::proximity_config()`.

## 3. Decisions taken under delegation (safest option)

1. **Restart, no reload**: the commands print "restart soos-daemon" and never signal the daemon.
2. **One phone, never overwritten**; **a device already bonded is refused**, never unbonded.
3. **Numeric comparison is mandatory**: a Just Works bond is removed and refused.
4. **Unpair removes the record first**, so the PC stops trusting the phone even with Bluetooth
   off.
5. **The Android side is specified, not built**: it needs four new Android permissions, an owner
   decision (`Docs/PROXIMITY_PAIRING.md` "The phone contract").

## 4. Tests

| Row | Where | What |
|---|---|---|
| PXY32 | `crates/proximity/tests/it/calibration_tests.rs` | calibration formula, clamps, refusals, property |
| PXY33 | `crates/proximity/tests/it/record_tests.rs` | record v2, v1 compatibility, canonical form |
| PXY34–PXY37 | `crates/admin-cli/tests/proximity_pair_tests.rs` | pair success, every failure stores nothing, unpair, store permissions, root |
| PXY38 | `crates/daemon/tests/it/proximity_gate_tests.rs` | calibrated record loaded; a paired `Near` phone allows face |
| PXY39–PXY40 | `tests/invariants/src/proximity_pairing_contract.rs` | static rules, docs |

Contract changes (no assertion weakened): the business-crate list gains `bluez-pairing`
(31 → 32 entries) and the `zbus` manifest allow-list of
`presence_unlock_contract::test_pau_zbus_is_used_only_by_the_daemon` gains
`crates/bluez-pairing/Cargo.toml` (4 → 5), as `soos-locate` did.

## 5. Build cost (`cargo build --timings`)

Clean dev builds of `-p soos-admin-cli` (the only consumer of the new crate) in a fresh target
directory, with no compiler wrapper or linker override, on the development laptop:

| | Units | Total | Critical path |
|---|---|---|---|
| Before (`main` at a33874a6) | 134 | 10.9 s | … (slowest unit: the `v4l2-sys-mit` build script, 2.9 s) → `soos-admin-cli` (1.3 s) → `soos-admin` bin (0.4 s) |
| After (this branch) | 167 | 16.0 s | … → `tokio` (2.6 s) → `zbus` (4.8 s) → `soos-bluez-pairing` (0.6 s) → `soos-admin-cli` (1.4 s) → `soos-admin` bin (0.7 s) |

`soos-admin-cli` now pulls `tokio` and `zbus` through `soos-bluez-pairing`, so its own critical
path runs through `zbus` (about +5 s on a clean build; incremental builds of the admin CLI do not
rebuild them). The workspace critical path is unchanged: `soos-daemon`, `soos-gui` and
`soos-remote` already build `tokio` and `zbus`, and the `ort`/`egui` chains dominate. The pure
`soos-proximity` crate (item 5 of the #814 plan, the crate PR's note) stays a 0.5 s `std`-only
leaf that starts within the first 3 s and is never on any critical path.

## 6. Candid review fixes

The candid review asked for changes (CHANGES_REQUESTED); all are fixed on this branch:

- **MAJOR, device object path.** BlueZ names a device object after the address it was first seen
  with (`dev_<RPA>` for a phone) and keeps that path after bonding. `DeviceHandle::from_address`
  is gone; handles come only from BlueZ. `unpair` finds the bond with
  `PairingBluez::device_for_address` (one bounded `GetManagedObjects`, matched on `Address` and a
  stable `AddressType`, a single bonded object preferred), and a record whose device BlueZ does
  not know is reported (`DeviceNotFound`, exit 1). The daemon's `ZbusBluez` resolves the RSSI
  object the same way and caches the path until BlueZ forgets it or the connection resets. Tests
  use object paths that differ from the identity address.
- **MINOR 1, failed bond.** A refused code, a bond error or a bond timeout now removes that
  device's bond (best effort); BlueZ's `AlreadyExists` does not (that bond is not ours).
- **MINOR 2, key on the curve.** The GATT key is checked with `p256::PublicKey::from_sec1_bytes`
  before it is stored (`soos-admin-cli` gains `p256`; `soos-bluez-pairing` keeps its dependency
  set); an off-curve key is refused.
- **MINOR 3, bounded answer.** `pair` refuses a stdin that is not a terminal; the answer is read
  with `poll` on the time left and a `read` of what is there (64 bytes at most), never a blocking
  `read_line`.

## 7. Not verifiable here

- That BlueZ keeps the `dev_<RPA>` object path after bonding, and the lookup by `Address`, on a
  real adapter and phone.
- Bonding a real phone (agent round trip, numeric comparison on both screens, IRK distribution,
  GATT read over the encrypted link) and the calibration at a real desk: hardware validation,
  once the Android side exists.
- The Android foreground service and GATT server: not built (owner approval of the permissions).
