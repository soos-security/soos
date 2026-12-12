# Proximity Pairing (`soos-admin proximity pair | unpair`) and the Phone Contract

GitHub #682 (epic #681). ADR 2026-12-12 "Proximity Pairing, Calibration and the Phone Contract".
The proximity gate and the walk-away lock that use the pairing are described in
`Docs/PROXIMITY_CRATE.md`; the BlueZ client in `Docs/BLUEZ_PAIRING_CRATE.md`.

## Pairing the phone

```sh
sudo soos-admin proximity pair
sudo systemctl restart soos-daemon
```

1. Open the soos app on the phone and turn on proximity (the phone advertises the soos service).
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

## The phone contract (Android side)

Specified here, **not built yet**: the Android app (#735, #746) is a Trusted Web Activity shell
with no Bluetooth code, and the foreground service needs four new Android permissions the owner
must approve first (the APK's permissions are an allowlist checked with `aapt2` in CI) (`BLUETOOTH_ADVERTISE`, `BLUETOOTH_CONNECT`, `FOREGROUND_SERVICE`,
`FOREGROUND_SERVICE_CONNECTED_DEVICE`; `POST_NOTIFICATIONS` is already declared). No location,
`BLUETOOTH_SCAN` or background-location permission is needed: the phone only advertises and serves.

| Item | Value |
|---|---|
| Service UUID | `d9c06436-ec18-47d9-af3f-f640b35b969d` (`soos_proximity::PROXIMITY_SERVICE_UUID`) |
| Characteristic UUID | `7f194246-4ca5-4327-88c6-81a2ed39e496` (`soos_proximity::PROXIMITY_KEY_CHARACTERISTIC_UUID`) |
| Characteristic properties | read only; permission `PERMISSION_READ_ENCRYPTED_MITM` (bonded, authenticated link) |
| Characteristic value | the 65-byte uncompressed SEC1 P-256 public key (`0x04 ‖ X ‖ Y`) |

1. **Key.** `KeyPairGenerator` `EC` / `secp256r1` in the Android Keystore, alias
   `soos-proximity-v1`, purpose `SIGN`, digest `SHA-256`, `setIsStrongBoxBacked(true)` with a
   fallback to the TEE on `StrongBoxUnavailableException`. The private key never leaves the
   Keystore; it signs the challenge of #684 later (wire format: `Docs/PROXIMITY_CRATE.md`
   "Challenge format"). The public key's X.509 encoding is converted to the uncompressed point.
2. **Foreground service** `ProximityService`, `foregroundServiceType="connectedDevice"`, not
   exported, started only by the owner from the app ("Use this phone as a proximity token") and
   stoppable from its notification.
3. **Advertising.** `BluetoothLeAdvertiser`, connectable, `ADVERTISE_MODE_BALANCED`,
   `ADVERTISE_TX_POWER_MEDIUM`, the service UUID in the advertising data, **no device name** and
   no manufacturer data. The system's resolvable private address rotation stays on.
4. **GATT server.** `BluetoothGattServer` with the primary service and the characteristic above;
   any other read or write is answered `GATT_REQUEST_NOT_SUPPORTED` / `GATT_READ_NOT_PERMITTED`.
5. **Bonding.** The PC starts the bond; Android shows its own pairing dialog with the code, which
   the owner compares with the terminal. The app never accepts a bond on the owner's behalf.
6. **Unpair.** "Stop using this phone" stops the service; deleting the key is a separate, explicit
   action (a new key needs a new pairing).
7. **Tests.** JVM unit tests of the key conversion (65 bytes, leading `0x04`, round trip with a
   known X.509 key) and of the UUID constants against this table.

Until that ships, `pair` reports "no phone advertising the soos proximity service was found", and
the gate reads `IGNORED (no phone paired)`.
