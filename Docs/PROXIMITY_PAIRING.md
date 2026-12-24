# Proximity Pairing (`soos-admin proximity pair | unpair`) and the Phone Contract

GitHub #682 (epic #681). ADR 2026-12-12 "Proximity Pairing, Calibration and the Phone Contract".
The proximity gate and the walk-away lock that use the pairing are described in
`Docs/PROXIMITY_CRATE.md`; the BlueZ client in `Docs/BLUEZ_PAIRING_CRATE.md`.

## Pairing the phone

```sh
sudo soos-admin proximity pair
sudo systemctl restart soos-daemon
```

1. On the phone (Android 12 or later), long-press the soos icon, open **Proximity token** and tap
   "Use this phone as a proximity token"; allow "Nearby devices" (and notifications, to see the
   "soos active" notification). The phone now advertises the soos service.
2. `pair` scans up to 30 s for **exactly one** device advertising the soos proximity service. No
   device, or two, stops the pairing.
3. It bonds with the phone. The terminal and the phone show the **same six-digit code**: accept it
   on the phone and type `yes` on the PC within 45 s. Anything else refuses the bond. Run the
   command from a terminal: a stdin that is not a terminal (a pipe, a script) is refused before
   the scan, because the comparison needs a person.
4. It reads the phone's soos public key over an encrypted GATT link (15 s at most). A device that
   does not serve the soos service, or serves a malformed key or one that is not a point of the
   P-256 curve, is refused.
5. It samples the signal for 10 s: **leave the phone where it usually lies at your desk.** The
   `Near` / `Away` thresholds are derived from that level (`Docs/PROXIMITY_CRATE.md`
   "Calibration").
6. It writes one record to `/var/lib/soos/proximity/device` (root, `0600`, directory `0700`,
   atomic write) and prints the random device id and the thresholds.

**Nothing is stored on any failure**, and the bond the command asked for is removed again, a
refused code or a timed-out bond included (either can leave a half-made bond in BlueZ). The command
never prints or logs the Bluetooth address, the public key or (outside the prompt itself) the code.

Refusals worth knowing:

- **A phone is already paired**: one phone at most; run `soos-admin proximity unpair` first.
- **The phone is already bonded to this PC** (for audio, for example): the code comparison only
  happens on a fresh bond, so remove the old bond first (`bluetoothctl remove <address>`). `pair`
  never removes a bond it did not create.
- **No confirmation code** (the phone bonded with "Just Works"): refused; the phone must support
  LE Secure Connections numeric comparison.
- **No stable identity address**: the phone must distribute its identity resolving key (every
  current Android phone does), so the PC can follow it through its rotating private addresses.
- **Signal too weak at the desk** (median below −82 dBm): move the phone closer to the PC's
  adapter.

