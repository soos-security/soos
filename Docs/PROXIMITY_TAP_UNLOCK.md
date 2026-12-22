# Proximity Tap Unlock (GitHub #684)

Unlock the locked PC with a tap on the paired phone. The PC side and the Android app side are
built (section 3, "The app"); hardware validation and the activity notice are open (section 6).
Decision record in `AI/DECISIONS.md`:
ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone". Proximity alone never unlocks: a grant needs three things at
once, the owner's explicit tap on the phone (intent), a signature of the paired phone's key over
a fresh challenge of this PC (possession), and the phone `Near` when the answer is checked
(proximity).

## 1. Turning it on

The feature is **off by default**. In `/etc/soos/daemon.toml`:

```toml
[proximity]
tap_unlock = true          # default false
tap_unlock_user = "alice"  # required: the one account whose session a tap may unlock
```

**Which session is unlocked.** Only the locked graphical session of the account named in
`tap_unlock_user`, and only when it is the one local `user` session on the seat. A tap never
unlocks the session of any other account, never chooses between several sessions (fast user
switching refuses), and never unlocks a login screen, `sudo`, `su` or polkit. Without
`tap_unlock_user` every tap is refused (`owner_unset`). The pairing record has no account field
(ADR, item (12)), so the owner is set here, in the root-owned configuration.

then restart `soos-daemon`. It also needs a paired phone (`sudo soos-admin proximity pair`,
`Docs/PROXIMITY_PAIRING.md`). With `tap_unlock = false` the daemon builds no tap driver: it never
writes a challenge to the phone, never reads an answer, and no tap unlock code path can run
(matrix PTU15). `tap_unlock = true` alone starts the proximity runner too (the `Near` state is
needed); the gate stays `off` unless set.

## 2. What the PC does

One task of `soos-daemon` steps every second:

1. **Context, without I/O.** Refused (and every open challenge forgotten) when the phone is not
   `Near` (`Away`, or `Uncertain`, which includes Bluetooth off), when **lost mode** is armed
   (#570), or when `[hwkey] mode` is `key_only` or `key_and_face` (the security key is required,
   as for the remote unlock of `soos-remote`, #876). No Bluetooth or logind call is made then.
2. **Session.** logind lists the seat sessions (bounded). The candidate is the one local seat
   session of class `user`; none or several (fast user switching, a remote session) is ambiguous
   and refused, as is a candidate that is not locked. A candidate whose logind user name is not
   `tap_unlock_user` (or whose UID is unknown) is refused (`not_owner`) before any Bluetooth call.
3. **Answer.** The PC reads the phone's response characteristic (bounded). An empty value means
   no tap. A value is checked by `soos_proximity::TapUnlock::verify`.
4. **Challenge.** Without an answer, the PC writes a fresh challenge every 2 s: a 32-byte nonce
   from the OS CSPRNG (`getrandom`, never all-zero), this PC's id (random per daemon start), the
   issue time and an expiry 5 s later on the PC clock. At most four challenges are open.
5. **Confirm.** After a grant and right before the unlock: the owner's account passes the account
   guard of presence unlock (`pam_faillock`, shadow expiry, locked password, disabled account;
   bounded, an undeterminable answer refuses: `account_refused`), and logind is read again: the
   same session id must still exist, be locked, and belong to the same user name and UID
   (`session_changed` otherwise).
6. **Unlock.** A grant leads to one logind `UnlockSession` on the candidate session through the
   daemon's existing logind client (the call presence unlock makes, and the call `soos-remote`
   makes for `POST /api/unlock`). Never `SetLockedHint`, never another session.

### Refusals (`TapRefusal`)

| Refusal | When |
|---|---|
| `feature_off` | `tap_unlock` is off (pure crate check; the daemon builds nothing then) |
| `lost_mode` | lost mode is armed |
| `key_required` | `[hwkey] mode` is `key_only` or `key_and_face` |
| `session_not_locked` | no single local `user` seat session, or it is not locked |
| `away` / `not_near` | the phone is `Away` / `Uncertain` at verification time |
| `rate_limited` | less than 2 s since the last verified attempt |
| `locked_out` | 5 suspicious refusals since the last grant: 5 minutes without tap unlock |
| `zero_nonce` | the CSPRNG gave an all-zero nonce (nothing issued) |
| `malformed` | not a 207-byte v1 answer, or an invalid echoed challenge or key |
| `wrong_pc_id` | the echoed challenge names another PC |
| `owner_unset` | `tap_unlock_user` is not set |
| `not_owner` | the candidate session belongs to another account |
| `account_refused` | the owner's account is refused by the account guard |
| `session_changed` | the session vanished, was unlocked or changed owner before the unlock |
| `unknown_challenge` | never issued here, or altered |
| `withdrawn` | a challenge this PC withdrew itself (context reset, eviction): an honest late answer, not counted |
| `replay` | the nonce was already answered once (64 nonces remembered) |
| `expired` | past the 5 s lifetime on the PC clock or on the monotonic clock |
| `unpaired_key` | the answer carries another public key than the paired one |
| `bad_signature` | the ECDSA P-256 signature does not verify against the paired key |
| `duplicate` | the same answer as the last one processed: ignored, never an attempt |

