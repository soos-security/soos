# Candid Review Report

- **Date**: 2026-12-23
- **Target Branch**: `fix/android-tap-unlock-follow-ups`
- **Base (merge-base)**: `5e4c09bd`
- **Reviewed-Diff-Fingerprint**: `1d7e983b89a1b50c64b4ffe50968d7f842e27aa0146bd45b79e1af2a86ed1fed`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_android_tap_unlock.md`,
  `AI/walkthroughs/472_android_tap_unlock_follow_ups.md` (new), `Docs/PROXIMITY_PAIRING.md`,
  `Docs/PROXIMITY_TAP_UNLOCK.md`, `android/app/src/main/java/org/soos/remote/Proximity.kt`,
  `android/app/src/main/java/org/soos/remote/ProximityActivity.kt`,
  `android/app/src/main/java/org/soos/remote/ProximityService.kt`,
  `android/app/src/main/java/org/soos/remote/ProximityTap.kt`,
  `android/app/src/main/java/org/soos/remote/ProximityTapActivity.kt`,
  `android/app/src/test/java/org/soos/remote/ProximityTapTest.kt`,
  `android/app/src/test/java/org/soos/remote/ProximityTest.kt`,
  `tests/invariants/src/android_tap_unlock_contract.rs`

The reviewed target is commit `4aa8cdc9` (the red JVM tests) plus the uncommitted working tree. This
is the third review round of the branch. The first report (fingerprint `0eb8b390f562…`) approved it
with two MINOR findings and four SUGGESTIONS, the second (fingerprint `ed599589bbf5…`) with one
MINOR finding and two SUGGESTIONS; the working tree changed after each. For this round I kept the
patch of the second round (its SHA-256 equals the second fingerprint) and compared it line by line
with the new patch, so the delta below is measured, not taken from the author's list.

## 1. Executive Summary

The diff answers the five minor findings of the candid review of #896 (Android tap unlock, GitHub
#684 phone side). Kotlin only, no Rust production code, no new permission, dependency, activity or
file under `android/`:

1. `TapExchange.read` consumes the answer: only the next part of the one long read is served (at
   least one full response, the link's ATT MTU less one, after the previous request); the response
   that carries the last bytes, any other offset, a link change and the expiry drop the copy.
   `ProximityService` reports `onMtuChanged` and `onConnectionStateChange` to the exchange.
2. `ProximityTapActivity.prompt` prepares the signer and the prompt in one `try`; an unexpected
   `RuntimeException` signs nothing, resets the exchange (`TapExchange.reset()`, the links keep
   their MTU) and shows the plain failure text.
3. `ProximityService.start` checks `KeyguardManager.isDeviceSecure` before any key work (new stop
   event `NO_SCREEN_LOCK`, dedicated text in `ProximityActivity`).
4. Long write buffers are kept per central (`LinkedHashMap`, at most four entries).
5. PTA11 pins every JVM test name of `ProximityTapTest.kt` (33) and `ProximityTest.kt` (10).

Delta since the second round (no production code line differs between the two patches):

- `ProximityTapTest.kt`: one inserted assertion in
  `resetForgetsTheChallengeTheAnswersAndTheLongWritesButKeepsTheMtus` (offset 22 must be `null`
  right after the read at offset 0) and one inserted test,
  `anAnswerThatFitsOneResponseHasNoNextPart`. Insertions only.
- `android_tap_unlock_contract.rs`: `TAP_JVM_TEST_NAMES` 32 to 33, the new name at its place in
  file order.
- Wording and counts in `Docs/PROXIMITY_TAP_UNLOCK.md`, ADR item (14)(a), (b) and (e), the matrix
  rows PTA4 and PTA11, spec section 7 and walkthrough 472 (sections 4, 5 and 6).

I found no CRITICAL, MAJOR or MINOR defect. The MINOR finding of the second round is fixed and its
SUGGESTION on the wording is applied. One SUGGESTION is carried over on purpose.

Verification I ran myself in this round (all under the machine-wide build lock):

- `nix develop .#android -c scripts/android_build.sh`: `BUILD SUCCESSFUL`. Gradle reported
  `testDebugUnitTest`, `lintDebug` and `assembleRelease` up to date for the current inputs (it did
  not execute the tests again); the stored results of those inputs are `ProximityTapTest` 33 tests,
  0 failures, 0 skipped (the new test is among them) and `ProximityTest` 10 tests, 0 failures,
  0 skipped.
- `cargo test --locked -p soos-invariants android_`: 69 passed, 4 failed (`setup_deps_contract`
  SDP15, SDP16, SDP17, SDP23: `bash available`, no `/usr/bin/bash` or `/bin/bash` on this NixOS
  host). PTA1 to PTA13, PXA1 to PXA8 and every `android_twa_contract` test pass.
- `cargo fmt --all -- --check`: clean.
- Not repeated in this round: clippy on `soos-invariants` (second round: one error,
  `nonminimal_bool` at `tests/invariants/src/setup_contract.rs:4483`, a file outside the diff; the
  Rust delta since is one array length and one string) and the whole-crate invariant run (first
  round: 1537 passed, 124 failed, all in shell-harness modules for host reasons).

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `android/app/src/test/java/org/soos/remote/ProximityTapTest.kt` (+334, -0),
  `android/app/src/test/java/org/soos/remote/ProximityTest.kt` (+22, -0),
  `tests/invariants/src/android_tap_unlock_contract.rs` (+278, -0). `git diff --numstat` against
  the merge-base confirms zero deleted lines in all three.
