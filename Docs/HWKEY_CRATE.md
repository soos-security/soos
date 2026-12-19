# `soos-hwkey` — physical security key logic

`crates/hwkey` (`soos-hwkey`) is the pure logic of the opt-in physical key of GitHub #817: plug
a FIDO2 security key in, enter its PIN and touch it to unlock; unplug it to lock. ADR
2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal" fixes the rules.

- `#![forbid(unsafe_code)]`; dependencies `p256`, `sha2` and `subtle` only (RustCrypto, already
  in the workspace).
- No I/O, no clock (callers pass monotonic milliseconds), no randomness (callers pass random
  bytes), no thread, no logging. Credential ids, public keys, nonces and pads are redacted in
  `Debug` and never logged.
- Consumers: `soos-hwkey-adapter` and `soos-admin-cli`. `soos-pam` never depends on it; the
  daemon is not wired yet.

## Modules

| Module | What it holds |
|---|---|
| `ids` | `KeyId` (16 random bytes, shown by `soos-admin key list`), `UserName`, `Label`, `CredentialId` (1..=255 bytes), `PublicKey` (uncompressed P-256 point on the curve). |
| `record` | `CredentialRecord` and `CredentialStore`: at most 32 records and 8 active keys per user; unique key id, label per user and credential id; `revoke` is permanent and the key stays listed; `purge_revoked` removes revoked records (`soos-admin key purge`); `can_enroll` checks the limits and the label before a key is touched; strict canonical text codec (`soos-hwkey-store v1`, at most 32 KiB). `KeyListing` shows no credential material. |
| `challenge` | `ChallengeBook`: single-use nonces, lifetime at most 30 s, at most 4 in flight; the `clientDataHash` binds the purpose (`Unlock` or `Presence`), the user and the nonce. |
| `assertion` | `verify_unlock` (touch UP and PIN UV required) and `verify_presence` (silent: only proves the key is plugged in, never unlocks): relying party `pam://soos`, `authenticatorData` of exactly 37 bytes, ES256 DER signature over `authenticatorData \|\| clientDataHash`, signature counter strictly increasing whenever either counter is non-zero (a key that always reports 0 gets no clone detection). `commit_unlock` records the counter and returns a `CommittedUnlock`, the only type with `factor()`. |
| `pad` | The plain stick rotating pad (see below). |
| `mode` | `KeyPolicy` (`KeyMode` `off` / `key_only` / `key_and_face` / `fallback`, the plain-stick opt-in, `lock_on_removal`) and `decide`. |
| `removal` | `RemovalWatch` and `DeviceState` (`Present`, `Absent`, `Unknown`): the lock on removal. |

## Mode decision (`decide`)

| Mode | Allows | Never |
|---|---|---|
| `off` (default) | a matched face, exactly as today (`face_only_verdict`) | any key changes the verdict |
| `key_only` | a verified FIDO2 key (touch and PIN); the face is not used | the plain stick |
| `key_and_face` | a matched face **and** a verified FIDO2 key or, with the opt-in, the plain stick | either factor alone |
| `fallback` | a matched face; a verified FIDO2 key only when the camera is unavailable | the key after a face mismatch; the plain stick |

`KeyMode::allows_presence_unlock` is `true` for `off` and `fallback` and `false` for `key_only`
and `key_and_face`: presence auto-unlock verifies the face only and cannot ask for the key, so the
daemon's presence worker never unlocks in those modes (review of PR #864, matrix HWK38–HWK40).
`KeyMode::allows_remote_unlock` follows the same rule for the companion's remote unlock (owner
decision of 2026-12-19, "key required" means required everywhere): the daemon answers the
companion's `RemoteUnlockPermit` request from it (matrix HWK41–HWK45). The check is cooperative: it covers the phone path through the companion, not the owner's account; code running as the owner (a compromised `soos-remote` included) can still call logind `UnlockSession` directly, as it always could.

