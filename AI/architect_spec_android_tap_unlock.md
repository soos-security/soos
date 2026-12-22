# Architect Spec — Android Tap Unlock (GitHub #684, phone side)

- **Branch**: `feat/android-tap-unlock` (from `main` at `c1b6e98f`)
- **Contract (source of truth)**: `Docs/PROXIMITY_TAP_UNLOCK.md` section 3; `crates/proximity/src`
  (`gatt.rs` UUIDs, `challenge.rs` 71-byte `SOOSPX` format and `SIGNING_DOMAIN`, `tap.rs`
  207-byte `TapResponse`).
- **ADRs**: 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone" (amendment
  of 2026-12-20, item 13); 2026-12-12 "Android Proximity Token Service"; 2026-12-12 "Proximity
  Pairing, Calibration and the Phone Contract".
- **Owner rulings (2026-12-20, binding)**: tap "Unlock" then `BiometricPrompt` (strong biometric
  or device credential); exactly one new permission, `USE_BIOMETRIC`; a new Keystore key with an
  authentication for every use, alias `soos-proximity-v2`, re-pairing once accepted; the relay
  residual accepted for the opt-in feature (off by default on the PC); Wear OS and the activity
  notice out of scope.

## 1. Scope

The Android app serves the two tap characteristics on its proximity service, shows "Unlock <PC
name>?" while a challenge is live, and signs only after the tap and a successful authentication.
No PC change. No new dependency (framework `android.hardware.biometrics.BiometricPrompt`, API 28+;
the token already requires API 31).

## 2. Files

| File | Kind | Content |
|---|---|---|
| `ProximityTap.kt` | pure, JVM-tested | `TapContract`, `TapChallenge.parse`, `TapAnswer.encode`, `DerSignature.toRaw`, `TapLabel`, `TapLive`, `TapWrite`, `TapExchange` |
| `ProximityTapActivity.kt` | Android | `ProximityTapActivity` (prompt and signing), private `TapKey` (signer, public point), `TapNotice` (notification) |
| `ProximityService.kt` | Android, changed | two characteristics, read/write/execute routing, `tap` exchange, notification scheduling, v2 key with per-use authentication, v1 key deletion |
| `AndroidManifest.xml` | changed | `USE_BIOMETRIC`; unexported `ProximityTapActivity` without a filter |
| `scripts/android_build.sh` | changed | `USE_BIOMETRIC` in the APK allowlist |

## 3. Types (package `org.soos.remote`)

- `TapContract`: `CHALLENGE_UUID`, `RESPONSE_UUID` (equal to `gatt.rs`), `SIGNING_KEY_ALIAS =
  "soos-proximity-v2"`, `CHALLENGE_LEN = 71`, `RESPONSE_LEN = 207`, `SIGNATURE_LEN = 64`,
  `MAX_LIFETIME_MS = 5_000L`, magics, `VERSION = 1`, `SIGNING_DOMAIN`, `message(challenge)`.
- `TapChallenge.parse(bytes): TapChallenge?`: exactly 71 bytes, `SOOSPX`, version 1, nonce not
  all-zero, `expires > issued` unsigned and `expires - issued` in `1..5000`; keeps a copy;
  `lifetimeMs`.
- `TapAnswer.encode(challenge, point, raw)`: `SOOSPR ‖ 1 ‖ challenge ‖ point(65, 0x04) ‖ raw(64)`;
  wrong inputs throw `IllegalArgumentException`.
- `DerSignature.toRaw(der)`: one SEQUENCE (short-form length equal to the rest) of two positive,
  minimally encoded, non-zero INTEGERs of at most 32 magnitude bytes, nothing after; left-padded
  to 32 bytes each.
- `TapLabel.pcName(origin)`: first label of the origin's host if it is a valid DNS label, else
  `"your PC"`; `title(origin) = "Unlock <name>?"`.
- `TapExchange` (synchronized, clock = monotonic ms, source = the central, compared with `equals`):
  - `write(source, offset, value, prepared, now)`: prepared → per-central buffer, offset equal to
    the buffered length, total at most 71 bytes, else `REFUSED` and the buffer dropped; plain →
    offset 0 and a parsed challenge become the live one (`expiresAt = now + lifetime`, new serial),
    else `REFUSED` with nothing changed.
  - `execute(source, execute, now)`: parses the buffer of that central as a plain write; cancel or
    no buffer → `REFUSED`.
  - `live(now)`: the live challenge, forgotten once `now >= expiresAt`.
  - `answer(live, point, raw, now)`: stores the encoded answer with the challenge's expiry if
    `now < expiresAt` and the serial belongs to this exchange.
  - `read(source, offset, now)`: offset 0 takes the stored answer (if still alive) into a
    per-read copy for that central and returns it, or returns empty; offset > 0 slices that copy
    for the same central while alive, else `null` (invalid offset).
  - `clear()`.

## 4. Android behaviour

- GATT: challenge `PROPERTY_WRITE` + `PERMISSION_WRITE_ENCRYPTED_MITM`; response `PROPERTY_READ` +
  `PERMISSION_READ_ENCRYPTED_MITM`. Writes without response are ignored; writes to anything but
  the challenge → `GATT_REQUEST_NOT_SUPPORTED`; `REFUSED` → `GATT_FAILURE`; prepared parts echo the
  value and offset; execute → success on accept or cancel.
- Notification (`TapNotice`): channel `tap_unlock`, `IMPORTANCE_LOW` (silent), id 3,
  `VISIBILITY_PRIVATE`, `setOnlyAlertOnce`, `setTimeoutAfter(remaining)`, content and "Unlock"
  action = immutable `PendingIntent` to `ProximityTapActivity`; shown on each accepted challenge
  (main thread), cancelled on expiry (`postDelayed`), on success and on teardown.
- `ProximityTapActivity`: takes the live challenge's source; builds the signer (KeyStore
  `getKey` → `Signature.initSign`), `BiometricPrompt` with `BIOMETRIC_STRONG | DEVICE_CREDENTIAL`,
  `setConfirmationRequired(true)`, `CryptoObject(signer)`; `onAuthenticationSucceeded` signs the
  then-live challenge of the same source, converts DER → raw, stores the answer; any error or
  expiry signs nothing. Closes itself after 1.5 s.
- Key: alias v2, `setUserAuthenticationRequired(true)`,
  `setUserAuthenticationParameters(0, AUTH_BIOMETRIC_STRONG | AUTH_DEVICE_CREDENTIAL)`,
  `setInvalidatedByBiometricEnrollment(false)`, StrongBox then TEE; the v1 alias is deleted on
  each start. `@RequiresApi(S)`; the service calls it behind an SDK check.

## 5. Security invariants

1. Nothing is signed without the notification tap and `onAuthenticationSucceeded`; the Keystore
   enforces per-use authentication independently of the app code.
2. Only a well-formed `SOOSPX` challenge from a write with response over the MITM link is signed.
3. The lifetime is counted on the phone's monotonic clock from receipt, never from the PC clock.
4. One read per answer; an answer never outlives its challenge.
5. Nothing logged; no new exported component; one new permission.

## 6. Test plan

JVM `ProximityTapTest` (PTA1–PTA4), daemon `proximity_tap_phone_vector_tests` (PTA5), invariants
`android_tap_unlock_contract` (PTA1, PTA5–PTA10). Existing pins migrated: the permission pins of
`android_twa_contract` (authorized); the Kotlin file set and line cap, the activity set and PXA4
(pending owner authorization).
