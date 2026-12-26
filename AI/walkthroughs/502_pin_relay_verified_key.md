# Walkthrough 502 — The PIN relay verifies the key before it sends anything about the PIN

Branch `fix/pin-relay-verified-key`, GitHub #928 (audit 2026-12-24, finding F-004). ADR 2026-12-26
"Verified Key Before the PIN Relay". Matrix HWK46–HWK49.

## 1. Problem

For an unlock with a security key, `soos-daemon` first looks for the plugged device that holds one
of the account's credentials. It sent a silent `getAssertion` and kept the first device that
answered with an allowed credential id. The signature was dropped. The device could simply repeat
an id from the request, then give its own key-agreement point; `pam_soos.so` encrypted the PIN hash
for that point, and the device could decrypt it.

The hash is worth the PIN for the key, and a short PIN can be found from it offline. It opened no
session by itself: the final assertion was always verified. Both `[hwkey] mode` and the `key_pin`
argument are off by default.

## 2. Fix

- `holds_credential` issues a single-use `Purpose::Presence` challenge and verifies the answer with
  `verify_presence` against the public key stored at enrolment. It takes the store and the user
  instead of a list of ids, so no caller can probe without verifying.
- `first_holding` is the selection loop, taken out of the hidraw opener so that tests run it. The
  first device that passes is used on the same open descriptor for the rest of the unlock.
- `AuthenticatorError::Unproven` names the refusal: `Deny` / `PolicyRefused`, no PIN prompt. It is
  reported even when another device was tried after the lying one.

The counter is checked, not stored: the unlock that follows commits a higher one, and a write here
could collide with the removal monitor.

## 3. Would a genuine key be refused?

The old code never looked at the signature or the counter of the probe, so this was checked in the
public firmware sources, not assumed. For an allowed credential, pico-fido v8.0 (the version of
`Docs/DIY_SECURITY_KEY.md`), OpenSK, Solo 1 and the Nitrokey fido-authenticator sign a silent
assertion with the credential key and advance the counter, also between enrolment and first use. YubiKey firmware is closed: not checked.
The removal lock already relies on the same behaviour. A key that does not count silent assertions
would be refused, and the password remains.

## 4. Tests

- Red first: with the new signatures and the old behaviour, the five HWK46 and HWK47 tests failed
  on their assertions, one of them because the lying device was selected.
- HWK46: echoed id, foreign signature, recorded answer, old counter, revoked key, other account.
- HWK47: the lying device receives one `getAssertion` and nothing else; the genuine key behind it
  completes the relay with one probe and one PIN attempt. The existing HWK25 test shows that the
  probe costs no PIN retry.
- HWK48: the same through `KeyUnlock::run`, and no prompt with the lying device alone.
- HWK49: static, for the hidraw opener that no test can run without a device.
- Existing tests: `test_hwk25_silent_probe_selects_the_key_holding_a_credential` and three test
  openers pass a store and a user instead of a list of ids. No assertion changed.

## 5. Remaining limits

- A device that can forward the probe to the genuine key, for example one placed inline, passes it
  and can still swap the key-agreement point. CTAP2 does not authenticate that point.
- A hostile device can still delay or prevent a key unlock; the password remains.
- A refused device leaves no log line when the genuine key is found.
- Not tested on real keys.
