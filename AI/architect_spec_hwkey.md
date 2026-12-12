# Architect Spec — Physical Security Key Unlock (FIDO2), first slice

- **Issue**: GitHub #817 — **Branch**: `feat/fido2-key-unlock` — **Walkthrough**: 410
- **ADR**: 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal"
- **Matrix**: HWK1–HWK17

## 1. Scope of this slice

The whole issue does not fit one safe change: the hardware transport, the PIN path through the
PAM module and the dispatcher wiring each touch a security boundary. This slice delivers the
parts every later slice builds on, with nothing wired into an authentication path:

1. `crates/hwkey` (`soos-hwkey`, pure, `#![forbid(unsafe_code)]`; dependencies `p256`, `sha2`,
   `subtle`).
2. `crates/hwkey-adapter` (`soos-hwkey-adapter`, `#![forbid(unsafe_code)]`, no FFI).
3. `soos-admin key list | revoke` (root only).
4. Invariants, docs, matrix, walkthrough.

## 2. Types (pure crate)

| Module | Items | Rules |
|---|---|---|
| `ids` | `KeyId` (16 random bytes, never all zero), `UserName`, `Label`, `CredentialId` (1..=255 bytes), `PublicKey` (65-byte SEC1 point on P-256), `IdError` | credential id and key redacted in `Debug` |
| `record` | `CredentialRecord` (`fido2` / `plain_stick`), `CredentialStore`, `KeyListing`, `KeyKind`, `KeyStatus`, `StoreError` | ≤ 32 records, ≤ 8 active per user, unique key id, (user, label) and credential id; revoke is permanent; canonical codec `soos-hwkey-store v1`, ≤ 32 KiB |
| `challenge` | `Nonce`, `Purpose` (`Unlock`, `Presence`), `ChallengeBook`, `IssuedChallenge`, `Challenge`, `ChallengeError` | single use, TTL 1..=30 000 ms, ≤ 4 in flight, `clientDataHash` binds purpose, user, nonce |
| `assertion` | `RP_ID = "pam://soos"`, `verify_unlock` → `UnlockProof`, `verify_presence` → `PresenceProof`, `AssertionError`, `commit_unlock` / `commit_presence` | authData exactly 37 bytes, rpIdHash, UP + UV for unlock, AT/ED clear, DER ≤ 72 bytes, ES256, counter strictly increasing when non-zero |
| `pad` | `PadSecret`, `StickPad`, `PadProof`, `PadError`, `encode_stick_pad` / `decode_stick_pad`; `verify_stick`, `confirm_stick_written` on the store | digest only on the PC, rotation at every use (two-phase), 16 retired digests, retired pad ⇒ `CloneDetected` and compromised |
| `mode` | `KeyMode`, `KeyPolicy`, `PolicyError`, `FaceOutcome`, `KeyFactor`, `Verdict`, `RefuseReason`, `decide`, `face_only_verdict` | off = face-only verdict; plain stick only in `key_and_face` and never alone; a proof for another user is absent |
| `removal` | `RemovalWatch`, `RemovalAction`, `REMOVAL_CONFIRM_POLLS = 2` | armed only by a proof and the opt-in; one `Lock` per removal; no unlock action |

`KeyFactor` can only be built from a proof (`UnlockProof::factor`, `PadProof::factor`) or as
`KeyFactor::absent()`, so a caller cannot claim a key it did not verify.

## 3. Adapter crate

- `authenticator`: `Authenticator::get_assertion(&AssertionRequest, deadline) -> Result<RawAssertion, AuthenticatorError>`; `PinUvAuthParam` (protocol 1: 16 bytes, 2: 32 bytes) is the only UV input — the PIN never enters the daemon; CTAP status bytes mapped to fixed errors.
- `mock` (feature `mock`, dev-dependencies only): `MockAuthenticator` — PIN retries (8, blocked at 0), touch script, counter, unplug, flag tampering, counter rewind.
- `ctaphid`: `encode_message`, `Reassembler`, `Frame`, `FrameError`; ≤ 7609-byte messages, sequence and channel checks, keepalive, device error.
- `hidraw`: `discover(class_dir)`, `is_fido_report_descriptor`, `still_present`; ≤ 256 entries, ≤ 4096-byte descriptors.
- `store_file`: `CredentialStoreFile::{load, update}`; `0700` / `0600`, `O_NOFOLLOW`, owner and mode checks, atomic write, `flock` within 2 s.
- `random`: `key_id`, `nonce`, `pad_secret` from `getrandom`.

## 4. Security invariants touched

- PAM: no new dependency; `lexing_contract` refuses both crates in the resolved PAM graph.
- Daemon: not wired (HWK15); the `"LockSession"` literal count of `presence_unlock_contract` is unchanged.
- No logging anywhere in the new crates (HWK14); every sensitive type redacted in `Debug`.

## 5. Acceptance mapping (issue → tests)

| Issue acceptance | Tests |
|---|---|
| each mode | HWK6 `test_hwk6_*_mode`, HWK8 `test_hwk8_pin_and_touch_unlock_in_every_mode` |
| lock on removal (once) | HWK7, HWK8 `test_hwk8_silent_presence_arms_and_removal_locks_once` |
| wrong PIN or no touch refused | HWK4 `test_hwk4_no_touch_or_no_pin_is_refused`, HWK8 `test_hwk8_wrong_pin_*`, `test_hwk8_no_pin_or_no_touch_is_refused` |
| revoked key refused | HWK4, HWK8, HWK12 |
| replayed assertion refused | HWK3, HWK4 `test_hwk4_replayed_assertion_is_refused`, HWK8 |
| plain-stick clone detected after rotation | HWK5 |
| plain stick alone refused | HWK6 `test_hwk6_plain_stick_alone_is_always_refused` |
| off by default, byte-identical | HWK6 `test_hwk6_default_is_off_and_off_is_the_face_verdict`, HWK15 |
| hardware check (YubiKey, Pico 2) | HWK17, pending (needs the transport of PR 2) |
