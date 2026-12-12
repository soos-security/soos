# Architect Spec — Android Proximity Service (GitHub #682, phone side)

- **Branch**: `feat/android-proximity-service` (from `main` at `bc7ba45d`)
- **Owner decision** (#682, 2026-12-12): the app may add exactly `BLUETOOTH_ADVERTISE`,
  `BLUETOOTH_CONNECT`, `FOREGROUND_SERVICE` and `FOREGROUND_SERVICE_CONNECTED_DEVICE`, with a
  persistent "soos active" notification. No other permission.
- **Contract**: `Docs/PROXIMITY_PAIRING.md` "The phone contract" (source of truth);
  `crates/proximity/src/gatt.rs` (UUIDs).
- **Related ADRs**: 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR
  Install" (#735); 2026-12-12 "Proximity Pairing, Calibration and the Phone Contract".

## 1. Scope

The phone side of the pairing: a foreground service that advertises the soos proximity service and
serves the Keystore public key over GATT, started and stopped only by the owner. Out of scope: the
challenge signing of #684 (the key is created with purpose `SIGN` so it can sign later), the GUI
proximity state, key deletion from the app (clearing the app's storage or reinstalling deletes the
Keystore key; a new key needs a new pairing).

## 2. Permissions and notification question

- Manifest permissions become exactly eight: the four of #735 (`ACCESS_NETWORK_STATE`, `INTERNET`,
  `POST_NOTIFICATIONS`, `RECEIVE_BOOT_COMPLETED`) plus the four approved ones. The APK allowlist of
  `scripts/android_build.sh` gains the same four.
