# Candid Review Report

- **Date**: 2026-12-24
- **Target Branch**: `fix/android-tap-unlock-findings`
- **Base (merge-base)**: `d8d2f6f7`
- **Reviewed-Diff-Fingerprint**: `10a8177c15bbf8cb5549355ac17a71fca85379d9c5cffa1c54384764307a1bf4`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_tap_unlock_hardware_findings.md`, `AI/walkthroughs/479_android_tap_findings.md`,
  `Docs/PROXIMITY_PAIRING.md`, `Docs/PROXIMITY_TAP_UNLOCK.md`, `android/app/src/main/AndroidManifest.xml`,
  `android/app/src/main/java/org/soos/remote/Proximity.kt`, `.../ProximityActivity.kt`,
  `.../ProximityService.kt`, `.../ProximityTap.kt`, `.../ProximityTapActivity.kt`, `.../Store.kt`,
  `android/app/src/main/res/values/themes.xml`,
  `android/app/src/test/java/org/soos/remote/ProximityResumeTest.kt`,
  `android/app/src/test/java/org/soos/remote/TapNoticeRuleTest.kt`, `scripts/android_build.sh`,
  `tests/invariants/src/android_tap_findings_contract.rs`,
  `tests/invariants/src/android_tap_unlock_contract.rs`, `tests/invariants/src/android_twa_contract.rs`,
  `tests/invariants/src/lib.rs`

## 1. Executive Summary

Phone side of the tap unlock hardware findings (GitHub #913, PR #918), rebased from base `ee8c17b3`
onto `d8d2f6f7` (PR #906 merged in between; #906 touched only `AI/DECISIONS.md` and
`AI/VERIFICATION_MATRIX.md` among the files of this diff, and the rebase is clean). The change makes
`ProximityTapActivity` transparent with quiet failure handling, adds the owner-choice token resume
receiver (`ProximityResume`, `TokenResume`, `Store.token`), and replaces the per-challenge tap
notification with the steady `TapNoticeRule` (one post per central, 8 s grace, cleanup through
`showing`). The signing path is unchanged: a signature is made only in `onAuthenticationSucceeded`,
over the challenge that is live at that moment, from the same central, read once. Test edits stay
within the three owner authorizations of 2026-12-23. No CRITICAL or MAJOR finding.

## 2. Test Changes

Mechanical listing (`grep` over `target/candid_diff.patch`):

- Test files touched: `ProximityResumeTest.kt` (new), `TapNoticeRuleTest.kt` (new),
  `android_tap_findings_contract.rs` (new), `android_tap_unlock_contract.rs`, `android_twa_contract.rs`,
  `lib.rs` (new module registered).
- Removed or changed assertions:
  - `android_tap_unlock_contract.rs` PTA8: needle `.setTimeoutAfter(remainingMs)` replaced by
    `.setShowWhen(false)`; the two `assert!(service.contains(...))` needles
    (`if (live == null || machine.state == ProximityState.STOPPED) return TapNotice.cancel(this)`,
    `main.postDelayed(tapExpiry, live.expiresAt - now)`) replaced by three needles of the new rule
    plus a `GRACE_MS = 8_000L` needle. Every other PTA8 needle (crypto object, `onAuthenticationSucceeded`
    only, same-central live check, `FLAG_IMMUTABLE`, `IMPORTANCE_LOW`, `VISIBILITY_PRIVATE`, forbidden
    list) is kept. Authorization (b). The new needles are stricter about the shape of the rule.
  - `android_twa_contract.rs` ATW2: `receiver` removed from the "no such element" list and replaced by
    an exact check: one `<receiver>`, name `.ProximityResume`, `exported="false"`, exactly two
    `<action>` entries, `BOOT_COMPLETED` and `MY_PACKAGE_REPLACED`. Authorization (a).
  - `MAX_PROXIMITY_KOTLIN_LINES` 1,200 → 1,300, constant and comment only. Authorization (c).
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none. Inline `mod tests` changes: none.

No other existing test is modified.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **Signing rules**: `prompt()` still builds `BiometricPrompt` with the Keystore signer as
  `CryptoObject`; `sign()` runs only from `onAuthenticationSucceeded`, takes `tap.live(now)` once,
  requires `it.source == source`, and returns EXPIRED otherwise. `onAuthenticationError` now only
  `finish()`es. The transparent theme and the removed status view do not touch this path. PASS.
- **Stale notification after a process death**: a fresh process has an empty `tap` and a fresh
  `TapNotice.rule` (`showing == false`), so `stale()` cancels the orphan notification. When the
  service is alive and in its grace period, `showing` is true and the notification is kept. PASS.
- **TapNoticeRule**: checked the challenge every 2 s for 60 s case (one POST, no CANCEL), the expiry
  then grace case (KEEP until `lastLive + 8000`, CANCEL at exactly 8000 ms, then NONE), a different
  central (re-POST), and `clear()` idempotence. `delay()` is always >= 1 ms, so a busy loop on
  `postDelayed` cannot happen. A double `clear()` (rule CANCEL followed by `TapNotice.cancel` calling
  `rule.clear()`) returns NONE, so nothing is cancelled twice. `tearDown()` still cancels on any stop.
  PASS.
- **Token resume**: `TokenResume.wanted` needs one of the two actions, `choice == true` (so `null`,
  meaning no stored choice, never resumes), every runtime permission, Bluetooth on and a secure lock.
  `Store.token` becomes `true` only after `startForegroundService` succeeds from the switch, and
  becomes `false` on any `onStartCommand` that is not `ACTION_START` (the switch's stop, the ongoing
  notification's stop). With `START_NOT_STICKY` there is no null-intent redelivery that could clear
  it by accident. Automatic stops (Bluetooth off, `NO_SCREEN_LOCK`, `START_FAILED`) keep the choice,
  and the gate checks those conditions again on resume. A refused start returns `false` and does
  nothing more (the `ForegroundServiceStartNotAllowedException` is a `RuntimeException`). PASS.
- **Platform**: `BOOT_COMPLETED` comes after the user unlocks, so the credential-encrypted
  `SharedPreferences` can be read. `connectedDevice` is not one of the foreground-service types that
  Android 15 blocks from `BOOT_COMPLETED`. Both broadcasts reach a non-exported receiver because the
  system sends them. PASS.

### PAM Concurrency & Deadlines
- No change under `crates/pam` or any Rust production crate. N/A, PASS.

### Panic Safety & Fail-Closed
- Every error path signs nothing: `GeneralSecurityException` → KEY line, `RuntimeException` → reset
  of the exchange and the notification, then a quiet finish, a null crypto object → quiet finish.
  `ProximityResume.onReceive` uses null-safe system-service lookups. Adapter `isEnabled` needs no
  runtime permission on Android 12+, and below 12 `required()` gives no permission, so the receiver
  stays quiet. Nothing turns a failure into a sent answer. PASS.

### Test Integrity & Anti-Weakening
- `ProximityResumeTest` turns off each condition alone and checks lookalike actions
  (`LOCKED_BOOT_COMPLETED`, `PACKAGE_REPLACED`, a lowercase variant, the app's own START action).
  A wrong implementation that resumed on `null` or on any action would fail it.
  `TapNoticeRuleTest` pins the 8 s edge exactly (12,999 KEEP, 13,000 CANCEL). The contract file THF5–THF9
  pins the theme, the one `startToken` with two callers, and the receiver. PASS.

### Memory, Bounds & Secrets
- Nothing is logged. The only new stored value is one boolean in the app's private preferences. The
  notification stays `VISIBILITY_PRIVATE` and silent, and its intent stays immutable. No key material
  leaves the Keystore. PASS.

### Supply Chain & Automation
- `scripts/android_build.sh`: only a comment changes (why `RECEIVE_BOOT_COMPLETED` exists). The
  permission allow-list is unchanged (no new permission). No dependency changes. PASS.

### English-Only Policy
- All code, comments, docs and test names are in English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `android/app/src/main/java/org/soos/remote/ProximityTapActivity.kt` (`TapNotice.show`):
  when notifications are off, `show` returns early but `TapNoticeRule` already counts the notice as
  shown. This has no effect on security: the only result is a later NONE/CANCEL on a notification that
  does not exist. If wanted, check `areNotificationsEnabled()` before asking the rule.
- **[SUGGESTION]** `android/app/src/main/java/org/soos/remote/Store.kt` (`token`): installs that update
  from a version without `Store.token` resume nothing on that first update. This is documented in
  `Docs/PROXIMITY_PAIRING.md` and the walkthrough. Keep it in the release note so the owner turns the
  token on once after installing this APK.

## 5. Final Verdict

**VERDICT: APPROVED**
