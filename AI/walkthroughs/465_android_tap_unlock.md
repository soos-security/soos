# Walkthrough 465 — Tap unlock: the Android app side

- **Date**: 2026-12-20
- **Issue**: GitHub #684 (phone side; the PC side merged in #887 and #892) — **Branch**: `feat/android-tap-unlock`
- **Spec**: `AI/architect_spec_android_tap_unlock.md` — **Doc**: `Docs/PROXIMITY_TAP_UNLOCK.md` §3 "The app"
- **ADR**: 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone", amendment (13) of 2026-12-20
- **Matrix criteria**: PTA1–PTA10 (new)

## 1. Problem

The PC writes a 71-byte `SOOSPX` challenge to the paired phone every 2 s while the owner's session is locked and the
phone is `Near`, and reads a 207-byte `SOOSPR` answer. The phone side did not exist: the Android app (TWA shell plus
the proximity token of #682) served only the public key, refused every write, and its Keystore key had no
authentication rule, so it could have signed silently.

## 2. Owner rulings (2026-12-20)

Tap "Unlock", then `BiometricPrompt` (strong biometric or device credential); exactly one new permission,
`USE_BIOMETRIC`; a new key `soos-proximity-v2` with an authentication for every use, re-pairing once accepted; the
relay residual accepted for the opt-in feature (off by default on the PC); Wear OS and the activity notice out of
scope.

## 3. Design

- **Pure core** (`ProximityTap.kt`, JVM-tested): `TapChallenge.parse` (the rules of
  `ProximityChallenge::decode`), `TapAnswer.encode`, `DerSignature.toRaw` (strict DER), `TapLabel` ("Unlock <PC
  name>?" from the paired origin's host), and `TapExchange`, the machine behind the two characteristics: live
  challenge for `expires - issued` from the phone's receipt on its monotonic clock, replacement by a newer one,
  prepared writes per central, an answer stored only while its challenge lives and handed out by one read.
- **Service** (`ProximityService.kt`): the challenge (`PROPERTY_WRITE`, `PERMISSION_WRITE_ENCRYPTED_MITM`) and
  response (`PROPERTY_READ`, `PERMISSION_READ_ENCRYPTED_MITM`) characteristics join the soos service; reads, writes
  and execute-writes route through `ProximityService.tap`; each accepted challenge shows the notification, which is
  cancelled when it expires. The key is now `soos-proximity-v2` with
  `setUserAuthenticationParameters(0, AUTH_BIOMETRIC_STRONG | AUTH_DEVICE_CREDENTIAL)`; the v1 key is deleted.
- **Confirmation** (`ProximityTapActivity.kt`): the notification's only action opens the unexported activity, which
  shows the framework `BiometricPrompt` with the key's `Signature` as crypto object; `onAuthenticationSucceeded`
  signs the challenge live at that moment from the same central and stores the answer. The notification is silent
  (low importance) and private on the lock screen, so it never trains a reflex tap.

## 4. Tests

- `ProximityTapTest` (JVM, 17 tests): constants, parser (every malformed form), DER conversion, answer encoding, a
  shared vector verified with JVM crypto, fresh-key round trips, the lifetime / replacement / prepared-write /
  one-read / expiry machine. Run locally with Gradle's embedded Kotlin compiler and JUnit 4 (26 tests with
  `ProximityTest`, all green); the `Android` CI job runs them with lint and the release APK checks.
- `crates/daemon/tests/it/proximity_tap_phone_vector_tests.rs`: the app's answer decodes as `TapResponse` and
  verifies with the PC's `P256Verifier`; tampering fails.
- `tests/invariants/src/android_tap_unlock_contract.rs` (PTA1, PTA5–PTA10): constants against the Rust sources, the
  byte-equal vector, key policy, GATT routing, signing only from `onAuthenticationSucceeded`, notification, docs.
- Migrations of existing pins: the permission pins of `android_twa_contract` gain exactly `USE_BIOMETRIC`
  (authorized by the owner). The Kotlin file set and line cap, the activity set (`android_twa_contract`) and PXA4
  (`android_proximity_contract`) need the owner's authorization before this branch can merge.

## 5. What the owner does

Rebuild and sign the APK (the CI release job with the #735 signing key, or `scripts/android_build.sh release` and the
manual signing of `Docs/RELEASING.md` §2.7), install it, turn the proximity token on (the phone needs a screen lock),
then pair again once: `sudo soos-admin proximity unpair`, `sudo soos-admin proximity pair`. Tap unlock itself stays
off until `[proximity] tap_unlock = true` and `tap_unlock_user` are set.

## 6. Still open

Hardware validation (BlueZ calls against a real phone; the prompt, `BiometricPrompt` and StrongBox on Android 12, 13
and 14+), the activity notice to the other paired devices, a rate limit shared with the remote unlock, Wear OS.
