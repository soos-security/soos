# BlueZ Pairing Crate (`soos-bluez-pairing`)

`crates/bluez-pairing` is the BlueZ bonding client of `soos-admin proximity pair | unpair`
(GitHub #682, epic #681; ADR 2026-12-12 "Proximity Pairing, Calibration and the Phone Contract").
Usage and the phone contract: `Docs/PROXIMITY_PAIRING.md`.

## Rules

- `#![forbid(unsafe_code)]`, workspace lints, listed in `test_business_crates_forbid_unsafe_code`.
- Only `soos-admin-cli` depends on it. It does not depend on `soos-proximity`: it moves strings
  and bytes, and the caller validates the address, the key and the RSSI samples.
- `zbus` and `tokio` from the workspace, no feature override (`zbus` allow-list of
  `presence_unlock_contract`); `futures-core` (already locked through `zbus`) for the agent's
  message stream.
- Nothing logs, prints or touches a file. `DeviceHandle` (its object path names the address),
  `DeviceAddress` and `ConfirmationCode` are redacted in `Debug` and have no `Display`;
  `PairingError` carries no payload.

## API

| Item | Role |
|---|---|
| `PairingBluez` | Synchronous seam: `ensure_adapter`, `find_phone(service_uuid, scan_for)`, `bond(device, confirm, timeout) -> BondMethod`, `identity_address(device)`, `read_characteristic(device, service, characteristic, timeout)`, `sample_rssi(device, duration, max)`, `device_for_address(address)`, `remove_bond(device)`. Mocked in `crates/admin-cli/tests/it/proximity_pair_tests.rs`. |
| `ZbusPairingBluez` | Production client: a current-thread Tokio runtime it owns; one connection per step to the pinned `SYSTEM_BUS_ADDRESS` (never the environment), first adapter `hci0`. |
| `BondMethod` | `NumericComparison` (a code was confirmed) or `WithoutConfirmation` (Just Works; the caller refuses it). |
| `DeviceHandle::from_object_path` | A device object of `hci0` as BlueZ names it; a handle is only ever taken from BlueZ (a scan or `device_for_address`), never built from an identity address: BlueZ names the object after the address the phone was first seen with (a resolvable private address) and keeps that path after bonding. |
| `PairingBluez::device_for_address` | The device object whose `Address` / `AddressType` is the paired identity address, through one bounded `GetManagedObjects` (`unpair`); a single bonded match wins, several otherwise are `Malformed`; none is `Ok(None)`, which `unpair` reports as `DeviceNotFound`. |
| `is_identity_match` | Equal address text and a stable address type (public, or static random). |
| `PairingError` | `BusUnavailable`, `Timeout`, `AdapterMissing`, `AdapterOff`, `NoPhoneFound`, `SeveralPhones`, `AlreadyBonded`, `Rejected`, `Agent`, `BondFailed`, `BondAuthenticationFailed`, `BondConnectionFailed`, `BondNotReady`, `BondInProgress`, `ServiceMissing`, `CharacteristicMissing`, `Malformed`, `Call`, `DeviceNotFound`. No payload. |
| `bond_error` | The class of a failed `Pair` from its exact BlueZ error name (GitHub #913): `AuthenticationRejected`, `AuthenticationCanceled`, `Canceled` → `Rejected`; `AlreadyExists` → `AlreadyBonded`; `AuthenticationTimeout` → `Timeout`; `AuthenticationFailed` → `BondAuthenticationFailed`; `ConnectionAttemptFailed` → `BondConnectionFailed`; `NotReady` → `BondNotReady`; `InProgress` → `BondInProgress`; any other name → `BondFailed` (text `bonding failed`, unchanged). The owner's refusal of the code is decided first. |
| `PairingError::advice` | One fixed sentence per bond class saying what the owner can try (each names `sudo soos-admin proximity pair`); `None` for every other error. `soos-admin proximity pair` prints it as a `[HINT]` line under the error. No address, path or bus message ever enters a text or an advice. Tests: `crates/bluez-pairing/tests/bond_error_tests.rs` (THF1). |

## Bounds

| Call | Bound |
|---|---|
| Every ordinary BlueZ call (properties, filters, discovery, `GetManagedObjects`, `RemoveDevice`, agent registration, replies) | `CALL_TIMEOUT_MS` (2 s), as a `tokio::time::timeout` and the zbus `method_timeout` |
| Scan (`find_phone`) | the caller's `scan_for`, clamped to `MAX_STEP_TIMEOUT_MS` (60 s); a found phone keeps the scan running 5 s so a second one is noticed |
| `Pair` | the caller's bond timeout, clamped to `MAX_BOND_TIMEOUT_MS` (120 s); `CancelPairing` on expiry |
| `Connect`, service resolution, `ReadValue` | the caller's read timeout, clamped to 60 s; a value over `MAX_CHARACTERISTIC_LEN` (512) is `Malformed` |
| RSSI sampling | the caller's duration, clamped to 60 s; at most 256 samples (the admin asks for 64) |
| Each step as a whole | the step bound plus a few call bounds (`ZbusPairingBluez::run`) |

The confirmation callback runs on the client's thread and must bound its own wait (the admin CLI
waits at most 45 s for the answer on the terminal, under BlueZ's 60 s agent-request limit).

## The pairing agent

The bond registers a one-shot `org.bluez.Agent1` at `/org/soos/proximity/pairing_agent` with the
capability `DisplayYesNo` (LE Secure Connections numeric comparison) and serves it **by hand** on
the bond's own connection: the workspace `zbus` has no object server, and none is needed. Before
`Pair` the client asks the bus for the current owner of `org.bluez`; a call to the agent from any
other sender, on another interface, or naming another device is answered
`org.bluez.Error.Rejected`. Only `RequestConfirmation` (the code goes to the caller's callback),
`Release` and `Cancel` are honoured; `RequestPinCode`, `RequestPasskey`, `DisplayPasskey`,
`DisplayPinCode`, `RequestAuthorization` (Just Works) and `AuthorizeService` are rejected. The agent
is unregistered when the bond ends (and BlueZ drops it when the connection closes).

A bond that completes without `RequestConfirmation` is reported `WithoutConfirmation`; the admin
CLI removes it and refuses the pairing.
