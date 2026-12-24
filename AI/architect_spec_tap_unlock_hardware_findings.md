# Architect Spec: Tap Unlock Findings From the First Real-Hardware Run (GitHub #913)

First run of the proximity pairing and of the tap unlock on real hardware (2026-12-23): PC on
NixOS (kernel 6.18, BlueZ 5.86, Intel adapter, soos `28bb6740`, `[proximity] tap_unlock = true`),
phone OnePlus Open CPH2551 on Android API 37 with the APK of `bd01204a` signed with the release
key. Everything worked end to end; five findings are fixed here, in two pull requests:

- **PR B, PC side** (branch `fix/tap-unlock-pc-findings`): findings 3, 4 and 5, plus the hardware
  evidence in `AI/VERIFICATION_MATRIX.md`. Matrix rows PTH1–PTH4 (evidence) and THF1–THF4.
- **PR A, Android app** (branch `fix/android-tap-unlock-findings`): findings 1 and 2 and the
  owner's steady-notification addition (section 3.6). Matrix rows THF5–THF10.

ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone" gains item (17)
(PR B) and item (18) (PR A), with the owner decisions of 2026-12-23. Walkthroughs: 476 (PR B,
merged as #914) and 479 (PR A; 477 and 478 are taken by other open pull requests).

## 1. Owner decisions of 2026-12-23 (binding)

1. The tap shows no page: only the system fingerprint sheet, through the existing
   `ProximityTapActivity` made transparent. No new activity.
2. On success: sign exactly as today, remove the notification at once, show a short confirmation
   "Unlock sent to <PC>", finish. On a failed or cancelled authentication or any error: finish
   quietly, leave the notification while a challenge is live; no error page.
3. The token resumes by itself after an app update and after a reboot when the owner's last
   choice is "on", never when it is "off", a required permission is missing, Bluetooth is off or
   the phone has no screen lock. A refused start fails quietly. A first install of this version
   has no stored choice and changes nothing until the owner toggles the token once.
4. Authorized: ONE manifest receiver for (3), and the migration of
   `android_twa_contract::test_atw2_manifest_components_are_the_shell_and_the_heartbeat`, limited
   to allowing exactly that receiver with its expected attributes. No new permission
   (`RECEIVE_BOOT_COMPLETED` is already declared), dependency or activity. The Kotlin file lists
   are unchanged; the proximity line cap is raised later by the owner (section 3.6).
5. PC side: fixed texts per class of BlueZ bond error; no false warning for the two tap keys;
   `proximity status` without root says the state is unknown.

## 2. PR B — PC side

### 2.1 Finding 3: classes of a failed bond (`soos-bluez-pairing`)

`PairingError` gains four payload-free variants; `BondFailed` keeps its text `bonding failed`
for every other error (the existing tests that name it hold):

| BlueZ error of `Pair` | Variant | Text (`Display`) |
|---|---|---|
| `org.bluez.Error.AuthenticationFailed` | `BondAuthenticationFailed` | `bonding failed: authentication failed` |
| `org.bluez.Error.ConnectionAttemptFailed` | `BondConnectionFailed` | `bonding failed: the connection attempt failed` |
| `org.bluez.Error.NotReady` | `BondNotReady` | `bonding failed: the Bluetooth adapter is not ready` |
| `org.bluez.Error.InProgress` | `BondInProgress` | `bonding failed: another pairing is already in progress` |
| any other name | `BondFailed` (unchanged) | `bonding failed` |

The mapping already in place stays first: the owner's refusal, `AuthenticationRejected`,
`AuthenticationCanceled`, `Canceled` → `Rejected`; `AlreadyExists` → `AlreadyBonded`;
`AuthenticationTimeout` → `Timeout`; no error name → `BusUnavailable`.

- New pure `pub fn bond_error(name: &str) -> PairingError` in `lib.rs` holds the whole name
  mapping; `zbus_client::bond_async` calls it for `Some(name)` (after the `state.refused` arm).
- New `pub const fn advice(self) -> Option<&'static str>` on `PairingError`: a fixed sentence
  for each of the five bond classes, `None` for the others:
  - authentication failed: "On the phone, remove any old pairing with this PC in the Bluetooth
    settings, then run `sudo soos-admin proximity pair` again and compare the code on both
    screens."
  - connection failed: "Keep the phone unlocked next to the PC with the proximity token on, then
    run `sudo soos-admin proximity pair` again."
  - not ready: "Turn Bluetooth on on the PC (`bluetoothctl power on`), wait a few seconds, then
    run `sudo soos-admin proximity pair` again."
  - in progress: "Wait for the other pairing to end, or cancel it on the phone, then run
    `sudo soos-admin proximity pair` again."
  - other (`BondFailed`): "Run `sudo soos-admin proximity pair` again with the phone unlocked next
    to the PC; if it fails again, turn Bluetooth off and on on both devices first."
- `soos-admin` (`main.rs`, `run_proximity_pair`) prints, after the existing error line, one more
  line `[HINT] <advice>` for `PairError::Bluez(e)` when `e.advice()` is `Some`. A pure
  `PairError::advice(self) -> Option<&'static str>` in `proximity_pair.rs` forwards it (testable).
- Every text and advice is a `&'static str`: no address, object path, device name or bus message
  can enter it (the variants carry no payload).

Tests (new files only): `crates/bluez-pairing/tests/bond_error_tests.rs` (THF1: each class name
gives its variant, text and advice; the existing mappings are unchanged; an unknown or empty
name gives `BondFailed` with the text `bonding failed`; no text or advice contains an address
shape, `/org/bluez`, `dev_` or a BlueZ error name); `crates/admin-cli/tests/it/proximity_findings_913_tests.rs`
(THF1: `PairError::Bluez(class).advice()` equals the crate's advice, `None` for non-bond errors).

### 2.2 Finding 4: known `[proximity]` keys (`soos-daemon`, minimal)

`KNOWN_DAEMON_KEYS` entry `"proximity"` gains `"tap_unlock"` and `"tap_unlock_user"`. The same
check over every table found one more false warning: `[pipeline.face_backoff]
password_required_vetoes` (GitHub #507) is read and applied but missing from the table; it is
added too. No other daemon change. Tests (new files only):

- `crates/daemon/tests/it/config_known_keys_913_tests.rs` (module added to
  `tests/it/main.rs`): a `daemon.toml` with every `[proximity]` key, `tap_unlock = true` and
  `tap_unlock_user = "alice"` included, loads with no `not recognized` warning and applies both.
- `tests/invariants/src/daemon_known_keys_contract.rs` (THF2, registered in `lib.rs`): parses
  `crates/daemon/src/config.rs`, takes the field names of each `*ConfigFile` struct and the entry
  of its table in `KNOWN_DAEMON_KEYS` through a fixed mapping (`""` → `DaemonConfigFile`,
  `proximity` → `ProximityConfigFile`, `hwkey`, `lost_mode`, `auth`, `presence`, `preview`,
  `peer_limits`, `socket`, `dispatcher`, `pipeline`, `pipeline.evidence`, `pipeline.rate_limit`,
  `pipeline.face_backoff`), and fails when a field the daemon reads is missing from its table or
  the table lists a key the struct does not read. It refuses any `rename`/`alias`/`flatten` in
  those structs (the field name must be the key). Out of scope, stated in the test:
  `pipeline.thresholds` (`#[serde(transparent)]` over `soos_policy::ThresholdConfigFile`) and
  `camera` (its own parser). It fails today for `proximity.tap_unlock`,
  `proximity.tap_unlock_user` and `pipeline.face_backoff.password_required_vetoes`.

### 2.3 Finding 5: `proximity status` without root (`soos-admin-cli`)

Cause: `check_dir` requires the store directory to be owned by the effective uid with mode
`0700`. Run by a user, the root-owned `0700` `/var/lib/soos/proximity` fails the owner check and
is reported `Untrusted` → `INVALID`. Fix: a pure `pub fn store_dir_verdict(owner: u32, mode: u32,
euid: u32) -> Result<(), ReadFailure>`:

- `owner == euid` and `mode & 0o7777 == 0o700` → trusted;
- `euid != 0`, `owner == 0` and `mode & 0o7777 == 0o700` → `ReadFailure::Denied` (the root-only
  store: `unknown (permission denied; run as root)`, the label the `Monitor:` line uses);
- anything else → `Untrusted` (`INVALID`): a store the daemon (root) would refuse stays INVALID
  for every caller, and a user-owned store keeps today's rules.

`check_dir` calls it after the type check (a non-directory stays `Untrusted`). Tests (same new
file `crates/admin-cli/tests/it/proximity_findings_913_tests.rs`, THF3): the three verdicts, a
root store with a loose mode is `Untrusted` for a user, the `Unreadable` label contains
`run as root` and not `INVALID`.

### 2.4 Hardware evidence (`AI/VERIFICATION_MATRIX.md`)

New rows in the tap unlock component, status "Done (owner, 2026-12-23, GitHub
#913)", covering only what the run showed:

- PTH1 pairing: `sudo soos-admin proximity pair` bonded with the six-digit numeric comparison,
  read the key and calibrated (second attempt; the first failed with `bonding failed`, finding
  3); after the daemon restart the phone went `uncertain` → `near`.
- PTH2 the tap unlock end to end: PC locked, the "Unlock <PC>?" notification appeared, a tap and
  a fingerprint unlocked the session.
- PTH3 the fingerprint prompt (`BiometricPrompt`, `BIOMETRIC_STRONG | DEVICE_CREDENTIAL`) on
  Android API 37.
- PTH4 offline: no network is involved in the tap unlock.

Not covered (stated in the "Still open" note): Android 12, 13 and 14, the StrongBox and TEE
paths, the activity notice on a second device, the shared limit, walking away, unpair.

### 2.5 Docs

`Docs/PROXIMITY_PAIRING.md` (bond error classes and advice, status without root),
`Docs/BLUEZ_PAIRING_CRATE.md` (variants, `bond_error`, `advice`), `Docs/PROXIMITY_TAP_UNLOCK.md`
section 7 (hardware run and PC findings), `Docs/DAEMON.md` or the config page if it lists the
known keys, ADR item (17), walkthrough.

## 3. PR A — Android app

### 3.1 Finding 1: the tap shows only the fingerprint sheet

`ProximityTapActivity` (same file, same name, still unexported, no filter):

- Manifest: `android:theme="@style/Theme.Soos.Tap"`, `android:excludeFromRecents="true"` (kept),
  `android:taskAffinity=""` (kept). No `noHistory`: an OEM may show the device-credential step
  in its own activity, and `noHistory` would then finish the tap activity and cancel the prompt.
- `res/values/themes.xml`: `Theme.Soos.Tap`, parent `android:Theme.Translucent.NoTitleBar`,
  `windowIsTranslucent` true, transparent `windowBackground`, `backgroundDimEnabled` false,
  `windowAnimationStyle` `@null` (no open or close animation).
- `onCreate` sets no content view. `filterTouchesWhenObscured = true` (PTA8) moves from the old
  page layout to the confirmation label; the sheet itself is system UI, which Android protects.
- The security path is byte-for-byte today's: the `CryptoObject(signer)` prompt, `sign()` only
  from `onAuthenticationSucceeded`, only the challenge live at that moment and from the same
  central (`takeIf { it.source == source }`), `tap.answer` serves it for one read, nothing logged.
- `done(text)`: for the sent outcome, the notification is already removed (`TapNotice.cancel` in
  `sign()`, unchanged); the activity shows one short line `Unlock sent to <PC>.`
  (`TapLabel.sent(origin)`, `<PC>` = `TapLabel.pcName`) as a small rounded label at the bottom of
  the transparent window, then finishes after 1.5 s. The window covers the screen for those
  1.5 s (no touch pass-through is promised; no window flag is added). `Toast` is not used (PTA8 and PXA5 forbid it). The missing-key outcome shows its
  existing fixed text the same way (the one error the owner must act on: pair again); every
  other outcome (expired, cancelled, failed authentication, signing failure, Android below 12)
  finishes at once, quietly.
- The notification keeps its content intent but is no longer auto-cancelled
  (`setAutoCancel(true)` removed): a cancelled or failed prompt leaves it while the challenge is
  live (it still times out with the challenge and the service removes it when none is left), so
  the owner can tap again. The unexpected `RuntimeException` path keeps its pinned behaviour
  (reset the exchange, remove the notification, `done(FAILED_TEXT)`), now quiet.
- JVM test (new file `ProximityResumeTest.kt`, section 3.2): `TapLabel.sent` gives
  `Unlock sent to <label>.` and the fallback `your PC`.

### 3.2 Finding 2: the token resumes by itself

- `Store.kt` (shell file, must not name the proximity token): `var token: Boolean?` — the owner's
  last choice; `null` while never set (a first install of this version).
- `ProximityActivity.kt`: the single start call site moves into
  `internal fun startToken(context: Context): Boolean` (one
  `setAction(ProximityService.ACTION_START)`, `startForegroundService` in `try`, `false` on any
  `RuntimeException`, e.g. `ForegroundServiceStartNotAllowedException`). The switch stores
  `token = true` after a successful start request.
- `ProximityService.kt`: every non-start command (the switch's Stop and the notification's Stop
  action, both `ACTION_STOP`) stores `token = false` right after the `USER_STOP` event. No
  `BOOT_COMPLETED` in the service file (PXA3), still `START_NOT_STICKY`.
- `Proximity.kt` (pure): `object TokenResume { fun wanted(action, choice, granted, bluetooth,
  screenLock): Boolean }`: true only for `android.intent.action.BOOT_COMPLETED` or
  `android.intent.action.MY_PACKAGE_REPLACED`, `choice == true`, every required permission
  granted, Bluetooth on and a secure screen lock.
- `ProximityActivity.kt`: `class ProximityResume : BroadcastReceiver()` reads the inputs
  (`ProximityPermissions.required(SDK_INT)` granted — `null` below Android 12 means not granted;
  `BluetoothManager.adapter.isEnabled`; `KeyguardManager.isDeviceSecure`; `Store.token`) and calls
  `startToken` when `TokenResume.wanted`. One attempt per broadcast, no retry, no alarm, no job:
  no loop.
- Manifest: one `<receiver android:name=".ProximityResume" android:exported="false">` with one
  `<intent-filter>` holding exactly the two actions `android.intent.action.BOOT_COMPLETED` and
  `android.intent.action.MY_PACKAGE_REPLACED`; not `directBootAware` (so `BOOT_COMPLETED`, after
  the first unlock, never `LOCKED_BOOT_COMPLETED`). The system sends both broadcasts to an
  unexported receiver (the sender is the system).
- Android start rules for a `connectedDevice` foreground service from these two broadcasts:
  - Android 12 (API 31)+: starting a foreground service from the background is refused
    (`ForegroundServiceStartNotAllowedException`) except for listed exemptions; receiving
    `ACTION_BOOT_COMPLETED`, `ACTION_LOCKED_BOOT_COMPLETED` or `ACTION_MY_PACKAGE_REPLACED` is one
    of them, for the few seconds of `onReceive`.
  - Android 13 (API 33): no change for this case; notifications may be off, the service runs
    without them (`POST_NOTIFICATIONS` stays optional).
  - Android 14 (API 34): the typed `startForeground` needs `FOREGROUND_SERVICE_CONNECTED_DEVICE`
    and one of the Bluetooth run-time permissions (`BLUETOOTH_CONNECT`/`BLUETOOTH_ADVERTISE`
    granted); a missing one throws a `SecurityException`, already handled (PXA7 stop).
  - Android 15 (API 35): a `BOOT_COMPLETED` receiver may not start a foreground service of the
    types `dataSync`, `camera`, `mediaPlayback`, `phoneCall`, `mediaProjection`, `microphone`;
    `connectedDevice` is not in that list.
  - Android 16 (API 36): no further rule for this case found; any refusal is caught.
  - Sources (checked 2026-12-23): developer.android.com "Restrictions on starting a foreground
    service from the background" (exemptions), "Foreground service types" (`connectedDevice`
    prerequisites), the Android 15 and Android 16 behavior changes, and the `<receiver>`
    manifest element (`exported`).
  - Every refusal ends in `startToken` returning `false` or in the service's existing
    `START_FAILED` stop: no crash, no retry, no loop. Nothing is logged.
- JVM test `ProximityResumeTest.kt` (new file; `ProximityTest.kt` names are pinned by PTA11):
  each condition alone blocks, both actions resume, any other action never resumes, `null`
  choice never resumes.

### 3.3 Line budget (measured on the written change)

The proximity Kotlin group (`PROXIMITY_KOTLIN_FILES`, five files) is at 1,173 lines for a cap of
1,200 (exclusive); the shell group (four files) at 389 for 400. Ledger of the change (drafted and
counted before the tests):

| File | Before | After |
|---|---|---|
| `Proximity.kt` (`TokenResume`, machine KDoc) | 108 | 115 |
| `ProximityService.kt` (owner's stop stores "off") | 450 | 451 |
| `ProximityActivity.kt` (`startToken`, `ProximityResume`) | 123 | 140 |
| `ProximityTap.kt` (`TapLabel.sent`) | 299 | 300 |
| `ProximityTapActivity.kt` (no page, label, quiet errors, no auto-cancel) | 193 | 193 |
| **Proximity group** | **1,173** | **1,199** (< 1,200) |
| `Store.kt` (shell; `token`) | 34 | 40 (shell group 395 < 400) |

Findings 1 and 2 alone fit the 1,200 cap; the steady notification (section 3.6) needs about 40
more lines, so the owner raised the cap to 1,300 (authorization of 2026-12-23).

### 3.4 Tests that bind the change (unchanged)

PTA7 (unexported, no filter), PTA8 (signing needles, `filterTouchesWhenObscured = true`, one
`.sign()`, `done(sign(` between the two callbacks, no `Toast`), PTA12 (`done(KEY_TEXT)`,
`done(FAILED_TEXT)` order in `prompt()`), PXA3 (one start call site in the proximity sources,
`startForegroundService(` and `ProximityService.ACTION_START` in `ProximityActivity.kt`, no
`BOOT_COMPLETED` in the service, the shell files never name the proximity token), PXA5 (no
`Toast`, no `SharedPreferences` in the proximity sources), ATW2 file lists and caps. The only
migrated test is ATW2 components (authorized): `receiver` is removed from the "no such element"
list and replaced by an exact check of the one receiver.

### 3.4b Documents that the resume changes

ADR 2026-12-12 "Android Proximity Token Service" item (4) ("started only by the owner's explicit
tap ... no boot start") gains amendment (12), citing owner decision (3) of 2026-12-23: the owner's
stored choice now also starts the token after an update or a reboot. PXA3 stays unedited; its
rule is replaced by the owner decision, not weakened: the new invariant THF6 pins that
`startToken(` has exactly two callers (the switch and `ProximityResume`) and that the receiver
checks the stored choice. `Docs/PROXIMITY_PAIRING.md` item 2 ("never restarted ... at boot"), the
`ProximityMachine` KDoc, the `Store.kt` KDoc (without the word `Proximity`, PXA3, and without
`enroll`/`.code`, PPF6), the comment of `scripts/android_build.sh` ("no receiver is declared") and
the manifest header comment are updated. A stop the owner did not ask for (Bluetooth off, no screen
lock, start failed) keeps the choice "on": the token resumes at the next reboot or update when the
need is met again; documented in `Docs/PROXIMITY_PAIRING.md`. ADR item (18) of the tap ADR amends
item (14)(b): the "Not unlocked: signing failed." text is no longer shown (the failure is quiet;
the phrase stays in the doc's app section, PTA13). Matrix row PTA12 text is refreshed only in its
criterion wording if needed (status and evidence unchanged).

### 3.5 New invariant rows (new module `tests/invariants/src/android_tap_findings_contract.rs`)

THF5 transparent tap activity (theme, manifest attributes, no content view before an outcome,
no `setContentView` in `onCreate`, the sent text, no auto-cancel); THF6 resume rule wiring (the
receiver checks every condition, uses `startToken`, `Store.token` written by the switch and the
service only); THF7 manifest receiver (exactly one, unexported, two actions, no `directBootAware`,
no new permission); THF8 JVM test names of `ProximityResumeTest.kt` pinned; THF9 docs, ADR item
(18), walkthrough; THF10 the steady notification (section 3.6).

### 3.6 Owner addition of 2026-12-23: one steady notification (authorized, in PR A)

Real-phone test: the PC issues a challenge every 2 s (lifetime at most 5 s); the app re-posts the
"Unlock <PC>?" notification for each and cancels it at each expiry, so the OnePlus always-on
display flashes in a loop. Required: one steady notification per PC while challenges keep
arriving, cancelled only after a grace period with no live challenge, on a successful unlock, on
service stop or when the PC changes; a tap in the grace period with no live challenge fails
quietly and leaves it.

- Pure rule in `ProximityTap.kt` (JVM-tested): `enum class TapNoticeStep { POST, KEEP, CANCEL,
  NONE }` and `class TapNoticeRule` with `GRACE_MS = 8_000` (more than the 2 s issue interval
  plus the 5 s lifetime and jitter). `at(source, until, now)`: a live challenge of the central
  `source` live until `until` posts once (`POST`) when nothing or another central's notification
  is shown, else `KEEP` (never a second `notify()` for the same PC); with no live challenge
  (`source == null`) it keeps the notification until `GRACE_MS` after the last live moment,
  then `CANCEL` once; `clear()` (success, stop, an unexpected failure) cancels once; `delay(now)`
  is the next check (the expiry while live, the end of the grace period after).
- `TapNotice` owns the rule (`val rule = TapNoticeRule()`), drops `setTimeoutAfter`, keeps a
  fixed `setWhen(0)` with `setShowWhen(false)`, `setOnlyAlertOnce(true)`, the silent
  low-importance channel and `VISIBILITY_PRIVATE`; `TapNotice.cancel` clears the rule, so the
  success path of `sign()` (unchanged) and the unexpected-failure path of `prompt()` reset it.
- `ProximityService.tapChanged()` asks the rule (`clear()` when the service is stopped) and
  posts, cancels or re-checks after `rule.delay(now)`.
- The tap still signs only the challenge live at the moment of the successful authentication
  (`takeIf { it.source == source }` unchanged); in the grace period `onCreate` finds no live
  challenge and finishes quietly, leaving the notification.
- Owner authorizations of 2026-12-23 (given directly): (1) migrate PTA8: replace the needles
  `if (live == null || machine.state == ProximityState.STOPPED) return TapNotice.cancel(this)`,
  `main.postDelayed(tapExpiry, live.expiresAt - now)` and `.setTimeoutAfter(remainingMs)` with
  needles of the rule, keeping every other PTA8 needle; (2) raise `MAX_PROXIMITY_KOTLIN_LINES`
  from 1,200 to 1,300 (only the constant and its comment). Recorded in ADR item (18).
- JVM sequence tests (new file `TapNoticeRuleTest.kt`): challenges every 2 s for a minute give
  exactly one `POST` and no `CANCEL`; then 9 s without a live challenge give exactly one
  `CANCEL`; then a new challenge gives exactly one `POST`; another central re-posts; `clear()`
  cancels once.

## 4. Security invariants touched

- Signing rules of `Docs/PROXIMITY_TAP_UNLOCK.md` section 3: unchanged code path.
- The resume never starts the token against the owner's choice; it needs every condition the
  switch needs. The stored choice is a boolean in the app's private preferences (no backup:
  `allowBackup=false`, data extraction excludes everything).
- No logging, no address, no key or challenge in any new text.
- PC side: no address, path or bus message in any new text; the status fix never turns a store
  the daemon refuses into "unknown" for root, and never into "paired".
