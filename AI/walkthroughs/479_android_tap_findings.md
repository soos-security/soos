# Walkthrough 479 — Tap unlock hardware run: the phone findings

- **Date**: 2026-12-24
- **Issue**: GitHub #913 (findings 1 and 2, and the owner's steady-notification addition; the PC
  findings 3, 4 and 5 were merged as #914, walkthrough 476) — **Branch**:
  `fix/android-tap-unlock-findings`
- **ADR**: 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone", item (18);
  2026-12-12 "Android Proximity Token Service", amendment (12)
- **Spec**: `AI/architect_spec_tap_unlock_hardware_findings.md` (sections 1, 3 and 4)
- **Matrix criteria**: THF5–THF10

## 1. What the owner saw

During the first real-hardware run (2026-12-23, walkthrough 476, OnePlus Open on Android API 37)
the tap unlock worked, but the phone side had two findings, and the owner added a third request:

1. A tap on **Unlock** opened `ProximityTapActivity`, a bare page that only hosted the
   fingerprint prompt, and nothing said the unlock was sent.
2. Installing a new APK killed the app and the foreground service was not started again: the PC
   found no phone and the tap unlock stopped silently until the owner turned the token on by hand.
   The same is expected after a reboot.
3. The owner also saw, on the real phone, that the PC writes a challenge about every 2 s, each living at most 5 s. The app posted the
   "Unlock <PC>?" notification for each challenge and cancelled it at each expiry, so the
   always-on display flashed in a loop.

## 2. Finding 1: only the fingerprint sheet

- `ProximityTapActivity` keeps its name, stays unexported with no filter, and now uses
  `Theme.Soos.Tap` (`res/values/themes.xml`): parent `android:Theme.Translucent.NoTitleBar`,
  translucent, transparent background, no dim, no window animation. `onCreate` sets no content
  view, so only the system `BiometricPrompt` sheet shows. No `noHistory`: an OEM may run the
  device-credential step in its own activity, and `noHistory` would then finish the tap activity
  and cancel the prompt.
- The signing path is byte-for-byte the old one: the `CryptoObject(signer)` prompt, `sign()`
  only from `onAuthenticationSucceeded`, only the challenge live at that moment and from the same
  central, one-read answer, nothing logged.
- `done(outcome)`: on success, `sign()` has already removed the notification; the activity adds a
  small rounded label "Unlock sent to <PC name>." (`TapLabel.sent`, with
  `filterTouchesWhenObscured = true`) at the bottom of the screen and finishes after 1.5 s. The
  missing-key outcome, the one the owner must act on (pair again), shows its existing text the
  same way. Every other outcome (cancelled or failed authentication, expired challenge, Android
  below 12, an unexpected Keystore failure) finishes at once, quietly. The old "Not unlocked:
  signing failed." text is gone (ADR item (18) amends item (14)(b)).
- The notification is no longer auto-cancelled, so after a cancelled prompt it stays and the
  owner can tap again while a challenge is live.

## 3. Finding 2: the token resumes by itself

- `Store.token: Boolean?` keeps the owner's last choice: `true` after a successful start from the
  switch, `false` when the service receives the owner's Stop (switch or notification action),
  `null` on a first install of this version.
- The single start call moves into `startToken(context)`, which returns `false` when Android
  refuses the start (`ForegroundServiceStartNotAllowedException`, `SecurityException`): no crash,
  no retry.
- `ProximityResume`, one unexported receiver for `BOOT_COMPLETED` and `MY_PACKAGE_REPLACED`,
  reads the permissions, the Bluetooth adapter, `KeyguardManager.isDeviceSecure` and the stored
  choice, and calls `startToken` once when the pure `TokenResume.wanted` agrees. Android 12+
  allows a foreground service start from these two broadcasts, and Android 15's boot
  restrictions do not cover the `connectedDevice` type.
- A stop the owner did not ask for (Bluetooth off, no screen lock, a refused start) keeps the
  choice `true`: the token comes back at the next update or reboot once the need is met.

## 4. Owner addition: one steady notification per PC

- The pure `TapNoticeRule` in `ProximityTap.kt` decides `POST`, `KEEP`, `CANCEL` or `NONE` for
  each change. It posts once per PC, never again while that PC's challenges keep coming, and
  cancels once after `GRACE_MS = 8_000` with no live challenge (more than the 2 s interval plus the
  5 s lifetime), on success, on stop, or when another PC's challenge replaces it. `delay(now)`
  gives the next check: the expiry while a challenge is live, then the end of the grace period.
- `TapNotice` owns the rule, drops `setTimeoutAfter`, and shows no time (`setWhen(0)`,
  `setShowWhen(false)`). `ProximityService.tapChanged()` asks the rule and posts, cancels or
  re-checks.
- A tap during the grace period finds no live challenge and finishes quietly; the notification
  stays until the grace period ends.
- After the candid review: the rule lives in memory and the notification has no timeout any
  more, so a notification left by a killed or crashed process would stay. A tap with no live
  challenge now removes it when the rule of the current process shows nothing
  (`TapNoticeRule.showing`). A notification the owner swipes away comes back only after a pause
  of the challenges of at least the grace period; a delete intent would need a second receiver,
  so this limit is documented instead.

## 5. Tests and checks

- New: `TapNoticeRuleTest.kt` (6 JVM sequence tests, among them a challenge every 2 s for a
  minute giving exactly one post and no cancel, then 9 s of silence giving one cancel, then a new
  challenge giving one post), `ProximityResumeTest.kt` (5 JVM tests), and the invariant module
  `tests/invariants/src/android_tap_findings_contract.rs` (THF5–THF10).
- Owner-authorized migrations (2026-12-23, recorded in ADR item (18)): ATW2 allows exactly the
  one receiver; in PTA8 three needles of the old notification timing are replaced by needles of
  the rule, every other needle kept; `MAX_PROXIMITY_KOTLIN_LINES` goes from 1,200 to 1,300 (the
  proximity group is about 1,245 lines). No other existing test was edited.
- `scripts/android_build.sh`: build, 91 JVM tests (7 suites, 0 failures) and lint (0 errors;
  the 11 warnings are older and in files this change does not touch).

## 6. What only the phone can confirm

After installing the APK built from `main`: the tap shows only the fingerprint sheet; success
shows "Unlock sent to <PC name>." and removes the notification; a cancelled prompt leaves no page
and keeps the notification; the notification stays steady (no flashing always-on display) while
the PC is locked and the phone near, and disappears about 8 s after the challenges stop; the token
comes back on by itself after an app update and after a reboot (once the phone is unlocked) when
it was on, and stays off when the owner had turned it off.

## 7. Docs

`Docs/PROXIMITY_TAP_UNLOCK.md` "The app" (the steady notification, only the fingerprint sheet),
`Docs/PROXIMITY_PAIRING.md` item 2 (the resume), ADR items (18) and (12), the spec, matrix rows
THF5–THF10.
