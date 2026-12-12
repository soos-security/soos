# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `feat/android-proximity-service`
- **Base (merge-base)**: `bc7ba45d`
- **Reviewed-Diff-Fingerprint**: `72592d0510724b0112c4c468dbf364f10b95ff249ea8d422e14c4bd6b0128a39`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_android_proximity_service.md`, `AI/walkthroughs/412_android_proximity_service.md`, `Docs/PROXIMITY_PAIRING.md`, `Docs/REMOTE_COMPANION.md`, `android/app/src/main/AndroidManifest.xml`, `android/app/src/main/java/org/soos/remote/Proximity.kt`, `android/app/src/main/java/org/soos/remote/ProximityActivity.kt`, `android/app/src/main/java/org/soos/remote/ProximityService.kt`, `android/app/src/main/res/values/strings.xml`, `android/app/src/main/res/xml/shortcuts.xml`, `android/app/src/test/java/org/soos/remote/ProximityTest.kt`, `scripts/android_build.sh`, `tests/invariants/src/android_proximity_contract.rs`, `tests/invariants/src/android_twa_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

The diff adds the phone side of GitHub #682: an opt-in foreground service that acts as a proximity token.
- **Service**: a non-exported `connectedDevice` foreground service.
  - It advertises the soos proximity service UUID.
  - It serves the 65-byte SEC1 public point of an AndroidKeyStore P-256 signing key.
  - The point comes from one read-only characteristic protected by `PERMISSION_READ_ENCRYPTED_MITM`.
- **Switch**: a non-exported activity, reached through a static launcher shortcut and through the notification.
- **Pure logic**: a pure `Proximity.kt` with JVM tests.
- **Permissions**: four approved manifest permissions, mirrored in the APK allowlist.
- **Invariants**: PXA1 to PXA6.

No Rust production code changes.

**Result**: no CRITICAL or MAJOR defect. Two MINOR robustness points and two suggestions are listed in section 4.

**Compile status**: the Kotlin was not compiled on this host, because there is no SDK. Instead I read it line by line for API names, signatures, imports and API levels (minSdk 29, compileSdk 36). I found no compile or lint error.

**Tests run**: `soos-invariants` filtered on `pxa atw` gives 34 passed, 0 failed.

## 2. Test Changes

Mechanical listing from the frozen patch:
- **Test files touched**:
  - `ProximityTest.kt` (new)
  - `android_proximity_contract.rs` (new)
  - `android_twa_contract.rs` (modified)
  - `lib.rs` (module registration)
- **Escape hatches**: none added (no `#[ignore]`, no `should_panic`, no tolerance, no `#[cfg(any())]`).
- **Removed tests**: none.

Changed assertions in `android_twa_contract.rs`, each checked against the owner decision on #682. That decision names four permissions and is recorded in the ADR "[2026-12-12] Android Proximity Token Service".

1. **`PERMISSIONS`, from 4 to 8.**
   - The four additions are exactly the approved four.
   - The test is still an exact-set equality. It is renamed to `..._exactly_eight`.
   - Justified and narrow.
2. **The activity set gains `.ProximityActivity`.**
   - New assertions pin it as `exported="false"` with no intent filter.
   - The "exactly two exported components" check is unchanged.
   - Justified, and the test is stricter than before.
3. **Services, from at most 2 to at most 3.**
   - `ProximityService` is skipped from the job checks only after three assertions: not exported, type `connectedDevice`, no filter.
   - A new assertion requires exactly one proximity service.
   - `jobs == 1` is unchanged.
   - Justified and narrow.
4. **Kotlin sources.**
   - Old rule: at most 4 files, under 400 lines.
   - New rule: 1 to 4 shell files, still under 400 lines, plus exactly the 3 named proximity files, under 600 lines.
   - Each file must still be in a list and in the package directory.
   - Shell lines are counted separately, so the 400-line bound is not loosened.
   - Justified and narrow.

Some helpers and constants become `pub(crate)`. This changes visibility only.

## 3. Deep Reasoning Audit

### Logic & Architecture
- **State machine (`ProximityMachine`)**:
  - Only `USER_START` from STOPPED starts the service.
  - Every stop event stops it, from STARTING or from RUNNING.
  - A late `ADVERTISING_STARTED` after a stop has no effect.
  - A second start does nothing.
  - JVM tests cover all four cases.
  - PASS.
- **Teardown**:
  - `handle()` tears down whenever the state is STOPPED, not only on a STOP action.
  - So a Stop intent, or an intent with no action, that reaches a fresh service still calls `stopSelf`.
  - Advertising starts only from `onServiceAdded` with GATT_SUCCESS, and only while the state is STARTING.
  - PASS.
- **Threading**:
  - The receiver, the advertising callbacks and `onServiceAdded` all run on the main thread.
  - The binder-thread reads use `@Volatile` fields.
  - PASS.
- **Long read**:
  - `readSlice` accepts offsets from 0 to the value length. An offset equal to the length returns an empty value, which ATT allows.
  - A larger offset returns `GATT_INVALID_OFFSET`, and a negative offset is refused.
  - The slice starting at the offset is what Android's `sendResponse` expects.
  - No out-of-bounds access is possible.
  - PASS.
