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
- No crate depends on it yet. `soos-pam` never may: the resolved PAM graph refuses
  `soos-proximity` and every D-Bus or Bluetooth client crate.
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

## Still to come on #682

The BlueZ adapter in `soos-daemon` (system bus at the pinned address, every call under a deadline)
and its mock, `soos-admin proximity pair|unpair|status`, the Android foreground service and GATT
characteristic, the state in `soos-admin` and the GUI, and the purge of
`/var/lib/soos/proximity/` on uninstall.
