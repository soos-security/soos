# Architect Spec — Proximity Pairing and Calibration (GitHub #682, last PC slice)

Epic #681. Branch `feat/proximity-pairing`. Walkthrough 409. ADR 2026-12-12 "Proximity Pairing,
Calibration and the Phone Contract". Matrix PXY32–PXY40. Follows ADR 2026-12-12 "BLE Proximity
Token Foundation", "BLE Proximity Adapter Seam and Pairing Store" and "Proximity Gate and
Walk-Away Lock" (#683, already merged).

## Owner decisions in force (2026-12-12)

1. The phone first (the watch comes with #684).
2. Bluetooth off or broken: the gate is ignored.
3. The gate covers `sudo`, `su` and polkit.

Decided here under the delegation of 2026-12-10 (safest option):

- **No live reload.** The daemon reads the pairing only at start. `pair` and `unpair` print
  "Restart soos-daemon to apply" and never signal the daemon: no new signal handler, IPC verb or
  privilege path. A restart is root-only already and re-runs every start-up check.
- **One phone.** `pair` refuses while a record exists ("run `soos-admin proximity unpair`
  first"); it never overwrites.
- **A phone already bonded to the PC is refused.** Numeric comparison only happens on a fresh
  bond; the owner removes the old bond first. `pair` never removes a bond it did not create.
- **Numeric comparison is mandatory.** A bond that completes without a `RequestConfirmation`
  (Just Works) is removed and refused.
- **The Android side is specified, not built.** The TWA shell (#735, #746) has no Bluetooth code;
  the foreground service needs four new Android permissions (`BLUETOOTH_ADVERTISE`,
  `BLUETOOTH_CONNECT`, `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_CONNECTED_DEVICE`) that the owner
  must approve (the APK's permissions are an allowlist checked with `aapt2` in CI, ADR
  2026-12-11 of #735). The phone contract is
  fixed in `Docs/PROXIMITY_PAIRING.md`.

## Pure logic (`soos-proximity`, still `std` only)

### `calibration` module

| Item | Value / meaning |
|---|---|
| `MIN_CALIBRATION_SAMPLES` | 5 valid samples at least |
| `MAX_CALIBRATION_SAMPLES` | 64; more is `TooManySamples` (the caller bounds its buffer) |
| `MIN_DESK_DBM` | −82: a weaker desk median is `SignalTooWeak` (the phone would read `Away` at the desk) |
| `NEAR_MARGIN_DB` | 8: `near = desk median − 8` |
| `CALIBRATED_HYSTERESIS_DB` | 12: `away = near − 12` |
| `NEAR_DBM_MIN` / `NEAR_DBM_MAX` | −90 / −45 (clamp of `near`) |
| `AWAY_DBM_MIN` / `AWAY_DBM_MAX` | −102 / −57 (`near` clamp − 12) |
| `RssiThresholds { near_dbm, away_dbm }` | `new` refuses a value outside its clamp or a gap below `MIN_HYSTERESIS_DB`; `apply(ProximityConfig)` replaces the two thresholds |
| `calibrate(&[i16])` | drops samples outside −127..=20 dBm, needs 5, takes the median (lower middle, as `RssiFilter`), refuses below −82, clamps |
| `CalibrationError` | `TooFewSamples`, `TooManySamples`, `SignalTooWeak`; no value in `Display` |

The default thresholds (−65 / −80) satisfy `RssiThresholds::new`.

### `gatt` constants (the phone contract)

- `PROXIMITY_SERVICE_UUID` = `d9c06436-ec18-47d9-af3f-f640b35b969d` (advertised, and the GATT
  primary service).
- `PROXIMITY_KEY_CHARACTERISTIC_UUID` = `7f194246-4ca5-4327-88c6-81a2ed39e496` (read, encrypted
  link required; value: the 65-byte uncompressed SEC1 P-256 public key).

### `record` v2 (compatible)

```text
soos-proximity-pairing v2
id=<32 lowercase hex>
address=<XX:XX:XX:XX:XX:XX>
public_key=<130 lowercase hex>
near_dbm=<canonical decimal>
away_dbm=<canonical decimal>
```

- `PairingRecord { device, thresholds: Option<RssiThresholds> }`.
- `encode_pairing_record`: v2 with thresholds, v1 without (byte-identical to `encode_record`).
- `decode_pairing_record`: v1 (thresholds `None`) or v2; canonical only (`-73`, never `-073`,
  `+5` or spaces); invalid thresholds refused.
- `decode_record` accepts both and returns the device (so `soos-admin proximity status` and the
  daemon read a v2 record); `encode_record` stays v1.
- `PairingRecord::proximity_config()`: the default config with the thresholds applied.

## BlueZ pairing client (`crates/bluez-pairing`, package `soos-bluez-pairing`)

New crate (crate-granularity rule: a platform adapter with its own domain). Depends on `zbus`,
`tokio`, `serde`, `futures-core`, `thiserror`; **not** on `soos-proximity` (it moves strings and
bytes; validation stays with the caller). Consumer: `soos-admin-cli` only.

- `PairingBluez` (synchronous seam, mocked in the admin tests): `ensure_adapter`,
  `find_phone(service_uuid, scan_for)`, `bond(device, confirm, timeout) -> BondMethod`,
  `identity_address(device) -> DeviceAddress`, `read_characteristic(device, service, chr,
  timeout)`, `sample_rssi(device, duration, max)`, `remove_bond(device)`.
- `DeviceHandle` (BlueZ object path), `DeviceAddress`, `ConfirmationCode`: redacted `Debug`, no
  `Display`.
- `PairingError`: no payload (no address, path, code, key or bus text).
- `ZbusPairingBluez`: a current-thread Tokio runtime owned by the client; the pinned system bus
  address; every call under `tokio::time::timeout` and the zbus `method_timeout`
  (`CALL_TIMEOUT_MS` = 2 s; `Pair` under the caller's bond timeout, `CancelPairing` on expiry;
  `Connect` and the service resolution under the read timeout). The agent object
  (`org.bluez.Agent1`, capability `DisplayYesNo`) is served by hand on the client's own
  connection for the bond only: no object server, no well-known name; a call whose sender is not
  the current owner of `org.bluez` is rejected; every method but `RequestConfirmation`,
  `Release` and `Cancel` is rejected.

## Admin CLI (`soos-admin proximity pair | unpair`)

Root only (`geteuid() == 0`, else exit 1 before any I/O). Flow of `pair` (`proximity_pair::pair`,
generic over `PairingBluez` and `PairingUi`):

1. The store holds no record (`AlreadyPaired`) and is trusted (`StoreRefused`).
2. `ensure_adapter`; `find_phone(PROXIMITY_SERVICE_UUID, 30 s)`.
3. `bond(…, 60 s)`: the UI shows the six-digit code and asks `yes`; a refusal is `Rejected`; a
   bond without confirmation is `NoNumericComparison`.
4. From here every failure removes the bond (best effort) before returning:
   `identity_address` (a resolvable or non-resolvable random address is `NotIdentityAddress`);
   `read_characteristic(…, 15 s)` and `DevicePublicKey::from_sec1_uncompressed`;
   `sample_rssi(10 s, 64)` and `calibrate`; a random `DeviceId`; the atomic write.
5. Success prints the device id and the thresholds, never the address, key or code, and
   "Restart soos-daemon to apply".

The writer mirrors `PairingStore::save` (directory `0700` created when missing, `.device.tmp`
with `create_new` + `O_NOFOLLOW` + `0600`, `sync_all`, `rename`, directory sync, the temporary
file removed on failure) — same rule as the read side: the admin CLI never links the daemon.

`unpair`: reads the record; removes it first (the PC stops trusting the phone even when
Bluetooth is off), then the bond, found by its `Address` / `AddressType` through one bounded
`GetManagedObjects` (BlueZ keeps the object named after the private address the phone was first
seen with; candid review MAJOR); a device BlueZ does not know is reported, exit 1
(`DoesNotExist` on the removal itself is success). No record: "not paired", exit 0
(idempotent). A record the store refuses for its content is removed when the directory is
trusted. A bond removal failure exits 1 with "remove the bond with bluetoothctl".

## Daemon

`gate::load_pairing_record` returns the `PairingRecord`; `main.rs` builds the monitor with
`record.proximity_config()` (calibrated thresholds, defaults for a v1 record). `load_pairing`
is kept. `PairingStore::load_record` / `save_record` added; `load` / `save` unchanged.

## Tests (TDD, red first)

- PXY32 calibration (clamps, too few/many, too weak, invalid samples ignored, lower median).
- PXY33 record v2 (round trip, v1 compatibility, canonical thresholds, `decode_record` on v2).
- PXY34 admin pair success with a mock BlueZ: record `0600` in a `0700` directory, thresholds,
  the code shown, nothing sensitive printed.
- PXY35 every failure stores nothing (and removes the bond after it was created).
- PXY36 unpair (record and bond removed, idempotent, Bluetooth off still removes the record).
- PXY37 store permissions and refusals (already paired, refused directory).
- PXY38 daemon: a calibrated, paired, Near phone allows face; `load_pairing_record`.
- PXY39 static rules of `soos-bluez-pairing` (pinned bus, timeouts, no object server, no log or
  print, agent sender check) and of the admin writer.
- PXY40 docs, ADR, phone contract.