- **Shortcut to a non-exported activity**:
  - The default launcher starts static shortcuts through `LauncherApps`, under the publisher's identity.
  - Android allows these shortcuts to target non-exported activities of the same package.
  - Other apps cannot use it.
  - `targetPackage` equals the `applicationId`, which has no suffix.
  - PASS.

### PAM Concurrency & Deadlines
- Not applicable: the diff does not touch PAM, the daemon or IPC.

### Panic Safety & Fail-Closed
- **Failure paths**: these all lead to START_FAILED and a teardown:
  - a missing permission, no adapter, or Bluetooth off;
  - a keystore error;
  - a `Sec1` refusal (`IllegalArgumentException`);
  - a null GATT server, or `addService` returning false;
  - an exception from `startAdvertising`.
- **StrongBox**: `StrongBoxUnavailableException` falls back once to the TEE. Any other `ProviderException` is caught as a `RuntimeException`.
- **Result**: the token stops and the PC reads the phone as absent, which is fail-closed.
- **Remaining gap**: see MINOR-1.

### Test Integrity & Anti-Weakening
- Every changed assertion is justified in section 2.
- PXA1 pins the UUIDs to `gatt.rs` byte for byte.
- PXA2 makes the manifest equal to the build-script allowlist. Changing either side fails. It also forbids scan, location and legacy permissions on both sides.
- PXA4 forbids:
  - write, notify and plain-read permissions;
  - manufacturer data and service data;
  - bond APIs;
  - private-key access.
- The refusal test mutates the exact OID byte (index 22) and the point-format byte (index 26).
- PASS.

### Memory, Bounds & Secrets
- **Key**:
  - The Keystore private key is non-exportable by construction.
  - The code reads only `getCertificate(...).publicKey.encoded`.
  - PXA4 forbids any private-key access.
- **Logging (PXA5)**: no log call, no Toast, no device address, no device name.
- **Advertising**: the service UUID only, with no name, no TX power and no data.
- **GATT surface**:
  - One characteristic and no descriptor.
  - Every other request is refused.
  - The stack enforces `PERMISSION_READ_ENCRYPTED_MITM`, so no data leaks before an authenticated bond.
- **Exposure**:
  - The exported components are unchanged.
  - The service is not exported.
  - The PendingIntents are explicit and `FLAG_IMMUTABLE`.
  - The receiver uses `RECEIVER_NOT_EXPORTED`, which still receives the system `ACTION_STATE_CHANGED` broadcast.
- PASS.

### Supply Chain & Automation
- `scripts/android_build.sh` only adds the four approved entries to `ALLOWED_PERMISSIONS`.
- No dependency, Gradle, version-catalog or workflow change.
- PASS.

### Kotlin Compile / Lint Risk
- **API levels**: every API used is at or below minSdk 29.
  - `startForeground` with three arguments, and `FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE`: API 29.
  - The StrongBox APIs: API 28.
  - `STOP_FOREGROUND_REMOVE`: API 24.
  - `Notification.Action.Builder` with an `Icon`: API 23.
- **Lint**:
  - The manifest declares the foreground service type and its permission, which satisfies the ForegroundServiceType and ForegroundServicePermission lints.
  - `MissingPermission` is suppressed where it is needed.
  - The Stop action's service never starts an activity, so the trampoline lint does not apply.
- **Kotlin**:
  - `catch (_: ...)` already compiles in `Heartbeat.kt` with Kotlin 2.2.21.
  - The expression-bodied `Unit` overrides, `return unitCall()` and `::render` are valid.
  - The imports resolve and the resources exist.
- **JVM test**:
  - The integer literals assigned to `ByteArray` elements are valid.
  - The SAM lambda passed to `assertThrows` is valid.
- **Result**: no concrete failure found. The residual risk is that the CI job is the first compile.

### English-Only Policy
- Code, comments, UI strings, documents, the ADR and the walkthrough are all in English.
- A scan of the added lines for accented text found none.
- PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `android/app/src/main/java/org/soos/remote/ProximityService.kt:79-85`: an app crash if `startForeground` throws.
  - **Trigger**: `startForeground` throws. For example, on Android 14 or later, `BLUETOOTH_CONNECT` is revoked between the switch's check and the start.
  - **What happens**: the service tears down and calls `stopSelf()` before it has ever been a foreground service.
  - **Result**: Android raises "Context.startForegroundService() did not then call Service.startForeground()" and the app crashes.
  - **Impact**: it is fail-closed, since the token is off.
  - **Fix**: consider a plain `startForeground` fallback before stopping, or document the race.
- **[MINOR]** `android/app/src/main/java/org/soos/remote/ProximityService.kt:94`: first key generation runs on the main thread.
  - The first key generation, including StrongBox, runs inside `onStartCommand`.
  - It can take about a second, which makes the screen stutter on the first start. It stays far below the service ANR limit.
  - **Fix**: optionally, move it to a background thread.
- **[SUGGESTION]** Privacy and spoofing of the advertised UUID.
  - The advertised service UUID is the same for every soos user. A passive scanner can therefore spot "a soos token" despite the private address.
  - Until the #684 challenge, the token is only as strong as the PC-side bond and IRK identification.
  - Consider a sentence about this in `Docs/PROXIMITY_PAIRING.md`.
- **[SUGGESTION]** The write and execute-write handlers are unreachable.
  - The characteristic declares no write property, so the stack rejects writes first.
  - Keeping them as defence in depth is harmless.

## 5. Final Verdict

**VERDICT: APPROVED**
