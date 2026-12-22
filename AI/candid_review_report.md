# Candid Review Report

- **Date**: 2026-12-22
- **Target Branch**: `feat/android-tap-unlock`
- **Base (merge-base)**: `c1b6e98f`
- **Reviewed-Diff-Fingerprint**: `e4eace72d5c81a1315e74026bf4afc5ab19b6282394560d28a808e20f851bb6f`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_android_tap_unlock.md`,
  `AI/walkthroughs/465_android_tap_unlock.md`, `Docs/PROXIMITY_PAIRING.md`, `Docs/PROXIMITY_TAP_UNLOCK.md`,
  `android/app/src/main/AndroidManifest.xml`, `android/app/src/main/java/org/soos/remote/ProximityService.kt`,
  `android/app/src/main/java/org/soos/remote/ProximityTap.kt`,
  `android/app/src/main/java/org/soos/remote/ProximityTapActivity.kt`,
  `android/app/src/test/java/org/soos/remote/ProximityTapTest.kt`, `crates/daemon/tests/it/main.rs`,
  `crates/daemon/tests/it/proximity_tap_phone_vector_tests.rs`, `scripts/android_build.sh`,
  `tests/invariants/src/android_proximity_contract.rs`, `tests/invariants/src/android_tap_unlock_contract.rs`,
  `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

The diff adds the Android phone side of the proximity tap unlock (GitHub #684): two MITM GATT
characteristics on the existing proximity service, a pure `TapExchange` state machine, a strict
`SOOSPX` parser and DER-to-raw converter, a per-use-authenticated Keystore key
(`soos-proximity-v2`) that replaces the v1 key, a silent "Unlock <PC name>?" notification, and a
`BiometricPrompt` confirmation activity that signs only from `onAuthenticationSucceeded` with the
key's `Signature` as crypto object. A shared 207-byte vector is cross-checked by the JVM test and by
a daemon integration test against `P256Verifier`. No PC-side production code changes; the feature
stays off by default on the PC (`tap_unlock = false`).

I found no CRITICAL or MAJOR defect. The security core holds: the Keystore itself enforces one
authentication per signature (`setUserAuthenticationParameters(0, ...)`), so no app bug can sign
silently; only well-formed challenges are ever signed; the answer is bound to the PC's challenge,
which the PC's replay/unknown-challenge checks already gate. The edits to existing invariant tests
match ADR item (13)(b)/(g) and are no weaker than described there. Five MINOR/SUGGESTION items
remain (robustness and test-pin completeness).

Verification run locally: `soos-invariants` filters `android_tap_unlock_contract` (7 passed),
`android_twa_contract` (28 passed), `android_proximity_contract` (8 passed); the daemon
`proximity_tap_phone_vector` tests (2 passed, `--features system-onnxruntime` on NixOS). The Kotlin code and
`ProximityTapTest` were reviewed statically only (no Android SDK on the host; CI `Android` job runs
`testDebugUnitTest lintDebug assembleRelease`).

## 2. Test Changes

Mechanical listing (step 3 of the procedure):

- Test files touched: `android/app/src/test/.../ProximityTapTest.kt` (new),
  `crates/daemon/tests/it/main.rs` (one `mod` line), `crates/daemon/tests/it/proximity_tap_phone_vector_tests.rs`
  (new), `tests/invariants/src/android_proximity_contract.rs`, `android_tap_unlock_contract.rs`
  (new), `android_twa_contract.rs`, `lib.rs` (one `mod` line).
- Removed/changed assertion lines (`^-` with `assert`/`#[test]`): patch lines 1572
  (`"the eight permissions"` message → `"the nine permissions"`, same `assert_eq!(declared, expected)`),
  2159 and 2164 (the `ProximityActivity` exported/filter asserts, moved verbatim into a loop over
  `.ProximityActivity` and `.ProximityTapActivity`: strictly stronger).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.

Changes to existing contracts, checked against ADR item (13):

- `android_twa_contract::PERMISSIONS` 8 → 9 (+`USE_BIOMETRIC`); ATW2 drops `USE_BIOMETRIC` from the
  forbidden list but now pins it to exactly one occurrence in the manifest and one in the APK
  allowlist, and adds `USE_CREDENTIALS` to the "removed" allowlist check. Authorized by (13)(b).
- `PROXIMITY_KOTLIN_FILES` 3 → 5 and `MAX_PROXIMITY_KOTLIN_LINES` 600 → 1,200; activity set
  + `.ProximityTapActivity` (unexported, no filter). Authorized by (13)(g).
- PXA4: the blanket bans on `PROPERTY_WRITE`, `PERMISSION_WRITE`, `PrivateKey`, `getKey(` and
  `deleteEntry` are replaced by exact counts: one `PROPERTY_WRITE`, one `PERMISSION_WRITE`, and it
  is `PERMISSION_WRITE_ENCRYPTED_MITM`; `PROPERTY_WRITE_NO_RESPONSE`, `PROPERTY_SIGNED_WRITE`,
  `PROPERTY_BROADCAST`, `PERMISSION_WRITE,`, `PERMISSION_WRITE_ENCRYPTED,`,
  `PERMISSION_WRITE_SIGNED` banned; `getKey(` exactly once and `PrivateKey` exactly twice, all in
  `ProximityTapActivity.kt`; `deleteEntry` exactly once and it is the v1 alias; three
  characteristics, two `PROPERTY_READ,`, two `PERMISSION_READ_ENCRYPTED_MITM,`. `.privateKey`,
  `.private`, `getEntry(`, every non-SIGN purpose, notify/indicate stay banned. This is exactly
  "(one characteristic → three, each pinned; the private key used only by
  `ProximityTapActivity.kt`; the v1 key deletion the only `deleteEntry`)" of (13)(g). Not weaker
  than authorized.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Parser parity with `ProximityChallenge::decode` (length, magic, version, all-zero nonce,
  `checked_sub` > 0 and ≤ 5,000): the Kotlin uses `compareUnsigned(expires, issued) <= 0` then a
  signed difference in `1..5000`, equivalent for every 64-bit input (wrap case tested with
  `issued = -5`). PASS.