- Removed or changed assertion lines (`^-` with `assert`, `#[test]`, `proptest!`, `should_panic`):
  none.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon, `@Ignore`,
  `@Disabled`, `assumeTrue`, `assumeFalse`): none. Neither JVM test file contains `Ignore`,
  `Assume` or `assume`.
- Inline `mod tests` changes: none.
- Red commit against working tree (`git diff HEAD -- android/app/src/test`): 121 inserted lines,
  0 deleted. The tests of commit `4aa8cdc9` are byte-identical.
- Between the second round and this one, in the tests this branch added (uncommitted): one
  assertion inserted, one test inserted, one name inserted in `TAP_JVM_TEST_NAMES` and its length
  raised. Nothing removed, nothing reworded. Between the first and the second round: the changes
  listed in the second report (four names appended, stricter forbidden words in PTA11, the PTA12
  needle `tap.clear()` renamed to `tap.reset()` with three checks added), all justified by the
  production change the first review asked for.
- PTA9, PTA10 and every PXA and ATW contract are untouched.

## 3. Deep Reasoning Audit

### Logic & Architecture

- The production hunks of the two patches are identical, so the audit of the second round stands:
  `read` (precedence, no arithmetic on an unchecked offset, `cursor` used only while `serving` is
  set), per-central long writes, `reset()` and `clear()` (re-entrant monitor, callers
  `ProximityTapActivity.prompt` and `ProximityService.tearDown` only), the screen lock check before
  `registerReceiver` and `keys.execute`, the exhaustive `when` of `ProximityMachine`. PASS.
- New wording against the code: "four other centrals ... have reported an MTU since (only the four
  latest reports are kept)" matches `keep` (`ProximityTap.kt:221` to `:225`: the first key goes
  once four entries remain after removing the central's own); ADR item (14)(b) now names the three
  ways an MTU is forgotten, which are exactly `link`, the eviction in `keep` and `clear`. PASS.
- Counts: 33 and 10 test names (file and PTA11 agree, checked by the invariant), sixteen JVM tests
  in spec section 7 (15 and 1), "15 new; the last five are listed in section 6" in the walkthrough
  (five are named there). No stale "32", "fifteen" or "more than four" is left in the documents.
  Proximity Kotlin sources: 1,173 lines, under the cap of 1,200. PASS.

### PAM Concurrency & Deadlines

No change to `crates/pam`, to the daemon or to any Rust production code. N/A, PASS.

### Panic Safety & Fail-Closed

No production change since the second round. Every failure path still ends with nothing signed and
nothing served (`GATT_FAILURE`, the empty value or `GATT_INVALID_OFFSET`; no key and no advertising
without a screen lock); the single `.sign()` stays in `onAuthenticationSucceeded` (PTA8), and
`prompt()` holds no `.sign()`, `signer.update(` or `tap.answer(` (PTA12). PASS.

### Test Integrity & Anti-Weakening

- Section 2: no assertion changed or removed against the merge-base or against the red commit.
  PASS.
- Finding 1 of the second round: with the inserted assertion (`ProximityTapTest.kt:623`), a
  `reset()` that forgets the MTUs leaves a copy after the read at offset 0, offset 22 is then
  served and the test fails. With the MTU of 517 kept, the answer is consumed at offset 0 and
  offset 22 is `null`. Traced by hand; this is the request my scratch model of the second round
  used to tell the two variants apart. PASS.
- `anAnswerThatFitsOneResponseHasNoNextPart`: at MTU 517 and 209 each of the offsets 22, 100, 185,
  206 and 207 is refused right after the read at offset 0 (no helper in between), and the control
  loop shows that each of them is a next part without a reported MTU, so the check fails when the
  reported MTU is ignored. PASS.
- The five tests added during the review rounds pin behaviour that already existed, so they were
  green when written; for each I checked the wrong implementation it fails on (an `execute` that
  ignores its cancel flag, no lower clamp, `link`, `reset`, `clear` or an own read at offset 0
  keeping the copy, `reset()` keeping the answer, the challenge or a long write, `reset()`
  forgetting the MTUs, a reported MTU ignored). PASS.

### Memory, Bounds & Secrets

No new state since the first round (two maps of at most four entries, buffers of at most 71 bytes,
one `Int`). Nothing logged, no address read (PXA5 and PTA8 pass). PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/`, `scripts/`, `.githooks/`, Gradle or manifest change. PASS.

### English-Only Policy

No accented letter in the added lines; all new text is English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `tests/invariants/src/android_tap_unlock_contract.rs:2` — the module header
  still says "amendment of 2026-12-20" and "matrix PTA1–PTA10" (carried over from the first
  round). The author left it on purpose to keep zero deleted lines in the test files; it is a
  comment, no assertion depends on it, and the appended section header names PTA11 to PTA13. Not a
  problem for this branch; it can be corrected in a later change.

Closed since the second round: finding 1 (the `reset` test now asks for offset 22 first) and
finding 2 (the wording says "four other centrals", and ADR item (14)(b) names the three ways an MTU
is forgotten).

## 5. Final Verdict

No CRITICAL, MAJOR or MINOR finding. The guarantee that nothing is signed without the owner's tap
and authentication and the fail-closed behaviour of the exchange are unchanged by this round.

**VERDICT: APPROVED**
