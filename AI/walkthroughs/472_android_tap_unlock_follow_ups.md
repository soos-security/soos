# Walkthrough 472 — Tap unlock: the minor review follow-ups of the phone side

- **Date**: 2026-12-22
- **Issue**: GitHub #684 (review follow-ups of the phone side merged in #896) — **Branch**: `fix/android-tap-unlock-follow-ups`
- **Spec**: `AI/architect_spec_android_tap_unlock.md` §7 — **Doc**: `Docs/PROXIMITY_TAP_UNLOCK.md` §3 "The app"
- **ADR**: 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone", amendment (14) of 2026-12-22
- **Matrix criteria**: PTA4 (extended), PTA11–PTA13 (new)

## 1. Problem

The candid review of #896 approved the phone side with five minor findings:

1. After the read at offset 0 had taken the answer, the same PC could still read it from offset 1 on (Read Blob)
   until the challenge expired. The PC refuses such a copy as `duplicate`, but "one read, then empty" was not true.
2. `TapKey.signer()` was wrapped only in `catch (GeneralSecurityException)`: an unexpected `RuntimeException` of the
   Keystore crashed `ProximityTapActivity`.
3. On a phone without a secure screen lock the v2 key cannot be made. The token stopped with the generic "could not
   start" text, after it had already deleted the v1 key.
4. The prepared-write (long write) buffer was one slot shared by all centrals: another bonded central's prepared
   write discarded the PC's partial challenge.
5. PTA9 pins 13 of the JVM test names, so the others could vanish unnoticed.

## 2. Spec (phase 1, condensed)

- **Consumed answer** (`TapExchange.read`, pure). The copy taken at offset 0 serves only the Read Blob requests of
  that same long read. A request is the next part when it is in time, inside the value, and starts at least one
  full response after the previous request: `offset in cursor + step..size`, with `step` = the link's ATT MTU less
  one. The copy is dropped when the request is not the next part or when fewer than `step` bytes were left (that
  response carried the last bytes). Afterwards offset 0 reads the empty value and any other offset is `null`
  (`GATT_INVALID_OFFSET`), exactly like a characteristic without an answer.
- **The MTU**. A phone cannot see how many bytes of a response the link carried, only the next offset the central
  asks for. Without the MTU, a read that carried all 207 bytes (the usual case: BlueZ asks for 517) could not be told
  from the first part of a long read. So `ProximityService` reports `onMtuChanged(device, mtu)` to
  `TapExchange.mtu` and `onConnectionStateChange` to `TapExchange.link`. The MTU is clamped to 23..517, counts as 23
  until reported, and is forgotten on a link change and on `clear()`. The assumed MTU is therefore never above the
  real one, so a correct long read is never refused; too low a value only allows forward steps of at least 22 bytes
  (the old behaviour, but once and forward only). `tap.read(device, offset, now)` keeps its three parameters: PTA7
  pins that call.
- **Link change** (`TapExchange.link`): the MTU, the long write buffer and a long read in progress of that central
  end with its link; an answer nobody read yet stays (the PC may reconnect in time).
- **Other centrals**: a read at offset 0 by another central reads empty and changes nothing; before, it also ended
  a long read in progress of the PC (the read-side twin of finding 4). The PC's own new read at offset 0 ends it.
- **Long writes per central**: `LinkedHashMap<Any, ByteArray>` instead of one `Pair`. What is kept per central (the
  buffer, the MTU) covers at most `MAX_CENTRALS` = 4 centrals; the oldest entry goes first. A refused part drops only
  that central's buffer.
- **Signer failure** (`ProximityTapActivity.prompt`): one `try` around `TapKey.signer()` and the prompt.
  `GeneralSecurityException` → the re-pair text (unchanged). Any other `RuntimeException` → `ProximityService.tap.reset()`,
  `TapNotice.cancel`, "Not unlocked: signing failed.". Nothing is signed on either path.
- **Screen lock**: new stop event `ProximityEvent.NO_SCREEN_LOCK` (pure machine). `ProximityService.start()` checks
  `KeyguardManager.isDeviceSecure` after the Bluetooth checks and before `keys.execute`, so no key is made and the v1
  key is not deleted. `ProximityActivity` shows "Off: set a screen lock on this phone first (PIN, pattern or
  password). The key of the proximity token needs one.".
- **PTA11**: a new invariant with the exact `@Test` name lists of `ProximityTapTest.kt` and `ProximityTest.kt`, in
  file order. PTA9 is not edited.

Plan check (phase 1.5): every pinned string of PTA6–PTA8 and PXA3–PXA8 was read against the planned edits; none
changes. The proximity Kotlin sources go from 1,103 to 1,173 lines (the cap is under 1,200). No file, permission,
dependency or activity is added.

## 3. Audit constraints (phase 3)

1. No new signing path: `.sign()` stays the single call inside `onAuthenticationSucceeded` (PTA8); `prompt()` holds
   no `.sign()`, `signer.update(` or `tap.answer(` (PTA12).
2. Bounded state: two maps of at most four entries, buffers of at most 71 bytes, the MTU clamped; no arithmetic on
   an unchecked offset (`offset in a..b` first, then `size - offset`).
3. Fail closed: a wrong MTU belief can only be too low; every new failure path ends with nothing signed and nothing
   served.
4. Nothing logged, no address read (`BluetoothDevice` is only a map key), no new permission
   (`KeyguardManager.isDeviceSecure` needs none).