- Answer layout 6 + 1 + 71 + 65 + 64 = 207, offsets 7/78/143 match the doc table and
  `TapResponse`. Vector lifetime `0x8f88 - 0x7c00 = 5000`. PASS.
- DER parser: tried a 33-byte magnitude, a negative INTEGER, a non-minimal pad, a zero `s`,
  trailing bytes, wrong outer length; all refused. Kotlin precedence of `and`/`to` vs `==`/`+`
  checked (`(x and 0xff) == n`, `source to (buffer + value)`). PASS.
- Exchange: a new challenge replaces the live one; an answer to an older still-live challenge is
  kept (the PC keeps up to four open), which is consistent with the PC side. Read at offset 0 by
  the writing central consumes; other centrals read empty without consuming. See finding 1 for the
  residual Read Blob window, finding 4 for the single prepared-write slot.
- Stop path: `tap.clear()`, expiry callback removed, notification cancelled; a late `tapChanged`
  sees `STOPPED` and cancels. Activity re-checks `live` with the same source at success time.
  PASS.
- PC side compatibility: `ZbusBluez` writes with `type = "request"` (write with response), which
  the phone requires (`if (!responseNeeded) return`). PASS.
- Proximity token already requires API 31 (`ProximityPermissions.required` is null below
  `MIN_SDK`), so gating `ProximityKey` on `S` changes nothing for older phones. PASS.

### PAM Concurrency & Deadlines

No change to `crates/pam`, the daemon production code or any PAM path. N/A, PASS.

### Panic Safety & Fail-Closed

- No Rust production code changed. Kotlin: every path that fails (no live challenge, wrong
  central, expired, Keystore error, DER refusal, `answer()` false, prompt error/cancel) ends in a
  "Not unlocked"/"expired" text with nothing stored. `TapAnswer.encode` `require`/`check` are
  inside the `RuntimeException` catch of `sign()`. PASS.
- Tried: invoke `ProximityTapActivity` without a tap (not exported, no filter, immutable explicit
  `PendingIntent`); sign without authentication (Keystore per-use auth refuses `sign()`); sign a
  challenge after the token stopped (`clear()` empties `live`). All refused. PASS.
- Finding 2: an unchecked `RuntimeException` from `TapKey.signer()` crashes the activity
  (fail-closed, but a crash).

### Test Integrity & Anti-Weakening

- See section 2: every changed assertion is either moved verbatim into a stronger loop or covered
  by the owner-authorized migrations of ADR (13)(b)/(g).