A key factor can only be built from a verified proof whose counter is committed
(`CommittedUnlock::factor`, returned only by `CredentialStore::commit_unlock`), from
`CommittedStick::factor` (the plain stick, returned only by `CredentialStore::commit_stick`
once the next pad is confirmed on the stick; `PadProof` itself is no factor since #817 PR 4) or
as `KeyFactor::absent()`, and a proof of another user counts as absent.
Every refusal becomes `PAM_IGNORE` (the password prompt) once wired; nothing turns an error
into success.

## The plain stick and its clone warning

A plain USB stick has no secure element: `dd` copies it. The PC keeps only the digest of the
current pad; every use writes a fresh pad to the stick (the PC records the pending digest
first, then confirms) and retires the old digest into a history of 16. A clone is therefore
detected only **after a rotation**, the first time a retired pad is presented, whether by the
copy or by the genuine stick; the key is then marked compromised until it is enrolled again.
An unknown pad never compromises the key. Because a copy works until the next rotation, the
plain stick is accepted **only together with the face**: `KeyPolicy` refuses it outside
`key_and_face`, and `decide` never lets it stand alone.

Since #817 PR 4 (ADR 2026-12-18 "Physical Security Key Plain-Stick I/O"):

- A stick record is bound to the filesystem UUID of the stick (`VolumeId`,
  `[A-Za-z0-9][A-Za-z0-9-]{0,63}`, never a path): `CredentialRecord::plain_stick_on`. The UUID
  only locates the stick; a `dd` copy carries it too, so it proves nothing. The store line
  gains a `volume` field (`-` for the unbound records of `plain_stick`, which the daemon never
  looks for). Two active sticks never share a volume (`can_enroll_stick`, `enroll`).
- `CredentialStore::sticks(user)` lists the active, not compromised, bound sticks.
- `CredentialStore::commit_stick(&PadProof)` confirms the rotation and returns the
  `CommittedStick`, the only stick factor of `decide`: a stick is never accepted without a
  rotation confirmed on the stick, so a copy can never be used again and again unnoticed. It
  refuses a revoked or compromised stick.
- `PadProof` carries the digest of the pad its attempt asked to write; `commit_stick` refuses
  with `PadError::Superseded` when the pending rotation is another attempt's, so a stale proof
  never confirms someone else's rotation.
- **What the stick does not add**: a plugged plain stick needs no touch and no PIN. Against the
  owner's own processes (malware running `sudo` while the owner faces the camera),
  `key_and_face` with a stick is no stronger than face only, and on a FAT stick automounted
  with the owner's uid those processes can read and copy the pad. The stick only adds a
  possession factor against someone without access to the session or the stick; "a plugged
  key needs a touch" holds for FIDO2 keys only.
- `PadSecret` is wiped when dropped (`fill(0)` behind `std::hint::black_box`; the crate keeps its
  three dependencies).

## Lock on removal

`RemovalWatch` arms only when `lock_on_removal` is set and a verified `PresenceProof` or
`UnlockProof` of an active key is seen. `REMOVAL_CONFIRM_POLLS` (2) absent polls in a row fire
one `RemovalAction::Lock` and disarm; a shorter USB glitch never locks; `DeviceState::Unknown`
(sysfs unreadable) restarts the count and never locks; plugging the key back
in never re-arms by itself and never unlocks (the machine has no unlock action). Revoking the
armed key disarms it. The daemon locks through the dedicated `lock_session` of #814
(`[hwkey] lock_on_removal`, see `Docs/HWKEY_ADAPTER_CRATE.md`). `Challenge` is not `Clone`: a
challenge is consumed once.

## Test support

The only feature, `test-support` (off by default, enabled from `[dev-dependencies]` tables only,
guarded by HWK14), compiles `CredentialStore::confirm_stick_written`, which confirms a stick
rotation without its proof. A production build can confirm a rotation only through
`commit_stick(&PadProof)`, which checks the proof's own pending digest (#817 PR 5).

## Tests

`crates/hwkey/tests/it` (one binary): `ids_tests` (HWK1), `store_tests` (HWK2, with a property
test on the decoders), `challenge_tests` (HWK3), `assertion_tests` (HWK4), `pad_tests` (HWK5),
`mode_tests` (HWK6), `removal_tests` (HWK7), `stick_tests` (HWS1–HWS2: the bound stick, its
codec and the committed stick factor). A software P-256 key in `support.rs` signs
assertions exactly as an authenticator does.