Suspicious refusals (malformed, wrong PC id, unknown, replay, unpaired key, bad signature) count
towards the lockout; an honest late tap (`expired`) and an answer to a challenge the PC withdrew
itself after a one-tick `Uncertain` or a logind failure (`withdrawn`, the 16 last are remembered)
do not, so a flickering signal never locks the owner out while forged answers still do. A known nonce is consumed by its
first attempt, whatever the outcome.

### Rate limit

The tap path keeps its own limiter in the daemon with the interval of the remote unlock of
`soos-remote` (`MIN_TAP_ATTEMPT_INTERVAL_MS` = `MIN_UNLOCK_INTERVAL_MS` = 2000 ms, pinned by
PTU21), plus the lockout above. The two limiters live in two processes: a combined budget across
the tap path and the remote unlock is an open point of the ADR.

### Characteristic path cache

BlueZ exposes each tap characteristic as an object under the device object
(`<device>/serviceXXXX/charYYYY`). The daemon resolves it with one bounded `GetManagedObjects` and
caches the path keyed by **(device object path, characteristic UUID)**; only the current device's
entries are kept. A cached path is never used unverified: on every hit, one bounded
`Properties.Get(org.bluez.GattCharacteristic1, UUID)` (500 ms, like every BlueZ call) must succeed,
the path must be a strict child of the current device object, and the reported UUID must equal the
requested one (ASCII case-insensitive). A re-pair, another paired device or a GATT database that
BlueZ re-enumerated on reconnect fails one of these checks: the entry is dropped and the path is
resolved again from `GetManagedObjects`. A transport failure or timeout drops the connection and
the whole cache. The extra read runs inside the driver's 2 s call bound, which still caps the step
(a step over it is a failed read, no unlock).

### Logs and audit

Every accepted tap leaves one `info` line naming an 8-hex-digit fingerprint of the paired phone's
random device id (`phone_id`); every refused answer one line naming the refusal. No nonce, key,
signature, Bluetooth address or session id is logged. The activity notice to the other paired
devices (like the Funnel unlock notice of `soos-remote`) is **not delivered yet**: it needs a
channel from the daemon to `soos-remote` (open point of the ADR).

## 3. The phone contract

The phone is the GATT server (the PC is the central, as for the proximity token of #682). The soos
proximity service `d9c06436-ec18-47d9-af3f-f640b35b969d` gains two characteristics, both on the
encrypted (bonded, MITM) link:

| Characteristic | UUID | Access | Value |
|---|---|---|---|
| Challenge | `56db3068-b0d3-4b45-96b9-1d28c70d815e` | write with response, encrypted MITM | one 71-byte challenge (`SOOSPX`, format of ADR 2026-12-12 "BLE Proximity Token Foundation" item (6)) |
| Response | `abb16876-2c5a-4de4-a08e-e292901e3b3e` | read, encrypted MITM | empty, or one 207-byte answer |

The answer (`soos_proximity::TapResponse`, 207 bytes):

| Offset | Length | Field |
|---|---|---|
| 0 | 6 | magic `SOOSPR` |
| 6 | 1 | version `1` |
| 7 | 71 | the challenge, byte for byte as the PC wrote it |
| 78 | 65 | the phone's public key (uncompressed SEC1 P-256, the key read at pairing) |
| 143 | 64 | raw ECDSA P-256 / SHA-256 signature (`r` then `s`, 32 bytes each) over `soos-proximity-challenge-v1\0` followed by the challenge |

The app must:

- show "Unlock <PC name>?" only while it holds a live challenge (it counts the lifetime from its
  own receipt time: `expires - issued`, at most 5 s); a new challenge replaces the old one;
- sign only after an explicit tap, with a Keystore key whose policy requires user presence or
  confirmation (StrongBox when present), so the PC can never obtain a signature silently;
- serve an answer for at most one read, then read empty;
- never sign a value that is not a well-formed `SOOSPX` challenge.

### The app (Android, GitHub #684 phone side)

The soos Android app (`android/`, package `org.soos.remote`) implements this contract inside its
proximity token (`Docs/PROXIMITY_PAIRING.md` "The phone contract"); it runs only while the owner
has turned the proximity token on, and needs Android 12 or later and a screen lock.

- **GATT.** `ProximityService` adds the two characteristics to the soos service next to the key
  characteristic: challenge `PROPERTY_WRITE` with `PERMISSION_WRITE_ENCRYPTED_MITM`, response
  `PROPERTY_READ` with `PERMISSION_READ_ENCRYPTED_MITM`. A challenge is taken only from a write
  with response (a long, prepared write is buffered per central, in order, at most 71 bytes); a
  malformed value is answered `GATT_FAILURE` and changes nothing.
- **Strict parsing** (`TapChallenge.parse`, pure Kotlin, the rules of
  `soos_proximity::ProximityChallenge::decode`): exactly 71 bytes, magic `SOOSPX`, version 1, a
  nonce that is not all-zero, `expires - issued` (unsigned) between 1 and 5,000 ms. Nothing else
  is ever signed.
- **Lifetime.** A challenge lives `expires - issued` from the phone's own receipt time (monotonic
  clock), never from the PC's clock; a new challenge replaces the old one as the live challenge.