- **`POST_NOTIFICATIONS` on Android 13+**: a notification of the app only shows in the drawer once
  the user grants it, foreground-service notifications included. It is **already declared and
  approved** (#735, heartbeat), so no new permission is needed: the app asks for it at run time
  together with the Bluetooth permissions. It is optional: a foreground service runs without it
  (Android then lists it only in the Task Manager of the quick settings), and the app still stops
  the service from its own screen.
- **Android 12 or later only** (API 31+): on API 29–30 advertising and GATT need the legacy
  `BLUETOOTH` / `BLUETOOTH_ADMIN` permissions, which are not approved; the screen says the feature
  needs Android 12, and nothing starts.

## 3. Kotlin types (package `org.soos.remote`)

`Proximity.kt` (pure, no Android framework call; JVM-tested):

- `object ProximityContract`: `SERVICE_UUID`, `KEY_CHARACTERISTIC_UUID` (lowercase strings equal
  to `gatt.rs`), `SERVICE` / `KEY_CHARACTERISTIC` (`java.util.UUID`), `KEY_ALIAS =
  "soos-proximity-v1"`, `readSlice(value, offset): ByteArray?` (the GATT long-read slice, `null`
  for an offset outside `0..value.size`).
- `object Sec1`: `POINT_LENGTH = 65`, `uncompressedPoint(spki: ByteArray): ByteArray` — exactly the
  26-byte X.509 SubjectPublicKeyInfo prefix of a named-curve P-256 key followed by `0x04 ‖ X ‖ Y`;
  anything else throws `IllegalArgumentException` (no ASN.1 parser, no lenient path).
- `object ProximityPermissions`: `MIN_SDK = 31`; `required(sdk)` = `BLUETOOTH_ADVERTISE`,
  `BLUETOOTH_CONNECT` (`null` below 31: unsupported); `optional(sdk)` = `POST_NOTIFICATIONS` from 33.
- `ProximityState { STOPPED, STARTING, RUNNING }`, `ProximityEvent { USER_START, USER_STOP,
  ADVERTISING_STARTED, START_FAILED, BLUETOOTH_OFF }`, `ProximityAction { NONE, START, STOP }`.
- `class ProximityMachine`: `state`, `stoppedBy: ProximityEvent?`, `on(event): ProximityAction`:
  - `STOPPED` + `USER_START` → `STARTING`, `START` (and `stoppedBy = null`);
  - `STARTING` + `ADVERTISING_STARTED` → `RUNNING`;
  - `STARTING`/`RUNNING` + `USER_STOP` | `START_FAILED` | `BLUETOOTH_OFF` → `STOPPED`, `STOP`,
    `stoppedBy = event`;
  - every other pair → `NONE`, state unchanged (a second start, a late advertising callback after
    a stop, a stop while stopped).

`ProximityService.kt` (`Service`, `foregroundServiceType="connectedDevice"`, not exported): on
`ACTION_START` it always calls `startForeground` first (type `connectedDevice`), then the machine;
on `START` it reads or creates the Keystore key, opens the GATT server with the single primary
service and characteristic (`PROPERTY_READ`, `PERMISSION_READ_ENCRYPTED_MITM`), starts advertising
after `onServiceAdded` succeeds (connectable, balanced, medium power, service UUID only, no device
name, no TX power, no manufacturer data, no timeout), and listens for Bluetooth turning off. Any
other intent stops it. `START_NOT_STICKY`; no boot start. Reads of the key characteristic answer
the slice at the offset; any other read `GATT_READ_NOT_PERMITTED`; any write
`GATT_REQUEST_NOT_SUPPORTED`. Nothing is logged. The notification "soos active" is ongoing, opens
`ProximityActivity`, and has a "Stop" action (immutable `PendingIntent`s).

`ProximityActivity.kt` (not exported): one button that turns the service on (after the run-time
permission request) or off, and a status line. Reached from the launcher's static app shortcut
"Proximity token" (`res/xml/shortcuts.xml`, meta-data of `Launcher`) and from the notification.
No new exported component and no second launcher entry.

`ProximityKey` (in `ProximityService.kt`): `KeyPairGenerator` `EC` in `AndroidKeyStore`, alias
`soos-proximity-v1`, `PURPOSE_SIGN`, `DIGEST_SHA256`, `secp256r1`, `setIsStrongBoxBacked(true)` with
a retry without StrongBox on `StrongBoxUnavailableException`; created once and reused; only
`certificate.publicKey.encoded` leaves the Keystore, through `Sec1.uncompressedPoint`.

## 4. Invariants (new module `android_proximity_contract`, matrix PXA1–PXA6)

- PXA1 the Kotlin UUID constants equal `gatt.rs`; the JVM test pins the same strings.
- PXA2 the manifest permissions are exactly the eight, equal to the APK allowlist of the build
  script minus the androidx signature permission; no `BLUETOOTH_SCAN`, location, legacy
  `BLUETOOTH` / `BLUETOOTH_ADMIN`.
- PXA3 the service shape (manifest and code): not exported, `connectedDevice`, no filter; started
  only from `ProximityActivity` and stopped from it or the notification; `START_NOT_STICKY`.
- PXA4 the GATT and advertising contract in the code (read-only characteristic, encrypted MITM,
  no device name, connectable, no bond API), the key rules (StrongBox, alias, no private key
  access).
- PXA5 no logging, no address, no key value written anywhere.
- PXA6 docs, ADR, matrix, walkthrough.

Contract changes to `android_twa_contract` (owner decision of #682): permissions 4 → 8; activities
gain the non-exported `ProximityActivity`; services gain the non-exported foreground
`ProximityService` (at most 2 → 3); the Kotlin sources are the four shell files (still under 400
lines) plus exactly the three proximity files (under their own 600-line budget). The exported count
(2 + delegation) and the single launcher entry are unchanged.

## 5. Audit constraints (Phase 3)

1. No logging API, no Bluetooth address and no key value in the proximity sources (PXA5).
2. The private key is never read: only `KeyStore.getCertificate(alias).publicKey.encoded`.
3. Every `PendingIntent` is immutable; the service and the switch are not exported; the shortcut
   adds no exported component.
4. `startForeground` answers every `startForegroundService` (also a second start), before any
   Bluetooth call; the switch checks the Bluetooth permissions before starting the service, so
   Android 14's `connectedDevice` precondition holds.
5. Every Bluetooth call is behind the permission check and inside a `RuntimeException` catch
   (revoked permission, adapter gone); any failure stops the service (fail closed: the PC reads
   the phone as gone).
6. GATT reads are bounded by the 65-byte value; an offset outside it is refused, never thrown.
7. Writes and descriptor requests are refused; no notify or indicate property exists.
8. The machine is synchronized; Bluetooth callbacks post to the main thread before touching it.
