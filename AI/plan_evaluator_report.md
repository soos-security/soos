# Plan Evaluation Report
- **Date**: 2026-12-23
- **Issue**: Tap unlock findings from the first real-hardware run (GitHub #913), spec `AI/architect_spec_tap_unlock_hardware_findings.md`
- **Branch**: `fix/tap-unlock-pc-findings` (PR B) and `fix/android-tap-unlock-findings` (PR A)
- **Base commit**: `bd01204a`

## 1. Coverage Matrix
| Acceptance line / TDD test | Spec element | Status |
|---|---|---|
| Finding 3: per-class bond errors, fixed texts, advice (THF1) | §2.1 `bond_error`, four variants, `advice`, `[HINT]` line in `main.rs` | Mapped |
| Finding 4: no false warning for `tap_unlock`, `tap_unlock_user` (THF2) | §2.2 `KNOWN_DAEMON_KEYS` plus the `daemon_known_keys_contract` invariant | Mapped (also fixes `password_required_vetoes`) |
| Finding 5: `proximity status` without root (THF3) | §2.3 `store_dir_verdict` | Mapped |
| Hardware evidence PTH1–PTH4 | §2.4 | Mapped |
| Finding 1: fingerprint sheet only (THF5) | §3.1 | Mapped. Android behaviour findings 3, 4 and 6 |
| Finding 2: auto-resume after update and boot (THF6, THF7, THF8) | §3.2 | Mapped. ADR and docs gap: finding 2 |
| Docs, ADR, walkthroughs (THF9, PR B docs) | §2.5, §3.5 | Partly mapped: findings 2 and 5 |
| ATW2 components migration (one receiver) | §3.4 | Mapped, the only test migration |
| Line caps unchanged | §3.3 | **Not demonstrated** (finding 1) |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Proximity Kotlin group 1,173 lines, cap < 1,200 | `wc -l` of the 5 files; `android_twa_contract.rs:91` | 108+450+123+299+193 = 1,173; `MAX_PROXIMITY_KOTLIN_LINES = 1_200` | Yes |
| Shell group 389, cap < 400 | `KOTLIN_FILES`, `:76` | 31+165+159+34 = 389 | Yes |
| `RECEIVE_BOOT_COMPLETED` already declared | `AndroidManifest.xml` | declared (heartbeat persisted job) | Yes |
| ATW2 forbids `<receiver>` | `android_twa_contract.rs` components test | `for tag in ["receiver", ...]` | Yes (migration needed) |
| PXA3: one `setAction(ProximityService.ACTION_START)`, no `BOOT_COMPLETED` in the service, shell files never contain `Proximity` | `android_proximity_contract.rs:192-268` | as cited (case-sensitive `Proximity`) | Yes |
| PXA5 forbids `Toast`, `SharedPreferences`, `Log.`, `.address` in the proximity sources | `:385-423` | as cited | Yes |
| PTA8 / PTA12 needles (`filterTouchesWhenObscured = true`, `done(sign(` x1, `done(KEY_TEXT)`, `done(FAILED_TEXT)` order in `prompt()`) | `android_tap_unlock_contract.rs` | as cited | Yes |
| `filterTouchesWhenObscured` "stays" on `window.decorView` | `ProximityTapActivity.kt:44` | it is set on the `LinearLayout`, not the decor view | No (finding 6) |
| `setAutoCancel(true)` on the tap notice | `ProximityTapActivity.kt:180` | present | Yes |
| Service: non-start command → `USER_STOP` | `ProximityService.kt:80` | `if (intent?.action == ACTION_START) start() else handle(ProximityEvent.USER_STOP)` | Yes |
| `start()` calls `enterForeground()` before any check | `ProximityService.kt:106-122` | yes, so a refused resume cannot cause a "did not call startForeground" crash | Yes |
| Bond mapping order (`state.refused` first, REJECTED_ERRORS, AlreadyExists, AuthenticationTimeout) | `zbus_client.rs:518-523` | as cited | Yes |
| `NotReady` already maps to `AdapterOff` for adapter calls | `zbus_client.rs:190` | yes; the bond path gets its own `BondNotReady` | Consistent |
| `PairingError`, `PairError` are `Copy` (needed by `const fn advice(self)`) | `lib.rs`, `proximity_pair.rs:96` | `Clone, Copy` | Yes |
| `KNOWN_DAEMON_KEYS` misses `tap_unlock`, `tap_unlock_user`, `password_required_vetoes` | `config.rs:529-665`, `:759-770`, `:1198-1205` | missing; the struct fields exist | Yes |
| No `rename`/`alias`/`flatten` in the `*ConfigFile` structs; `thresholds` is `transparent` | `config.rs` `#[serde(` grep | only `default`, `deny_unknown_fields`, `transparent` (l.1184) | Yes |
| `check_dir` requires owner == euid and mode 0700 | `admin-cli/src/proximity.rs:293-337` | `trusted()` as cited; type check first | Yes |
| ADR (16) is the last item of the tap ADR; next walkthrough 476 | `AI/DECISIONS.md:322`, `AI/walkthroughs/` | (16) last; 475 last | Yes |
| targetSdk / minSdk | `android/app/build.gradle.kts` | 36 / 29 | (Android 15 BOOT rule applies) |

## 3. Pillar Analysis
### Pillar 1: architecture and threat model
- Scenario: the token now starts with no owner action (boot, update). ADR 2026-12-12 "Android Proximity Token Service" item (4) says "started only by the owner's explicit tap ... no boot start ... nothing else starts". `Docs/PROXIMITY_PAIRING.md` item 2 says "never restarted by the system (`START_NOT_STICKY`) or at boot". The `ProximityMachine` KDoc says "only the user starts it". The plan amends only the tap ADR, so the decision register would contradict the code: **FINDING (MAJOR, 2)**.
- The resume needs the stored "on", every permission, Bluetooth and a secure lock. The receiver is unexported and the system is the sender. No new attack surface: another app cannot send `BOOT_COMPLETED` or `MY_PACKAGE_REPLACED` (protected broadcasts) and cannot reach an unexported receiver. PASS.
- PC side: the texts are `&'static str`, the variants carry no payload, the status fix never upgrades a refused store. PASS.

### Pillar 2: PAM deadline and concurrency
- Not touched (no PAM, daemon dispatcher or IPC change; the daemon change is a key list). PASS.

### Pillar 3: panic safety and fail-closed
- `startToken` catches `RuntimeException` (covers `ForegroundServiceStartNotAllowedException`, `SecurityException`). The service enters the foreground first, then stops on any failure. Every refused resume ends quietly, with no retry or loop. PASS.
- Tap path: `sign()` still runs only in `onAuthenticationSucceeded` and only over the live challenge of the same central. The quiet failures change only what is shown. PASS.
- Scenario: with `noHistory="true"`, an OEM that shows the device-credential step in its own activity stops the tap activity. `onDestroy` then cancels the prompt. This fails closed but breaks the PIN path, and `noHistory` adds nothing that `finish()` and `excludeFromRecents` do not already give: **FINDING (MINOR, 3)**.

### Pillar 4: dependencies
- No new dependency, permission or activity. A theme is added to the existing `themes.xml`. PASS.

### Pillar 5: data confidentiality
- The stored choice is one boolean in the private preferences (`allowBackup=false`, extraction excludes everything). The sent label uses the `TapLabel` regex-sanitised host label. Nothing is logged. PASS.
- Scenario: the stop paths. A Bluetooth-off, no-screen-lock or start-failed stop leaves the choice "on". The switch then shows "Off: ..." and a Start button, and the owner cannot record "off" without starting the token first. After a reboot with Bluetooth on, the token resumes although the last screen said "Off". This follows decision (3) to the letter but surprises the owner: **FINDING (MINOR, 7)**.

### Pillar 6: test integrity
- The only migration is ATW2 components (authorized). Every other needle was checked against the planned change, see section 2. They hold, with these traps: PTA13 needs `Not unlocked: signing failed.` in the "### The app" section of `Docs/PROXIMITY_TAP_UNLOCK.md`, while the plan makes that outcome quiet. PTA10 needs "Hardware validation" and "activity notice" in section 6. PXA3 is case-sensitive on `Proximity` in `Store.kt`. PPF6 forbids `enroll` and `.code` in `Store.kt`. Findings 5 and 8.
- PXA3's assertion "one start call site (the switch)" stays textually true. The single `setAction(...ACTION_START)` moves into `startToken`, which now has two callers. The guard keeps its letter, but by indirection it no longer pins "only the switch": **part of FINDING 2** (THF6 must pin the exact callers).
- Line caps: **FINDING (MAJOR, 1)**.
- Test power: the THF2 invariant fails today (three missing keys). The `TokenResume` JVM test with `null` choice catches the `choice != false` error. The THF3 tests cover root-owned 0700 vs a loose mode. Adequate.

## 4. Findings
- **[MAJOR] 1. The line budget is not shown to fit and probably does not.** The proximity group has 26 lines of headroom (1,173 → max 1,199). A realistic estimate of the planned additions:
  - `TokenResume` with KDoc: about 10 lines.
  - `ProximityResume` receiver with KDoc and imports (`BroadcastReceiver`, `Context`, `KeyguardManager`): about 20 lines.
  - `startToken` with KDoc, net of the simplified `start()`: about 8 lines.
  - Service `token = false`: 2 to 3 lines.
  - `TapLabel.sent`: about 2 lines.
  - Tap activity, net: about +8 lines. The bottom label adds a `TextView`, a rounded `GradientDrawable`, gravity, `FLAG_NOT_TOUCHABLE` and imports; removing the `LinearLayout` block saves about 10.

  Total: about +50, roughly double the headroom. "Stop and report" is not a plan: a cap raise would need a new owner decision. Required: a per-file line ledger in the spec that sums to ≤ +26, and named savings (for example, drop the separate `startToken` KDoc, share the permission/Bluetooth/lock check between the switch and the receiver, build the label in fewer lines) before Phase 2. Otherwise get the owner's decision on the cap now.
- **[MAJOR] 2. The plan reverses ADR 2026-12-12 "Android Proximity Token Service" item (4) without amending it.** Item (4) says "started only by the owner's explicit tap", "no boot start" and "nothing else starts". The same rule is in `Docs/PROXIMITY_PAIRING.md` item 2 ("never restarted ... at boot"), in the `ProximityMachine` KDoc in `Proximity.kt`, and in the intent stated in the PXA3 doc comment. Required changes:
  - (a) Add an amendment item (12) to that ADR, citing owner decision (3) of 2026-12-23: the resume rule, the conditions, no `directBootAware`, no retry.
  - (b) Update the pairing doc sentence and the machine KDoc. The resume reuses `USER_START`, which is acceptable only if documented as "the owner's stored choice".
  - (c) Pin in THF6 that `startToken(` has exactly two callers, the switch and `ProximityResume.onReceive`. Otherwise PXA3's single-call-site guard no longer means "only the owner's choice starts it".
  - (d) State in the spec that PXA3 stays unedited and that its stated rule is superseded by the owner decision, not weakened.
- **[MINOR] 3. Drop `android:noHistory="true"` or justify it.** It gains nothing over `finish()` and `excludeFromRecents`. If an OEM credential screen or a screen-off stops the activity, it finishes the activity, and `onDestroy` cancels the prompt. AOSP Android 12+ shows the credential step inside SystemUI, so the risk is OEM-only, but the owner's phone is an OEM build (OnePlus).
- **[MINOR] 4. The "ignores touches (`FLAG_NOT_TOUCHABLE`)" claim is wrong on Android 12+.** The untrusted-touch occlusion rule blocks touches that pass through a not-touchable, non-zero-alpha window of another uid. For 1.5 s the app below gets no touches either way. This is harmless, but the spec should say "the label never takes input" and not promise pass-through. The flag can be dropped to save lines.
- **[MINOR] 5. Doc and ADR needles the plan does not mention.** Keep `Not unlocked: signing failed.`, `reads empty at every offset`, `onMtuChanged`, `at most four centrals`, `set a screen lock` and `PTA1–PTA13` in the "### The app" section, for example by stating that the failure text is no longer shown (PTA13). Keep "Hardware validation" and "activity notice" in section 6 (PTA10). ADR item (18) must say that it amends (14)(b), which promised "shows 'Not unlocked: signing failed.'". The matrix row PTA12 text should be refreshed (its `| PTA12 |` count stays 1).
- **[MINOR] 6. Fact error.** `filterTouchesWhenObscured = true` is set today on the `LinearLayout`, not on `window.decorView`. Moving it keeps the PTA8 needle, but with no content view it protects no input of the app; the guard is BiometricPrompt's own system window. State that in the spec, not "stays".
- **[MINOR] 7. A stop that is not the owner's keeps the choice "on".** After a Bluetooth-off, no-screen-lock or start-failed stop, the switch shows "Off" with only a Start button, and after a reboot the token resumes. Document this in the app section and ADR item (18), or make the switch's "Off" text say that it resumes after a restart.
- **[MINOR] 8. Hygiene for the shell group.**
  - `Store.kt` KDoc ("Nothing else") must be updated without a capital `Proximity` (PXA3 is case-sensitive) and without `enroll` or `.code` (PPF6). Budget: 389 + about 6 ≤ 399. OK.
  - The comment at `scripts/android_build.sh:58` ("no receiver is declared") becomes false and must be updated.
  - The manifest header comment should name the receiver.
- **[MINOR] 9. The spec's test file names differ from the files already in the worktree.** The worktree has `crates/admin-cli/tests/it/proximity_findings_913_tests.rs` and `crates/daemon/tests/it/config_known_keys_913_tests.rs`; the spec names `proximity_pair_advice_tests.rs`, `proximity_status_root_store_tests.rs` and `config_proximity_known_keys_tests.rs`. Align the spec and the matrix evidence column with the real names.
- **[INFO]** These Android facts checked out:
  - The two broadcasts reach an unexported receiver (system sender).
  - The FGS-from-background exemption covers `BOOT_COMPLETED` and `MY_PACKAGE_REPLACED`.
  - Android 14 `connectedDevice` needs `BLUETOOTH_CONNECT` or `BLUETOOTH_ADVERTISE`.
  - Android 15's BOOT list excludes `connectedDevice` (it applies: targetSdk 36).
  - A translucent activity can host the framework `BiometricPrompt`.
  - `setAutoCancel` removal is safe: `sign()` cancels on success, and the service cancels with the challenge.
  - The PC-side changes break no existing test: PXY20 tempdir cases stay `Invalid`, and the `BondFailed` text is unchanged.

## 5. Re-evaluation of the revised spec (2026-12-23, second pass)

Scope: the revised sections 3.1, 3.3, 3.4b, 3.6 and the PR B file names, plus the drafted Kotlin
under the architect's scratchpad (`tap-findings/kt/`), diffed against `bd01204a`.

| Finding | Resolution | Status |
|---|---|---|
| 1 line budget | Measured: 115+451+140+300+193 = **1,199** (< 1,200); `Store.kt` 40 → shell 395 (< 400) | Resolved (zero headroom left, stated in 3.3) |
| 2 ADR 2026-12-12 item (4) | Amendment (12), pairing doc, machine KDoc, THF6 pins exactly two `startToken(` callers; PXA3 unedited | Resolved |
| 3 `noHistory` | Dropped | Resolved |
| 4 `FLAG_NOT_TOUCHABLE` | Dropped; no pass-through promised | Resolved |
| 5 doc needles | PTA13 phrase kept in the app section; ADR (18) amends (14)(b) | Resolved |
| 6 `filterTouchesWhenObscured` | Moves to the confirmation label, stated honestly | Resolved |
| 7 non-owner stop keeps "on" | Documented in `Docs/PROXIMITY_PAIRING.md` | Resolved |
| 8 shell hygiene | `Store.kt` KDoc has no `Proximity`, `enroll` or `.code`; build-script and manifest comments listed | Resolved |
| 9 file names | Spec names `proximity_findings_913_tests.rs`, `config_known_keys_913_tests.rs` (exist) | Resolved |

Needles re-checked on the drafted Kotlin:
- PTA7 (service needles untouched; the manifest is unchanged for the activity filter and export).
- PTA8: `filterTouchesWhenObscured = true`, `.sign()` x1, `done(sign(` x1 and before
  `onAuthenticationError`, `val signer = result.cryptoObject?.signature ?: return done(FAILED_TEXT)`,
  `?.takeIf { it.source == source } ?: return EXPIRED_TEXT`, no `Toast`, `Log`, `setNegativeButton`.
- PTA12: the `prompt()` order is intact (only `status.text = title` removed).
- PTA11: the pinned files are untouched.
- PXA3: one `setAction(ProximityService.ACTION_START)` (in `startToken`); `startForegroundService(`,
  `ACTION_START`, `ACTION_STOP`, `filterTouchesWhenObscured = true` in `ProximityActivity.kt`; no
  `BOOT_COMPLETED` in the service; no `Proximity` in `Store.kt`.
- PXA4: `getKey(` 1, `PrivateKey` 2.
- PXA5: no `Toast`, `Log.`, `SharedPreferences`, `.private` in the proximity sources.
- PPF6: none of the forbidden words in `Store.kt`.
- ATW2: the file lists are unchanged and the caps hold.
- Section 3.6 (the steady notification) is correctly declared BLOCKED: it would change the meaning of
  PTA8's pinned notification needles and exceed the cap, so it needs the owner first.

Remaining observations (non-blocking):
- **[MINOR] a.** The proximity group is full (1,199/1,200). Any review follow-up in PR A that adds a
  line needs an owner cap decision. The developer must keep the drafted counts exactly.
- **[MINOR] b.** `ProximityService.onStartCommand` writes `token = false` after `handle(USER_STOP)`
  (`.also`). The spec says "before"; it is harmless (same thread, no read in between), but align the spec
  or the code. The comment "is his choice too" should be gender-neutral ("the owner's choice").

## 6. Verdict
VALIDATION_VERDICT: APPROVED

First pass (REVISION_REQUIRED) findings 1 to 9 are resolved by the revised spec. PR B and PR A
(without section 3.6) may proceed to Phase 2; section 3.6 stays out until the owner decides on the
PTA8 needle migration and the cap.