## 4. Tests

Red first: the eleven JVM tests were written before the code. Six of them use API that did not exist (`mtu`, `link`,
`MAX_CENTRALS`, `NO_SCREEN_LOCK`), so the test sources did not compile; with empty stubs for that API nine of the
first ten failed on their assertions (for example "offset 1 expected null") and the tenth, the `clear()` regression
pin, guards the new state. The eleventh (`anotherCentralsReadLeavesTheLongReadAlone`) was added during the
self-review and failed ("actual array was null") before `read` was changed for it.

- `ProximityTapTest` (33 tests, 15 new; the last five are listed in section 6): `aConsumedAnswerReadsEmptyAtEveryOffset` (ten requests at MTU 23, then every
  offset 0..208 is empty), `aRequestOutsideTheLongReadConsumesTheAnswer` (offset 1, 21, past the end, negative,
  `Int.MAX_VALUE`, `Int.MIN_VALUE`, a repeated or earlier offset, expiry in the middle),
  `anotherCentralsReadLeavesTheLongReadAlone` (another bonded central's read at offset 0 no longer ends the PC's long
  read; the PC's own new read at offset 0 does),
  `aLongReadWithLargerStepsStillCompletes` (an unreported larger MTU is never refused),
  `anAnswerThatFitsOneResponseIsConsumedByThatRead` (MTU 517, 209, a clamped huge value; at 208 the answer fills the
  response exactly and the central asks once more at offset 207), `theStepOfALongReadFollowsTheReportedMtuOfThatLink`,
  `aLinkChangeEndsTheLongReadTheLongWriteAndTheMtuOfThatCentral`, `eachCentralHasItsOwnLongWriteBuffer`,
  `theStateKeptPerCentralIsBoundedAndTheOldestGoesFirst`, `clearForgetsTheLongWritesTheLongReadAndTheReportedMtus`.
- `ProximityTest` (10 tests, 1 new): `aMissingScreenLockStopsTheStartAndIsTheReasonKept`.
- `tests/invariants/src/android_tap_unlock_contract.rs`: PTA11 `test_pta11_every_jvm_test_name_is_pinned`, PTA12
  `test_pta12_review_follow_ups_code_shape` (callbacks routed to the exchange, screen lock check before the key
  work, one `try` in `prompt()` whose `RuntimeException` branch clears the exchange), PTA13
  `test_pta13_follow_up_docs_adr_matrix_walkthrough`.

No existing test was changed: the 27 JVM tests of #896 and #682 pass unchanged, and PTA1–PTA10 and PXA1–PXA8 are
untouched.

## 5. Limits and open points

- The app assumes an MTU of 23 for a link whose MTU it does not know: the MTU was exchanged before the app opened
  its GATT server (for example the token was turned off and on while the PC stayed connected), or four other
  centrals, bonded or not, have reported an MTU since (only the four latest reports are kept). On such a link a read that
  in fact carried the whole answer does not look finished. Until the challenge expires (at most 5 s) the same
  central can send at most nine more requests, each at least 22 bytes after the previous one (22, 44, up to 198),
  and each returns the rest of the answer from its offset. The PC refuses the copy as `duplicate`.
- Hardware validation (unchanged, #684) now also covers `onMtuChanged` and `onConnectionStateChange` of the GATT
  server on Android 12, 13 and 14+.

## 6. Second review round

The candid review of this branch approved it with two minor findings and four suggestions. Fixed before the push:

- The cancel path of Execute Write had lost its only effective test: with a buffer per central, the unchanged
  `aLongWriteIsBufferedInOrderPerCentral` no longer cancels a whole challenge. New test
  `aCancelledLongWriteOfAWholeChallengeChangesNothing`.
- The tap screen cleared the MTUs too, although the links stay up. `TapExchange.reset()` (the challenge, the
  answers, the long writes) is now what the tap screen calls; `clear()` (the service stopped) is `reset()` plus the
  MTUs. New test `resetForgetsTheChallengeTheAnswersAndTheLongWritesButKeepsTheMtus`. The limit above names both
  remaining causes and the real size of the window.
- The lower MTU clamp was pinned only by source text: new test `anMtuUnderTheAttMinimumCountsAsTheDefault`.
- Found while fixing: the helper `assertReadsEmptyAtEveryOffset` starts at offset 1, which ends a long read by
  itself, so it could not tell whether `link()`, `reset()` or `clear()` had dropped the copy. New test
  `aLongReadThatWasEndedRefusesEvenItsNextPart` asks for the next valid part (offset 44) instead.
- PTA11 refuses `Ignore`, `Assume` and `assume` anywhere in the two files (a fully qualified `org.junit.Ignore`
  included). The docs say that an answer nobody has read yet survives a link change.
- Not changed: the module header of `android_tap_unlock_contract.rs` still names PTA1–PTA10 (suggestion 4). The
  three test files keep zero deleted lines in this branch; the new section header in that file names PTA11–PTA13.

The second review approved the result with one minor finding, fixed too: the `reset` test could not fail when
`reset()` forgot the MTUs, for the same reason (the helper's first request). It now asks for offset 22 first, and the
new test `anAnswerThatFitsOneResponseHasNoNextPart` does the same for every offset a long read could go on with at
MTU 517 and 209. The wording of the limit now says "four other centrals".