**When the bond itself fails** (GitHub #913), the error names the class of the BlueZ failure and
a `[HINT]` line says what to try; neither carries an address or any device data:

| Error after `Pairing failed, nothing was stored: Bluetooth:` | What to try (the `[HINT]` line, shortened) |
|---|---|
| `bonding failed: authentication failed` | On the phone, remove any old pairing with this PC in the Bluetooth settings, then run `sudo soos-admin proximity pair` again and compare the code on both screens. |
| `bonding failed: the connection attempt failed` | Keep the phone unlocked next to the PC with the proximity token on, then run the command again. |
| `bonding failed: the Bluetooth adapter is not ready` | Turn Bluetooth on on the PC (`bluetoothctl power on`), wait a few seconds, then run the command again. |
| `bonding failed: another pairing is already in progress` | Wait for the other pairing to end, or cancel it on the phone, then run the command again. |
| `bonding failed` (any other BlueZ error) | Run the command again with the phone unlocked next to the PC; if it fails again, turn Bluetooth off and on on both devices first. |

On the first real-hardware run (2026-12-23) one attempt failed with the plain `bonding failed`
(the phone showed no pairing request, the link went up and down) and the next one worked with no
change: a single retry is the first thing to try.

## Checking the pairing

`soos-admin proximity status` is read-only and reports `Pairing: not paired`, `paired` (with the
random device id) or `INVALID (the daemon refuses this store)` for a store the daemon would
refuse (wrong owner, mode, type, a symlink or a malformed record). The installed store
`/var/lib/soos/proximity` is root-only (`0700`): run by a user, the command cannot look inside
and reports `Pairing: unknown (permission denied; run as root)`, like its `Monitor:` line,
never `INVALID` (GitHub #913). Run it with `sudo` for the full answer.

## Unpairing

```sh
sudo soos-admin proximity unpair
sudo systemctl restart soos-daemon
```

The record is removed **first**, so the PC stops trusting the phone even when Bluetooth is off;
then the bond is removed. BlueZ is asked which device object holds the paired address (its
`Address` property): the object keeps the name of the private address the phone was first seen
with, so it is never derived from the stored address. If the bond cannot be removed (Bluetooth
off), or BlueZ no longer knows the device, the command says so and exits 1: check with
`bluetoothctl devices Paired` and remove any leftover bond there. Without a record the command prints "Not paired" and
exits 0 (idempotent). A record with invalid content is removed too.

## Why a restart

The daemon reads the pairing only at start. `pair` and `unpair` print "restart soos-daemon" and
never signal the daemon: a live reload would add a signal handler or an IPC verb that changes the
gate's inputs at run time, a new privileged path for a rare action. A restart is root-only already
and re-runs every start-up check of the store.

## After pairing: phone calls and media audio (GitHub #917)

The bond covers both Bluetooth transports. A Linux desktop's audio and OBEX stack (not soos)
announces classic services for the PC: hands-free unit, audio sink, A/V remote control, phonebook
access client and message notification server, often with a device class that makes the phone show
the PC like a car kit (Android may even offer Android Auto). soos uses only the LE link
(`Docs/PROXIMITY_TAP_UNLOCK.md` "The Bluetooth link: LE only": the daemon never connects the
phone, BlueZ auto-connects it over LE) and needs none of these services, but the phone may open
them itself, and anything that asks BlueZ to connect the phone over classic Bluetooth (a desktop
Bluetooth panel, soos before #917) brings them up. Switch them off once, on the phone:

1. Open **Settings → Connected devices** (on some phones **Settings → Bluetooth**).
2. Tap the gear next to the PC's entry.
3. Switch off **Phone calls**, **Media audio**, **Contact sharing** and **Message access**
   (vendors may label them "Calls", "Media", "Contacts", "Text messages"). Keep the PC paired:
   do not tap "Forget".
4. If the phone offers to set the PC up for Android Auto, decline.

Nothing changes on the PC. The proximity token and tap unlock keep working: they use the LE link,
which these switches do not touch. Confirmed on the owner's hardware on 2026-12-24: with these
switches off, two locks in a row gave no desktop prompt and no classic connection in the
`bluetoothd` journal. Tap unlock after the phone left and came back is not yet verified with them
off (the case the daemon's GATT profile of #917 is meant to fix).

**Why not mark the phone `Trusted` on the PC.** A desktop may show an authorization prompt when
the phone opens a classic service, and `bluetoothctl trust` silences it. It is not the recommended
fix: `Trusted` makes BlueZ accept every service of the phone without asking, so the phone may route
call or media audio to the PC and become a media-key input device that a locked PC honours. The
prompt is the symptom; the phone settings above remove its cause.

## The phone contract (Android side)

Built in the Android app (ADR 2026-12-12 "Android Proximity Token Service", spec
`AI/architect_spec_android_proximity_service.md`): `Proximity.kt` (the pure contract, the SEC1
conversion, the permissions and the start/stop machine), `ProximityService.kt` (the foreground
service, the GATT server, the advertising and the Keystore key) and `ProximityActivity.kt` (the
owner's switch). The owner approved the four Android permissions on #682 (2026-12-12):
`BLUETOOTH_ADVERTISE`, `BLUETOOTH_CONNECT`, `FOREGROUND_SERVICE` and
`FOREGROUND_SERVICE_CONNECTED_DEVICE`; they joined the APK allowlist that `aapt2` checks in CI.
`POST_NOTIFICATIONS` was already declared for the heartbeat (#735). No location, `BLUETOOTH_SCAN`
or background-location permission is needed: the phone only advertises and serves.

- **Android 12 (API 31) or later only.** On Android 10 and 11 advertising and GATT need the legacy
  `BLUETOOTH` / `BLUETOOTH_ADMIN` permissions, which the app does not hold; the switch says so and
  nothing starts.
- **Notification.** The service shows the ongoing "soos active" notification with a Stop action.
  On Android 13 or later a notification only shows once the user allows notifications
  (`POST_NOTIFICATIONS`, already declared, asked at run time with the Bluetooth permissions). The
  service runs without it: Android then lists it only in the quick settings' active-apps list,
  and the switch still stops it.
- **Where the switch is.** The launcher's app shortcut **Proximity token** (long-press the soos
  icon) and the notification open the unexported switch; the app keeps a single launcher entry and
  two exported activities.

| Item | Value |
|---|---|
| Service UUID | `d9c06436-ec18-47d9-af3f-f640b35b969d` (`soos_proximity::PROXIMITY_SERVICE_UUID`) |
| Characteristic UUID | `7f194246-4ca5-4327-88c6-81a2ed39e496` (`soos_proximity::PROXIMITY_KEY_CHARACTERISTIC_UUID`) |
| Characteristic properties | read only; permission `PERMISSION_READ_ENCRYPTED_MITM` (bonded, authenticated link) |
| Characteristic value | the 65-byte uncompressed SEC1 P-256 public key (`0x04 ‖ X ‖ Y`) |

1. **Key.** `KeyPairGenerator` `EC` / `secp256r1` in the Android Keystore, alias
   `soos-proximity-v2`, purpose `SIGN`, digest `SHA-256`, `setIsStrongBoxBacked(true)` with a
   fallback to the TEE on `StrongBoxUnavailableException`, and since the tap unlock (#684)
   `setUserAuthenticationRequired(true)` with an authentication for every use (strong biometric
   or device credential), so the phone needs a screen lock. Without a secure one (PIN, pattern or
   password) the token does not start and touches no key: the service checks
   `KeyguardManager.isDeviceSecure` before any key work, so the v1 key is not deleted either, and
   the switch says "Off: set a screen lock on this phone first (PIN, pattern or password). The
   key of the proximity token needs one." The private key never leaves the
   Keystore; it signs the tap unlock challenge only after the owner's tap and a successful
   `BiometricPrompt` (`Docs/PROXIMITY_TAP_UNLOCK.md` section 3). The public key's X.509 encoding
   is converted to the uncompressed point. **Upgrade from the first app version**: its key,
   alias `soos-proximity-v1`, had no authentication rule; the app deletes it when the proximity
   token starts and makes the v2 key, so a phone paired before #684 must be paired again
   (`sudo soos-admin proximity pair`).
2. **Foreground service** `ProximityService`, `foregroundServiceType="connectedDevice"`, not
   exported, started by the owner from the app ("Use this phone as a proximity token") and
   stoppable from its notification or the switch ("Stop using this phone"). It is never restarted
   by the system after it stops (`START_NOT_STICKY`), and it stops when Bluetooth turns off (the PC
   then sees the phone as gone). **Resume after an update or a reboot** (GitHub #913): the app
   stores the owner's last choice (`on` after a successful start from the switch, `off` after the
   owner's Stop from the switch or the notification). The unexported receiver `ProximityResume`
   receives `MY_PACKAGE_REPLACED` (the app was updated) and `BOOT_COMPLETED` (after the first unlock
   since the reboot) and starts the token once only when the stored choice is `on`, every required
   permission is granted, Bluetooth is on and the phone has a secure screen lock (the pure rule
   `TokenResume.wanted`, tested by `ProximityResumeTest`). A first install of this version has no
   stored choice and resumes nothing until the owner turns the token on once. A start Android
   refuses (`ForegroundServiceStartNotAllowedException`, or a `SecurityException` from the typed
   start on Android 14 and later) fails quietly: no retry, no alarm, no message. A stop the owner
   did not ask for (Bluetooth off, no screen lock, a refused start) keeps the choice `on`, so the
   token resumes at the next update or reboot once the need is met again. If the typed `startForeground` is refused, it falls back to the
   plain call below Android 14; on Android 14 and later no such fallback exists (the plain call
   checks the same prerequisites), so it stops at once. The first Keystore key is created on a
   background thread; the GATT server opens once it is ready.
3. **Advertising.** `BluetoothLeAdvertiser`, connectable, `ADVERTISE_MODE_BALANCED`,
   `ADVERTISE_TX_POWER_MEDIUM`, the service UUID in the advertising data, **no device name** and
   no manufacturer data. The system's resolvable private address rotation stays on.
   **What a passive scanner learns**: the advertised service UUID is fixed, so anyone scanning
   nearby can tell that a phone is a soos proximity token (not whose: the address rotates and no
   name is sent). Until the signed challenge of #684 exists, the PC also recognises the phone only
   by its bonded identity address and signal strength, so a relay of that signal can hold the
   gate open (`Docs/PROXIMITY_CRATE.md` "What the gate protects against").
4. **GATT server.** `BluetoothGattServer` with the primary service and the characteristic above,
   added before the advertising starts; a read at an offset answers the rest of the 65 bytes (long
   read), an offset past the end `GATT_INVALID_OFFSET`. Since #684 the same service also holds the
   tap unlock's challenge (write with response) and response (read) characteristics, both MITM
   (`Docs/PROXIMITY_TAP_UNLOCK.md` section 3); any other read is answered
   `GATT_READ_NOT_PERMITTED`, any other write `GATT_REQUEST_NOT_SUPPORTED`. Nothing is logged: no
   address, no key.
5. **Bonding.** The PC starts the bond; Android shows its own pairing dialog with the code, which
   the owner compares with the terminal. The app never accepts a bond on the owner's behalf.
6. **Unpair.** "Stop using this phone" stops the service; the key stays. The app has no button
   that deletes it: clearing the app's storage or reinstalling the app deletes the Keystore key,
   and a new key needs a new pairing (`unpair`, then `pair`).
7. **Tests.** `ProximityTest` (JVM): the key conversion (65 bytes, leading `0x04`, a known X.509
   key, round trips with generated keys, every malformed input refused), the long-read slice, the
   UUID constants against this table, the permissions per Android version and the start/stop
   machine. `soos-invariants::android_proximity_contract` (PXA1–PXA6) pins the Kotlin UUIDs
   against `gatt.rs`, the permissions against the APK allowlist and the code shape.

With the service off, `pair` reports "no phone advertising the soos proximity service was found",
and the gate reads `IGNORED (no phone paired)` until a phone is paired.
