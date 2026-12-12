# Proximity Crate (`soos-proximity`)

`crates/proximity` holds the pure logic of the soos Bluetooth Low Energy (BLE) proximity token:
the owner's paired phone (later a Wear OS watch) near the PC. It is part A of the proximity epic
(GitHub #681, issue #682) and follows ADR 2026-12-12 "BLE Proximity Token Foundation" in
`AI/DECISIONS.md`.

**Proximity alone never unlocks.** The proximity state only removes rights (the face and presence
gate and the walk-away lock of #683). It adds a right only together with an explicit user action
and a signed challenge (#684). RSSI can be relayed and amplified; commodity BLE has no secure
distance bounding.

## Rules

- `#![forbid(unsafe_code)]`, workspace lints, listed in `test_business_crates_forbid_unsafe_code`.
- `std` only: no dependency, no I/O, no clock, no thread, no logging or printing
  (`soos-invariants::proximity_crate_contract`, PXY12–PXY15).
- Only `soos-daemon` and `soos-admin-cli` depend on it. `soos-pam` never may: the resolved PAM
  graph refuses `soos-proximity` and every D-Bus or Bluetooth client crate.
- No device address, RSSI value or key appears in `Debug` output; the identity address has no
  `Display`.

## Modules

| Module | Items | Purpose |
|---|---|---|
| `device` | `DeviceId`, `IdentityAddress`, `DevicePublicKey`, `PairedDevice`, `DeviceError` | Fixed-size paired-device record: 16-byte random id (32 lowercase hex digits), 6-byte Bluetooth identity address (all-zero and broadcast refused), 65-byte uncompressed SEC1 P-256 public key. |
| `config` | `ProximityConfig`, `ConfigError` | Thresholds (default `near_dbm` −65, `away_dbm` −80, at least 5 dB hysteresis), median window `1..=15`, dwell times `500..=300000` ms (default 2 s near, 10 s away), absence timeout `1000..=600000` ms (default 15 s, never shorter than the away dwell). |
| `filter` | `RssiFilter` | Moving median over a fixed array of at most 15 samples; samples outside −127..=20 dBm are refused; an even count takes the lower (weaker) middle. |
| `machine` | `ProximityMachine`, `ProximityState`, `Transition`, `TransitionCause` | The state machine below. |
| `challenge` | `ProximityChallenge`, `PcId`, `ChallengeSignature`, `ChallengeError` | Wire format of the signed challenge of #684. |
| `record` | `encode_record`, `decode_record`, `RecordError` | Canonical text form of the pairing record. |

## State machine

`ProximityMachine` starts in `Uncertain` and reports each change once as a `Transition`
(`from`, `to`, `at_ms`, `cause`):

| From | Event | To | Cause |
|---|---|---|---|
| any but `Near` | median ≥ `near_dbm` held for `near_dwell_ms` | `Near` | `StrongSignal` |
| any but `Away` | median ≤ `away_dbm` held for `away_dwell_ms` | `Away` | `WeakSignal` |
| any but `Away` | no valid sample for `sample_timeout_ms`, adapter available | `Away` | `NoSamples` |
| any but `Uncertain` | `adapter_unavailable` (BlueZ deadline, Bluetooth off) | `Uncertain` | `AdapterUnavailable` |
| any | median inside the band | unchanged | — |

While the adapter is unavailable, silence never becomes `Away`; `adapter_ready` restarts the
absence clock. Times are monotonic milliseconds passed by the caller; a step back is clamped. Two
transitions driven by samples or silence are at least the smaller dwell apart (property test), so
noise around a threshold never flaps the state faster than the dwell. Only `Near` may satisfy a
gate (`is_near`); `Uncertain` and `Away` both fail closed.

## Challenge format (#684)

71 bytes, big-endian integers: magic `SOOSPX` (6), version `1` (1), nonce (32, never all-zero),
PC id (16), issued at (8, Unix ms), expires at (8, Unix ms, lifetime `1..=5000` ms). The device
signs `soos-proximity-challenge-v1\0` followed by the encoding with its Keystore P-256 key and
answers the raw 64-byte `r || s` signature. `is_live_at(now)` holds on `[issued_at, expires_at)`.
Nothing verifies a signature in this slice.

## Pairing record (`record`)

`encode_record` / `decode_record` give the one canonical text form of the pairing record the daemon
stores (at most `MAX_RECORD_LEN` = 512 bytes; the canonical form is 230):

```text
soos-proximity-pairing v1
id=<32 lowercase hex digits>
address=<XX:XX:XX:XX:XX:XX, uppercase>
public_key=<130 lowercase hex digits>
```

Any other order, a missing or extra line, `\r`, another case, a reserved address or a compressed key
is refused. `RecordError` names the faulty field only, never its value. The module is pure; the
file I/O lives in the daemon.

## BlueZ adapter seam and pairing store (`soos-daemon`)

Second slice of #682, ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store". Module
`crates/daemon/src/proximity/`:

| Item | Role |
|---|---|
| `BluezAdapter` | Trait: `connect`, `start_discovery(address)` (LE discovery filtered on the bonded identity address), `device_rssi(address)` (`Ok(None)` = no reading). |
| `ZbusBluez` | Production backend: `org.bluez` on the pinned system bus address, adapter `hci0`, every round trip under the zbus `method_timeout` and an explicit timeout; no object server, name or signal match. |
| `ProximityMonitor` | Runs every adapter call under its deadline (clamped to `10..=500` ms, `BLUEZ_CALL_TIMEOUT_MS`) and feeds `ProximityMachine`. A call past its deadline or any `BluezError` gives `Uncertain` at once. Logs only the transition (state names and cause). |
| `PairingStore` | One record `device` in `/var/lib/soos/proximity/` (`0700` directory, `0600` record, owned by the daemon's user). Symlinks refused (`symlink_metadata`, `O_NOFOLLOW`), foreign owner or loose mode refused, size bounded; atomic save (`create_new` temporary file, `sync_all`, `rename`, directory sync), nothing left on failure. |

The module is **not wired**: the daemon never starts the monitor or reads the state yet, so the
gate is off and no unlock decision depends on it (invariant PXY21). Tests use the scripted
`MockBluez` double (`crates/daemon/tests/it/proximity_tests.rs`); nothing touches the system bus.

## `soos-admin proximity status`

Read-only report of the store: `not paired`, `paired` (with the random device id), `INVALID`
(anything the daemon would refuse) or `unknown` (permission denied: the store is root-only), and
`Gate: off`, `Monitor: not running`. `--format json` gives `pairing`, `device_id`, `gate`,
`monitor`, `dir`. It never prints the Bluetooth address or the public key and never writes.
`--dir` points it at another directory (tests).

## Still to come on #682

`soos-admin proximity pair|unpair` (bonding, the soos GATT service check, the confirmation code,
nothing stored on failure), starting the monitor in the daemon behind an opt-in configuration key
with its state over IPC to `soos-admin` and the GUI, the Android foreground service and GATT
characteristic. `scripts/uninstall.sh --purge-data` already removes `/var/lib/soos`, the store
included.
