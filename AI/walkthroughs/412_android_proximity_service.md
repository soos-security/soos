# Walkthrough 412 — Android proximity token service

- **Date**: 2026-12-12
- **Issue**: GitHub #682 (epic #681), the phone side — **Branch**: `feat/android-proximity-service`
- **Owner decision** (#682, 2026-12-12): the app may add exactly `BLUETOOTH_ADVERTISE`,
  `BLUETOOTH_CONNECT`, `FOREGROUND_SERVICE` and `FOREGROUND_SERVICE_CONNECTED_DEVICE`, with a
  persistent "soos active" notification.
- **ADR**: 2026-12-12 "Android Proximity Token Service" (amends ADR 2026-12-11 "Android App as a
  Trusted Web Activity Shell With a One-QR Install")
- **Spec**: `AI/architect_spec_android_proximity_service.md`
- **Matrix criteria**: PXA1–PXA6 (new); ATW2 (widened by the owner decision)
- **Number**: 401–411 were claimed by parallel branches, so this walkthrough is 412.

## 1. Context

Walkthrough 409 built `soos-admin proximity pair` and fixed the phone contract in
`Docs/PROXIMITY_PAIRING.md`, but the Android app had no Bluetooth code: `pair` found no phone.
This change builds the phone side in the existing app.

## 2. Change

- `android/app/src/main/java/org/soos/remote/`:
  - `Proximity.kt` (pure): `ProximityContract` (the two UUIDs of `gatt.rs`, the key alias, the
    long-read slice), `Sec1.uncompressedPoint` (strict fixed-prefix X.509 → 65-byte point),
    `ProximityPermissions` (Android 12+, Bluetooth pair required, notifications optional on 13+),
    `ProximityMachine` (STOPPED → STARTING → RUNNING; any stop event stops; only the user starts).
  - `ProximityService.kt`: the `connectedDevice` foreground service. `startForeground` first,
    then the Keystore key (`soos-proximity-v1`, P-256, `PURPOSE_SIGN`, StrongBox with a TEE
    retry), the GATT server (one primary service, one read-only characteristic,
    `PERMISSION_READ_ENCRYPTED_MITM`), and, once the service is added, connectable advertising of
    the service UUID with no name. `START_NOT_STICKY`; a Bluetooth-off broadcast stops it. The
    ongoing "soos active" notification opens the switch and has a Stop action.
  - `ProximityActivity.kt`: the owner's switch, unexported, reached by the launcher's static
    shortcut "Proximity token" (`res/xml/shortcuts.xml`) and by the notification; it requests
    "Nearby devices" and notifications at run time and starts or stops the service.
- `AndroidManifest.xml`: the four permissions, the activity, the service, the shortcut meta-data.
- `scripts/android_build.sh`: the APK allowlist gains the four permissions.
- Tests: `android/app/src/test/.../ProximityTest.kt` (JVM) and
  `tests/invariants/src/android_proximity_contract.rs` (PXA1–PXA6).
- Docs: `Docs/PROXIMITY_PAIRING.md` (the phone side is built; Android 12+; the notification),
  `Docs/REMOTE_COMPANION.md` §2o (the proximity token), the ADR, the matrix.

## 3. The notification question

Android 13+ shows an app's notifications, the foreground-service one included, only after the
user grants `POST_NOTIFICATIONS`. The app already declares it (approved with the heartbeat in
#735), so no new permission was needed: the switch asks for it with the Bluetooth permissions,
and the service still runs if it is refused (Android then lists it only among the active apps
of the quick settings; the switch still stops it).

## 4. Tests

| Row | Where | What |
|---|---|---|
| PXA1 | `android_proximity_contract.rs`, `ProximityTest` | Kotlin UUIDs equal `gatt.rs` |
| PXA2 | `android_proximity_contract.rs`, `android_twa_contract.rs` | manifest permissions == APK allowlist == the eight |
| PXA3 | `android_proximity_contract.rs`, `ProximityTest` | owner-only start, notification, shortcut; state machine |
| PXA4 | `android_proximity_contract.rs`, `ProximityTest` | GATT, advertising, key rules; SEC1 conversion |
| PXA5 | `android_proximity_contract.rs` | nothing logged or shown |
| PXA6 | `android_proximity_contract.rs` | docs, ADR, matrix, walkthrough |

Contract changes in `android_twa_contract` (owner decision of #682; old → new):

- `PERMISSIONS`: 4 → 8 entries (the four approved ones added); the test is renamed
  `test_atw2_manifest_permissions_are_exactly_four` → `..._exactly_eight`. Still an exact set.
- Activities: `{Launcher, LinkActivity}` → `{Launcher, LinkActivity, ProximityActivity}`, the new
  one asserted unexported and without a filter.
- Services: the non-job service must be the delegation service → it may also be `ProximityService`,
  asserted unexported, `connectedDevice`, without a filter, exactly once; `services.len() <= 2` →
  `<= 3`. Exactly one job service, unchanged.
- Kotlin sources: "1 to 4 sources, all in `KOTLIN_FILES`, under 400 lines" → "1 to 4 shell sources
  under 400 lines, plus exactly the three proximity sources under 600 lines".
- Unchanged: the exported-component count (2 + delegation), the single launcher entry, the
  forbidden tokens in every source, the immutable `PendingIntent` rule.

## 5. Not verifiable here

- No Android SDK or JDK on the development host: the Kotlin build, lint and the JVM tests run in
  the `Android (release build)` CI job only.
- A real bond: `sudo soos-admin proximity pair` against a phone running the token (numeric
  comparison on both screens, the encrypted GATT read of the key), on Android 12, 13 and 14+.
- The StrongBox path and its TEE fallback; the launcher shortcut on real launchers; the service
  stopping when Bluetooth turns off.
