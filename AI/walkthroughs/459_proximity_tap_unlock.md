# Walkthrough 459 — Proximity tap unlock, PC side

- **Date**: 2026-12-19
- **Issue**: GitHub #684 (part C of the proximity epic #681), PC side only — **Branch**: `feat/proximity-tap-unlock`
- **ADR**: 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone" (owner questions 2 and 3 of
  #684 unanswered: the feature ships off by default and the relay residual is stated plainly)
- **Doc**: `Docs/PROXIMITY_TAP_UNLOCK.md`
- **Matrix criteria**: PTU1–PTU28 (new)

## 1. Context

The foundation ADR of #682 fixed the 71-byte challenge (`SOOSPX`) and verified nothing. #684 adds the only
proximity path that grants a right: the owner taps "Unlock" on the paired phone, the phone signs a fresh challenge
of the PC with its Keystore key, and the PC unlocks while the phone is `Near`. The phone app is out of scope; this
slice builds the PC side and fixes the contract the app must follow.

## 2. Pure verification (`soos_proximity::tap`)

`TapUnlock` holds this PC's id and the paired device. `issue` takes a nonce from the caller (refuses all-zero),
stamps the PC clock, a 5 s lifetime and remembers at most four open challenges. `verify` checks, in order: the same
answer as the last one (`duplicate`, not an attempt); the context (`TapContext`: feature, lost mode, key mode,
session locked, `Near`); the lockout; the 2 s rate limit; the 207-byte `TapResponse` (`SOOSPR`, version, the echoed
challenge, the signer's key, raw `r || s`); the PC id; replay (64 answered nonces); issued here and unaltered;
expiry on both the wall and the monotonic clock; the paired key; the signature through the `SignatureVerifier` seam.
Every refusal is a `TapRefusal`; suspicious ones count towards a 5-minute lockout after five. The crate keeps no
dependency (PXY13 unchanged).

## 3. Daemon driver (`soos_daemon::proximity::tap_unlock`)

`TapUnlockDriver::from_settings` returns `None` unless `[proximity] tap_unlock = true` (default `false`), so with the
feature off nothing is built and no call can happen. When on, `main.rs` spawns it next to the proximity runner with a
second `ZbusBluez` (GATT client) and `ZbusLogind`. Each step: the context without I/O (the gate's fresh state, lost
mode, `KeyMode::allows_remote_unlock`), the candidate session (one local `user` seat session, locked), the phone's
answer (bounded read), verification with `P256Verifier` (workspace `p256`), else a fresh challenge every 2 s with a
`getrandom` nonce (bounded write). A grant calls `UnlockSession` once, bounded, and logs a fixed line with an
8-hex-digit phone fingerprint. `ZbusBluez` gains the `TapTransport` implementation: `Device1.Connect`, the
characteristic found by UUID under the device object, `WriteValue` with `type=request`, `ReadValue` bounded to 512
bytes.

## 4. Tests

- `crates/proximity/tests/it/tap_tests.rs`: PTU1–PTU13 and PTU24 (14 tests), scripted verifier.
- `crates/daemon/tests/it/proximity_tap_unlock_tests.rs`: PTU14–PTU20 and PTU25–PTU28 (11 tests), real P-256 keys, `PhoneGatt` and
  `Seat` doubles.
- `tests/invariants/src/proximity_tap_unlock_contract.rs`: PTU21–PTU23 (3 tests).
- `proximity_adapter_contract::test_pxy21_log_call_sites_carry_no_sensitive_value` covers the new module: its log
  field is `phone_id`, never `device`, `key`, `nonce` or `signature`.

No existing test assertion was changed.

## 5. Review fixes (CHANGES_REQUESTED, ADR amendment (12))

- **Owner binding**: `[proximity] tap_unlock_user` (validated login name, unset by default) names
  the only account whose session a tap may unlock; unset refuses every tap (`owner_unset`); a lone
  locked session of another user is `not_owner` before any Bluetooth call (PTU25). The pairing
  record was left unchanged (a v3 format and an account source at pair time are a larger surface).
- **Account guard**: after a grant, the presence `AccountGuard` (`SystemAccountGuard` in
  production) must answer `Usable` within `ACCOUNT_CHECK_TIMEOUT_MS` (PTU26).
- **Re-read**: logind is read again right before `UnlockSession`; same id, locked, same user name
  and UID (PTU27).
- **Withdrawn challenges**: challenges the PC drops itself are remembered (16); an exact answer to
  one is `withdrawn`, not counted, so flickers never lock the owner out while forged answers still
  do (PTU24, PTU28).
- **Cached GATT paths**: one `GetManagedObjects` per connection for each tap characteristic.
- Test assertions of this branch's own new tests adapted: PTU12 (an evicted challenge answered is
  now `withdrawn`, was `unknown_challenge`), PTU19 (`SeatLock::Locked` carries the session state,
  was the id), PTU23 (rows 1..=28, was 1..=23, plus owner needles).

## 6. Open

The activity notice to the other paired devices (the push path is in `soos-remote`; the daemon needs a channel to
it), the phone app (TWA shell #735, may need native code for the Keystore key and BLE GATT), a rate limit shared with
the remote unlock, owner questions 2 and 3, and hardware validation of the BlueZ GATT calls.
