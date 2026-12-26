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
| `record` | `encode_record`, `decode_record`, `PairingRecord`, `encode_pairing_record`, `decode_pairing_record`, `RecordError` | Canonical text form of the pairing record; v2 carries the calibrated thresholds. |
| `calibration` | `calibrate`, `RssiThresholds`, `CalibrationError` | Per-phone `Near` / `Away` thresholds from desk samples at pairing (GitHub #682). |
| `gatt` | `PROXIMITY_SERVICE_UUID`, `PROXIMITY_KEY_CHARACTERISTIC_UUID`, `TAP_CHALLENGE_CHARACTERISTIC_UUID`, `TAP_RESPONSE_CHARACTERISTIC_UUID` | The phone contract: advertised service, public-key characteristic (`Docs/PROXIMITY_PAIRING.md`) and the two tap unlock characteristics of #684 (`Docs/PROXIMITY_TAP_UNLOCK.md`). |
| `notice` | `TapNoticeLedger`, `TapNoticeRecord`, `phone_fingerprint` | What the daemon tells `soos-remote` about accepted tap unlocks for the activity notice of #684: one record (count since the daemon started, newest time, 32-bit fingerprint of the phone's device id), neutral for any other UID; nothing secret (`Docs/PROXIMITY_TAP_UNLOCK.md` section 2). |
| `arbiter` | `UnlockArbiter`, `RemoteGate`, `MAX_ARBITER_UIDS` (16), `MAX_TAP_UNLOCK_IN_FLIGHT_MS` (15 000) | The rate limit shared by the tap unlock and the remote unlock of #684 (owner decision of 2026-12-23, option A): one 2 s interval per account for both paths, a tap unlock in flight until its `UnlockSession` returned, a tap lockout that also refuses the remote unlock; remote permits are attempts, never failures (`Docs/PROXIMITY_TAP_UNLOCK.md` section 2). |
| `tap` | `TapUnlock`, `TapContext`, `TapResponse`, `TapRefusal`, `TapGrant`, `SignatureVerifier` | Tap to unlock of #684: challenge issue, bounded replay cache, rate limit and lockout, typed refusals; the ECDSA check is a seam the daemon implements with `p256` (`Docs/PROXIMITY_TAP_UNLOCK.md`). |
| `gate` | `GateMode`, `GatePath`, `AdapterHealth`, `PairingState`, `GateDecision`, `decide` | The proximity gate decision of #683 (table below). |
| `walk_away` | `WalkAwayTimer`, `DEFAULT_WALK_AWAY_DELAY_S` (30), `MIN_`/`MAX_WALK_AWAY_DELAY_S` (10/600) | One-shot walk-away lock timer of #683. |
| `status` | `RuntimeStatus`, `encode_status`, `decode_status`, `StatusError` | Canonical text form of the daemon's runtime status file. |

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
gate (`is_near`); `Uncertain` and `Away` both refuse while the adapter works (see the gate below
for Bluetooth off or broken).

## Challenge format (#684)

71 bytes, big-endian integers: magic `SOOSPX` (6), version `1` (1), nonce (32, never all-zero),
PC id (16), issued at (8, Unix ms), expires at (8, Unix ms, lifetime `1..=5000` ms). The device
signs `soos-proximity-challenge-v1\0` followed by the encoding with its Keystore P-256 key and
answers the raw 64-byte `r || s` signature. `is_live_at(now)` holds on `[issued_at, expires_at)`.
The answer and its verification are the `tap` module (GitHub #684, ADR 2026-12-19 "Proximity Tap
Unlock: Signed Challenge From the Paired Phone", `Docs/PROXIMITY_TAP_UNLOCK.md`); the crate still
has no dependency: `soos-daemon` checks the ECDSA P-256 signature behind `SignatureVerifier`.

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

**Version 2** (GitHub #682, ADR 2026-12-12 "Proximity Pairing, Calibration and the Phone
Contract") is written by `soos-admin proximity pair`: header `soos-proximity-pairing v2`, the same
three fields, then `near_dbm=<decimal>` and `away_dbm=<decimal>` in their canonical spelling
(`-73`; never `-073`, `+5` or a space), which must pass `RssiThresholds::new`. `PairingRecord`
holds the device and `Option<RssiThresholds>`; `encode_pairing_record` writes v1 when there are no
thresholds (byte for byte `encode_record`), so a v1 reader never meets a v2 file it does not need.
`decode_record` accepts both versions and returns the device; `decode_pairing_record` returns the
whole record; `PairingRecord::proximity_config()` is the default configuration with the
thresholds applied (the defaults for a v1 record).

## Calibration (`calibration`)

`calibrate(samples)` turns the RSSI sampled at the desk during pairing into `RssiThresholds`:

| Rule | Value |
|---|---|
| Samples | outside −127..=20 dBm dropped (127 is BlueZ's "no reading"); at least `MIN_CALIBRATION_SAMPLES` (5) valid, at most `MAX_CALIBRATION_SAMPLES` (64) in all |
| Desk level | the median (lower middle for an even count, like `RssiFilter`) |
| Too weak | a desk median below `MIN_DESK_DBM` (−82) is `SignalTooWeak`: the phone would read `Away` on the desk |
| `near_dbm` | desk median − `NEAR_MARGIN_DB` (8), clamped to `NEAR_DBM_MIN..=NEAR_DBM_MAX` (−90..=−45) |
| `away_dbm` | `near_dbm` − `CALIBRATED_HYSTERESIS_DB` (12), so within −102..=−57 |

The desk itself always reads `Near` after calibration, and every calibration applies to a valid
`ProximityConfig` (property test PXY32). `RssiThresholds::new` refuses any pair outside the clamps
or closer than `MIN_HYSTERESIS_DB` (5); the default thresholds (−65/−80) pass. `CalibrationError`
names no value.

## BlueZ adapter seam and pairing store (`soos-daemon`)

Second slice of #682, ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store". Module
`crates/daemon/src/proximity/`:

| Item | Role |
|---|---|
| `BluezAdapter` | Trait: `connect`, `start_discovery(address)` (LE discovery filtered on the bonded identity address), `device_rssi(address)` (`Ok(None)` = no reading). |
| `ZbusBluez` | Production backend: `org.bluez` on the pinned system bus address, adapter `hci0`, every round trip under the zbus `method_timeout` and an explicit timeout; no object server, name or signal match. It never connects the phone (GitHub #917): the tap path uses the link only when BlueZ reports it up. |
| `keep_link` (`gatt_link.rs`) | GitHub #917: while tap unlock runs, one dedicated connection registers the GATT profile application of `soos_proximity::gatt_profile` with BlueZ (LE-only auto-connect of the bonded phone) and answers its two static objects for the owner of `org.bluez` only, by hand on a `MessageStream`; no object server, well-known name or signal match. See "GATT profile application" below. |
| `ProximityMonitor` | Runs every adapter call under its deadline (clamped to `10..=500` ms, `BLUEZ_CALL_TIMEOUT_MS`) and feeds `ProximityMachine`. A call past its deadline or any `BluezError` gives `Uncertain` at once. Logs only the transition (state names and cause). |
| `PairingStore` | One record `device` in `/var/lib/soos/proximity/` (`0700` directory, `0600` record, owned by the daemon's user). Symlinks refused (`symlink_metadata`, `O_NOFOLLOW`), foreign owner or loose mode refused, size bounded; atomic save (`create_new` temporary file, `sync_all`, `rename`, directory sync), nothing left on failure. |

Since #683 the module is wired only through the gate handle (invariant PXY21, widened): the
dispatcher and the presence worker ask `ProximityGate`, `main.rs` starts the `ProximityRunner`,
and nothing else names the module. Tests use the scripted
`MockBluez` double (`crates/daemon/tests/it/proximity_tests.rs`); nothing touches the system bus.

## Proximity gate and walk-away lock (#683)

ADR 2026-12-12 "Proximity Gate and Walk-Away Lock". Owner decisions of 2026-12-12: the gate and
the walk-away lock ship together; the phone first; **Bluetooth off or broken ignores the gate**
(not fail closed); the gate also covers `sudo`, `su` and polkit; off by default.

### Configuration (`/etc/soos/daemon.toml`)

```toml
[proximity]
gate = "face_and_presence"   # "off" (default) | "face_and_presence" | "presence_only"
walk_away_lock = true        # default false
walk_away_delay_s = 30       # 10..=600, default 30
```

Unknown keys and values are hard config errors naming the key only.

### Gate decision (`soos_proximity::decide`)

In order: a mode that does not cover the path (`presence_only` for a face `Auth`) → `NotGated`;
no paired phone → `Ignored(NotPaired)`; a refused pairing store → `Refuse(PairingInvalid)`;
adapter `Off` / `Missing` / `Broken` → `Ignored`; otherwise `Near` → `Allow`, `Uncertain` →
`Refuse(Uncertain)`, `Away` → `Refuse(Away)`. An adapter that has not answered yet (`Unknown`, the
first second after start) counts as working, so the gate starts closed. `Broken` covers every
other BlueZ failure: a call past its deadline, a bus error, a malformed reply, a BlueZ error.
The adapter counts as `Off`, `Missing` or `Broken` only after three failed polls in a row
(`UNAVAILABLE_AFTER_FAILURES`); before that it stays `Unknown` and the gate refuses, so one
transient BlueZ error never opens the gate. Each reading is stamped: a reading older than
`GATE_STALE_AFTER_MS` (5 s), or a runner that died, reads `Uncertain` with an `Unknown` adapter
and refuses.

A refusal of a face `Auth` (any service) is answered `Unavailable`/`PolicyRefused` before the
attempt reservation and any camera wake: the PAM module returns `PAM_IGNORE` and the password
prompt follows. The lock screen shows the generic text, never "phone not nearby" (open question 2
of #683; the generic text is the safe default). A presence tick skips with
`SkipReason::ProximityGate` before the lid check and the camera wake, and the gate is asked again
right before `UnlockSession` (`ScanOutcome::ProximityRefused`).

### Walk-away lock (`WalkAwayTimer`)

Starts disarmed; `Near` with a working adapter arms it. `Away` with a working adapter for
`walk_away_delay_s` fires once and disarms: never twice for one departure, re-armed only by the
next `Near`; `Uncertain` and an unavailable adapter never lock and restart the clock. The daemon
then calls logind `LockSession` on every seat session that is not locked yet (the call
`POST /api/lock` makes) through the dedicated `ZbusLogind::lock_session`, under a 3 s bound; it
never unlocks.

### Runtime status

The `ProximityRunner` polls every second and writes `/run/soos/proximity-status` (`root:soos`
`0640`: the file takes the group of `/run/soos`, so members of the socket group read it; atomic,
enums only: gate, walk-away, pairing, state, adapter) on every change; the file is
removed when the daemon stops. An adapter that becomes unavailable is logged once per change
(`warn`, "the proximity gate is ignored"), its recovery once (`info`). A supervisor task watches
the runner: a runner that panics or returns closes the gate until the daemon restarts, and a
stalled one closes it until it answers again; both are logged once and written to the file. `soos-admin status`
prints a `Proximity Gate:` line, for example
`IGNORED (Bluetooth off: face and presence work without the phone) [pairing paired, gate
face_and_presence, ...]`; users outside the socket group see "unknown (permission denied; run as
root)", from `soos_proximity::{gate_view, gate_effect, pairing_label, phone_label,
bluetooth_label}`. `soos-gui` shows two rows in the analysis tile of Live while the file exists,
"Nearby phone" (`Near`, `Not paired`, `Pairing not valid`, ...) and "Phone needed to unlock" (`Yes,
phone near`, `Ignored: Bluetooth is off`, `Yes, phone away`, ...), reread at most every 2 s, with
words of its own from the same `gate_view` (they were `Proximity Phone:` and `Proximity Gate:` before
GitHub #920). Both are fixed texts, never an address, a key or a signal value.

The monitor finds the phone's BlueZ object by its `Address` / `AddressType` with the pairing
side's rule (one match, or the single bonded one among several; anything else is ambiguous and
gives no reading). A lookup that finds nothing is not repeated for 3 s
(`bluez::DEVICE_LOOKUP_RETRY_MS`).

### What the gate protects against, and what it does not

- **Protects**: a thief with the PC but not the phone cannot use face or presence unlock, even with
  a working presentation attack (mitigates #516 and #570); a walk-away locks the session.
- **Does not protect**: a **relay** attack that carries the phone's signal (it can at worst hold
  the gate open, which is the behaviour without the feature); a thief who has the phone too; a face
  match while the owner sits nearby; and, by the owner's choice, a thief who switches Bluetooth off
  (for example the airplane-mode key or `rfkill` at the lock screen) or breaks the adapter: the
  gate is then **ignored** and face works as without the feature (residual risk recorded in the
  ADR, visible in the status).

## `soos-admin proximity status`

Read-only report of the store: `not paired`, `paired` (with the random device id), `INVALID`
(anything the daemon would refuse) or `unknown` (permission denied: the store is root-only), and
`Gate: off`, `Monitor: not running`. `--format json` gives `pairing`, `device_id`, `gate`,
`monitor`, `dir`. It never prints the Bluetooth address or the public key and never writes.
`--dir` points it at another directory (tests).

With the runner running (#683) it also reads `<--runtime-dir>/proximity-status` (default
`/run/soos`): `gate` (mode), `gate_effect` (what the gate does now; `IGNORED (...)` when Bluetooth is
off, missing or broken), `walk_away_lock`, `state`, `adapter`, `monitor: running`. Without the
file the gate is `off` and the monitor `not running`. `Thresholds:` (JSON `thresholds`) shows the
calibrated `near` / `away` levels of the record, or `default (not calibrated)` for a v1 record.

## `soos-admin proximity pair | unpair`

Root-only pairing of the owner's phone (GitHub #682): BlueZ bond with numeric comparison, the soos
GATT service check, the public-key read, the calibration above, one calibrated v2 record, nothing
stored on any failure; `unpair` removes the record and the bond. The daemon's monitor runs with the
record's thresholds (`PairingStore::load_record`, `gate::load_pairing_record`). The daemon reads
the pairing only at start: restart `soos-daemon` after either command. See
`Docs/PROXIMITY_PAIRING.md` (usage, phone contract) and `Docs/BLUEZ_PAIRING_CRATE.md` (the BlueZ
client).

## Still to come on #682

The Android foreground service and GATT characteristic (specified in
`Docs/PROXIMITY_PAIRING.md`, waiting for the owner's approval of four new Android permissions), and
the state in the GUI. Until the phone side ships, `pair` finds no phone advertising the soos
service, so the gate and the walk-away lock stay inactive on real hardware (no record:
`IGNORED (no phone paired)`). `scripts/uninstall.sh --purge-data` already removes
`/var/lib/soos`, the store included; the status file lives under `/run/soos` and is removed at
daemon stop.

## GATT profile application (GitHub #917)

ADR 2026-12-24 "LE-Only Proximity Link Through a BlueZ GATT Profile". The daemon never calls
`org.bluez.Device1.Connect`: on a dual-mode phone that call brings up the classic profiles (BlueZ
5.86 `dev_connect()`). While tap unlock runs (`[proximity] tap_unlock = true` with a paired
phone), `keep_link` registers one application with `org.bluez.GattManager1` on `hci0`; BlueZ marks
the bonded phone for kernel auto-connect, which is LE only.

Pure part, `soos_proximity::gatt_profile`:

| Path | Interface | Content |
|---|---|---|
| `/org/soos/gatt` (`APP_ROOT_PATH`) | `org.freedesktop.DBus.ObjectManager` | `GetManagedObjects` returns the one profile object |
| `/org/soos/gatt/profile0` (`PROFILE_PATH`) | `org.bluez.GattProfile1` | read-only `UUIDs` = the soos proximity service UUID; `Release` is acknowledged |

- `dispatch(&Call, sender_is_bluez)`: constant answers (`ManagedObjects`, `ProfileProperties`,
  `ProfileUuids`, `Released`); a fixed standard error for anything else (`UnknownObject`,
  `UnknownInterface`, `UnknownMethod`, `UnknownProperty`, `PropertyReadOnly` for every `Set`);
  `AccessDenied` for every call from a sender other than the current owner of `org.bluez`. No
  address, key or identity is exported: the UUID is public (the phone advertises it).
- `Registrar`: `RegisterApplication` again every 15 s (`org.bluez.Error.AlreadyExists` = still
  registered; success = BlueZ had lost it: a `bluetooth.service` restart or a replugged adapter);
  after a failure 1, 2, 4, 8, 16, 32 s, then one attempt per 60 s; four fixed log lines
  ("Proximity link: ..."), once per change.

Adapter rules: the serving task starts before the first registration, never answers a signal, a
return or a call flagged "no reply expected", parses arguments only for BlueZ and only from bodies
of at most 1,024 bytes, and sends each reply under 500 ms; at shutdown one bounded
`UnregisterApplication`, then the connection closes (BlueZ also drops the application then).
Under the stock bus policies only root processes can call the objects, and BlueZ's own `Release`
is refused by the bus (the daemon does not rely on it).

Residuals: unregistering does not clear BlueZ's auto-connect flag (`device_remove_profile` leaves
it), so after `tap_unlock = false`, a daemon stop or an uninstall the kernel keeps reconnecting the
phone over LE until `bluetooth.service` restarts or the phone is unpaired (LE only, no classic
profile); a manual Disconnect in a desktop panel turns auto-connect off until BlueZ or the daemon
restarts; after a replugged adapter, re-registration can take up to 60 s (the backoff).