- **Prompt.** While a challenge is live the app shows the notification **"Unlock <PC name>?"**
  (`<PC name>` is the first label of the paired `soos-remote` origin's host, else "your PC"). It
  times out with the challenge, is removed when none is left, uses a silent low-importance channel
  (no sound, no pop-up: a prompt that buzzes every 2 s would train the owner to tap by habit), and
  is private on the phone's lock screen. Its only action, **Unlock**, opens the unexported
  `ProximityTapActivity`.
- **Confirmation.** The activity asks for the owner's fingerprint (strong biometric) or device
  credential with the framework `BiometricPrompt` (`BIOMETRIC_STRONG | DEVICE_CREDENTIAL`,
  confirmation required, permission `USE_BIOMETRIC`), with the signing key's `Signature` as its
  crypto object. Only `onAuthenticationSucceeded` signs, and only the challenge that is live at
  that moment and came from the same central as the one shown; a cancelled prompt, an error or an
  expired challenge signs nothing.
- **Key.** The Keystore key `soos-proximity-v2` (P-256, `PURPOSE_SIGN`, SHA-256, StrongBox when
  present, else the TEE) requires user authentication for **every** use
  (`setUserAuthenticationRequired(true)`, `setUserAuthenticationParameters(0, AUTH_BIOMETRIC_STRONG
  | AUTH_DEVICE_CREDENTIAL)`): the Keystore itself refuses a signature without a fresh
  authentication, so even a bug in the app cannot sign silently. A new fingerprint does not
  invalidate it (`setInvalidatedByBiometricEnrollment(false)`: the device credential is accepted
  anyway, so invalidation would add nothing but a forced re-pair). It is also the key served over
  GATT at pairing.
- **Upgrade: pair the phone again.** The first app version (#682) made `soos-proximity-v1`
  without an authentication rule. The app deletes that key when the proximity token starts and
  serves the v2 key, so the key the PC paired no longer matches offset 78 of the answers (the PC
  refuses them as `unpaired_key`). After updating the app, pair the phone again once:
  `sudo soos-admin proximity unpair`, then `sudo soos-admin proximity pair`.
- **Answer.** The DER signature of the Keystore is converted to raw `r || s` (strict DER parser),
  the 207-byte `SOOSPR` answer is built (`TapAnswer.encode`), and it is served for **one** read:
  the first read at offset 0 by the central that wrote the signed challenge takes it (later
  offsets of that same long read come from that copy), every later read is empty, and any other
  bonded central reads empty without consuming it. An answer expires with its challenge. A failed
  write or execute-write of the challenge is answered `GATT_FAILURE`.
- **Nothing logged**: no logging call, no address, no key, nonce or signature in the app.
- **Tests.** `ProximityTapTest` (JVM) pins the parser, the encoder, the DER conversion, the
  lifetime and one-read machine and a shared vector, which the daemon test
  `proximity_tap_phone_vector_tests` decodes as a `TapResponse` and verifies with the PC's
  `P256Verifier`; `soos-invariants::android_tap_unlock_contract` pins the rest statically
  (matrix PTA1–PTA10).

## 4. Relay residual (stated plainly)

Bluetooth Low Energy has no secure distance bounding. Someone next to the locked PC with a radio
relay, and an accomplice next to the owner, can forward the PC's challenge to the owner's phone
and the answer back. If the owner then taps "Unlock" on a prompt they did not expect, the PC
unlocks while the owner is far away. The explicit tap stops a silent relay; it does not stop an
owner who taps by habit. The 5 s lifetime, the `Near` check (which a relay can also fake by
amplifying the signal) and the lockout limit the window, not the attack. Secure ranging
(Bluetooth 6.0 channel sounding) would close it and needs new hardware on both sides. The owner
accepted the relay residual for an opt-in feature (question 3 of #684, 2026-12-20): the feature
ships, stays **off by default** on the PC, and whoever turns it on accepts this residual. The app
keeps the prompt silent and asks for a biometric or the device credential on every tap, so an
unlock needs a deliberate action on the phone, not a reflex on a ringing notification.

## 5. What it never does

- It never unlocks `sudo`, `su`, polkit or a login: only the locked seat session.
- It never runs in lost mode or with a key mode that requires the security key.
- It never makes a call while the phone is away, uncertain or Bluetooth is off.
- It never runs at all with `tap_unlock = false`.

## 6. Not built yet

- **The activity notice** to the other paired devices (section 2).
- **Hardware validation**: BlueZ `Device1.Connect`, `WriteValue` and `ReadValue` against a real
  phone, within the 2 s call bound; the app's prompt, `BiometricPrompt` and StrongBox behaviour
  on Android 12, 13 and 14+ (the app is built and tested in CI only, #735 shell).
- **Wear OS** (owner question 2 of #684): not built.