- New tests can fail against plausible wrong implementations: swapped `r`/`s`, missing DER pad
  strip, signed lifetime compare, consuming the answer for a foreign central, serving after
  expiry are each caught by a JVM test; the daemon PTA5 test decodes and verifies with the real
  `P256Verifier`, and the invariant PTA5 pins the JVM and Rust literals byte-equal. The JVM test
  verifies the vector's DER signature with the JDK, so the shared vector is a real signature, not
  a mock. PASS.
- Finding 5: PTA9 pins 13 of the 18 JVM test names.

### Memory, Bounds & Secrets

- Prepared-write buffer bounded at 71 bytes; every buffer is copied on the way in and out. PASS.
- No `Log`, `Toast`, address, key, nonce or signature output anywhere in the new Kotlin (PTA8
  forbids `android.util.Log`/`Toast`). The private key is never read; only `initSign` receives it.
  PASS.
- Notification: low importance, `VISIBILITY_PRIVATE`, `FLAG_IMMUTABLE`, timed out with the
  challenge. Activity: `filterTouchesWhenObscured`, `excludeFromRecents`, empty task affinity.
  PASS.

### Supply Chain & Automation

- `scripts/android_build.sh`: only the allowlist gains `USE_BIOMETRIC` (owner-approved); no new
  dependency, Gradle or workflow change; `BiometricPrompt` is the framework class, not an
  androidx library. No `Cargo.*` or `deny.toml` change. PASS.

### English-Only Policy

No non-English text found in the added lines (accented-character scan of `^+` lines empty);
user-facing strings and docs are English. PASS.

## 4. Detailed Findings & Action Items

1. **[MINOR]** `android/app/src/main/java/org/soos/remote/ProximityTap.kt:233` — after the
   consuming offset-0 read, `serving` keeps the answer, so the same central can still fetch every
   byte from offset 1 on with ATT Read Blob requests until the challenge expires; the doc's "served
   for at most one read, then read empty" only holds for reads that start at offset 0. No security
   impact (same bonded central, the PC refuses the answer again as `duplicate`). Fix: either state
   the long-read window in `Docs/PROXIMITY_TAP_UNLOCK.md` section 3, or drop `serving` once a slice
   reaches the end of the answer.
2. **[MINOR]** `android/app/src/main/java/org/soos/remote/ProximityTapActivity.kt:61` —
   `TapKey.signer()` is wrapped only in `catch (_: GeneralSecurityException)`; a Keystore
   `ProviderException` or other `RuntimeException` from `getKey`/`initSign` (StrongBox quirks)
   escapes `onCreate` and crashes the activity. Fail-closed, but the owner sees a crash dialog
   instead of a message. Fix: also catch `RuntimeException` there and show `KEY_TEXT`/`FAILED_TEXT`.
3. **[MINOR]** `android/app/src/main/java/org/soos/remote/ProximityService.kt:415` — the v1 key
   is deleted before the v2 key is generated; on a phone without a secure screen lock the v2
   generation throws, so the token stops with the generic failure text and the existing #682
   proximity gate stops working for that phone even when `tap_unlock` is off on the PC. Documented
   (ADR (13)(c), `Docs/PROXIMITY_PAIRING.md`) and accepted, but the app never tells the owner why.
   Fix: detect `KeyguardManager.isDeviceSecure == false` before the key work and show a dedicated
   "set a screen lock" message in `ProximityActivity`.
4. **[SUGGESTION]** `android/app/src/main/java/org/soos/remote/ProximityTap.kt:187` — the
   prepared-write buffer is one slot: a second bonded central's prepared write discards the first
   central's partial buffer (denial of service only, requires a bonded MITM central). The docs say
   "buffered per central"; either key the buffer by central or word it as "one central at a time".
5. **[SUGGESTION]** `tests/invariants/src/android_tap_unlock_contract.rs:295` — PTA9 pins 13 of
   the 18 `ProximityTapTest` names; `answerEncodingRefusesBadInputs`,
   `pcNameIsTheFirstHostLabelOrAFallback`, `onlyTheCentralThatWroteTheChallengeTakesTheAnswer`,
   `anAnswerSurvivesANewerChallengeButNeverAForeignLive` and `clearForgetsEverything` could vanish
   unnoticed. Also `AI/VERIFICATION_MATRIX.md:4485` (PTA4) says "and the nine exchange tests"
   while there are nine in total including the one named. Fix: pin all names; reword the row.

## 5. Final Verdict

No CRITICAL or MAJOR finding. The MINOR items are robustness and documentation follow-ups that do
not affect the fail-closed or no-silent-signature guarantees.

**VERDICT: APPROVED**
