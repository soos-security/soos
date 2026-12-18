# Walkthrough 437: Device-Bound Phone Authentication for `soos-remote` (Part 1)

GitHub #354 Part 1. Owner decisions on the issue: 2026-10-12 (synced and device-bound passkeys both
accepted by default; "Sign in with Proton" dropped), 2026-10-17 and 2026-10-21 (the Android device key
on hold), 2026-12-12 (a device-bound credential for unlock and the camera is **opt-in**; the APK would
use `BIOMETRIC_STRONG` only; Proton Pass documented only as a passkey provider) and the follow-up that a
FIDO2 security key (#817) is a valid device-bound credential. Branch `feat/remote-device-bound-auth`. ADR
2026-12-18 "Device-Bound Phone Authentication for `soos-remote`". Matrix rows DBA1–DBA9, DBA-S1–DBA-S3,
DBA-H1–DBA-H4.

## Context

A phone passkey kept by a password manager is synced to a cloud account (WebAuthn flag `BE = 1`). Whoever
takes over that account and passes its recovery can unlock the PC or watch the camera. A device-bound
credential (`BE = 0`), such as a FIDO2 security key, never leaves one authenticator. The owner wanted the
option to require one for the two most sensitive actions, without changing daily use.

## Change

- **`soos-web-crypto`**: `webauthn::assertion_backup_eligible(authenticator_data)` reads the BE flag of an
  assertion (`None` unless exactly 37 bytes; pure, never panics).
- **`soos-companion-credentials`**: new submodule `credentials::device_bound` (a submodule, so the crate
  root keeps exactly its four modules, SPL22): `DeviceBoundAction` (`unlock`, `camera`),
  `DeviceBoundPolicy` (strict parser returning the index of the first unknown or repeated entry),
  `is_device_bound(stored_be, assertion_be)` (both must be `false`; an unreadable flag is never
  device-bound) and `CredentialKind` (`passkey-synced`, `passkey-device-bound`). Pure, no I/O, no logging.
- **`soos-remote`** (`src/` 19,028 → 19,100 lines, `wc -l`):
  - `config.rs`: optional key `device_bound_actions`, carried in `LoadedConfig::device_bound` (outside
    `RemoteConfig`, like `locate`, so no struct literal of the test suites changes); an invalid entry is
    `ConfigError::InvalidDeviceBoundAction { index }` (exit 78).
  - `auth.rs`: `Verified::device_bound` and `Verified::refused_by(policy, action)`.
  - `server.rs`: `ServerState::with_device_bound`; `unlock_route` and `camera_start` refuse a verified
    assertion that the policy covers and that is not device-bound with `403 device_bound_required`,
    record a failure on the unlock limiter key under the same lock as the assertion check, write the
    existing refusal audit line and a fixed debug message, and store the valid assertion's sign counter
    like the success path (candid review). logind and the camera slot are never reached.
  - `main.rs`: the service applies the policy; `passkeys list` prints `kind=...` per credential.
  - `assets/app.js`: the refusal text for unlock and the camera view.
- The store format is unchanged: BE and BS have been stored since ADR 2026-10-06, and `verify_assertion`
  already refuses an assertion whose BE differs from the stored value.

## Not done (out of scope or not decided)

- `allow_funnel_unlock` (tailnet-only unlock): owner question 6 is unanswered, so it is not implemented.
- Part 2 (APK device key, `soos-device-assertion-v1`) and Part 3 (Android Key Attestation): the Android
  app is a Trusted Web Activity shell since #735, so Part 2 needs a new owner decision.

## Tests

- `soos-web-crypto` `webauthn_tests::test_dba_assertion_backup_eligible_reads_the_be_flag`.
- `soos-remote` `tests/it/device_bound_tests.rs` (DBA1–DBA7 and DBA9: configuration, the pure parser, unlock and
  camera start on the tailnet and over Funnel, the limiter, fail-closed without a device-bound credential,
  sign-in, status, passkey list and lock still accepting the synced passkey) and
  `phone_command_tests::test_dba8_passkeys_list_shows_each_credential_kind`.
- `soos-invariants` `remote_device_bound_contract` (DBA-S1 logging, DBA-S2 wiring, DBA-S3 docs).
- Test setup only: the server harness `Options` and the camera harness gained `device_bound` (applied with
  `ServerState::with_device_bound`); no existing assertion changed.

```sh
cargo test --locked -p soos-web-crypto --all-features --test webauthn_tests
cargo test --locked -p soos-remote --all-features --test it -- device_bound_tests test_dba8
cargo test --locked -p soos-invariants --all-features --lib remote_device_bound
```

## Owner checks

DBA-H1 (security key over NFC and USB-C on Android and iPhone) and DBA-H2 (a synced passkey refused for
unlock and the camera, accepted for sign-in) after setting `device_bound_actions = ["unlock", "camera"]`.
Enroll two device-bound credentials first: they cannot be recovered.
