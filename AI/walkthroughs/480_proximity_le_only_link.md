# Walkthrough 480 — Proximity link: LE only, through a BlueZ GATT profile (GitHub #917)

Branch `fix/proximity-le-only-link`. ADR 2026-12-24 "LE-Only Proximity Link Through a BlueZ GATT
Profile". Spec `AI/architect_spec_proximity_le_only_link.md` (revision 3). Matrix PLE1–PLE15.

## 1. Problem

With tap unlock on (GitHub #684), the owner's keyboard stopped working on the lock screen: the
desktop's Bluetooth agent had opened an authorization prompt for the phone's audio services and
held the keyboard. The `bluetoothd` journal showed A2DP, HFP and AVRCP connecting at every lock,
and the kernel created an `(AVRCP)` input device.

## 2. Root cause (BlueZ 5.86)

The tap path called `org.bluez.Device1.Connect` before every challenge (every 2 s while locked).
`dev_connect()` (`src/device.c` 2816–2830) picks the classic bearer when the LE link is up and the
device is dual-mode (2827–2828), and connects every classic profile; on a cold connect
`select_conn_bearer()` (2660–2706) ties to BR/EDR because LE advertisements without the "BR/EDR
Not Supported" flag stamp the BR/EDR last-seen time (`src/adapter.c` 7418–7422). The phone was
bonded on both transports by `soos-admin proximity pair` and is not `Trusted`, so every classic
service asked the desktop's agent for authorization.

## 3. Design

- **No `Connect`**: the daemon never calls `Device1.Connect` or `Disconnect`. The tap path reads
  `Device1.Connected` once and asks `soos_proximity::link_step`: `Use` only for `true`, otherwise
  the step fails closed and the driver retries at the next challenge.
- **LE auto-connect through a GATT profile**: while tap unlock runs, `keep_link`
  (`crates/daemon/src/proximity/gatt_link.rs`) registers one application with
  `org.bluez.GattManager1` on `hci0`: an `ObjectManager` root `/org/soos/gatt` and one
  `org.bluez.GattProfile1` object `/org/soos/gatt/profile0` whose `UUIDs` is the soos service
  UUID. BlueZ (`gatt-database.c` `profile_add` 3593–3626) sets `auto_connect` on the matching
  bonded device, and `adapter_auto_connect_add` (`adapter.c` 5710–5747) refuses BR/EDR and adds
  the phone to the kernel's LE auto-connect list. The same code is in BlueZ 5.66 (Debian 12, the
  oldest validated distribution).
- **Pure part** in `soos_proximity::gatt_profile`: the static dispatch table (constant answers
  for the `org.bluez` owner only; `AccessDenied` for anyone else; fixed errors otherwise) and
  the `Registrar` (re-register every 15 s, `AlreadyExists` = still registered; backoff 1 s to
  60 s; four fixed log lines). A separate crate was dropped because it would require editing an
  existing invariant test.
- **Adapter**: replies built by hand on a `zbus::MessageStream` (the workspace zbus has no
  object server); serving starts before registering; no reply to no-reply calls; argument bodies
  of at most 1,024 bytes; every call and reply under a deadline; one `UnregisterApplication` at
  shutdown.
- **Pairing client**: one `Connect`, only when `Connected` is `false`.
- **Phone side**: `Docs/PROXIMITY_PAIRING.md` tells the owner to switch off phone calls, media
  audio, contact sharing and message access for the PC and to decline Android Auto (the desktop
  stack advertises the PC like a car kit). Confirmed on the owner's hardware on 2026-12-24.

## 4. Security review

Under the stock bus policies only root may call the two objects (`bluetooth.conf` lets root send
`ObjectManager` and `Properties` calls; everyone else may only talk to `org.bluez`); BlueZ's own
`GattProfile1.Release` is refused by the bus and not relied on. Every answer is a constant; the
only exported datum is the public service UUID. No well-known name, no signal match, no
experimental flag, no configuration key, no sandbox or policy-file change.

## 5. Residuals

- Unregistering does not clear BlueZ's auto-connect flag: after tap unlock is turned off the
  kernel keeps reconnecting the phone over LE until `bluetooth.service` restarts or the phone is
  unpaired.
- A manual Disconnect (desktop panel, or the pairing client after reading the key) turns
  auto-connect off for the untrusted phone until BlueZ or the daemon restarts.
- Up to 15 s after a `bluetooth.service` restart, 60 s after a replugged adapter.
- The phone may still open classic services itself unless switched off.

## 6. Tests

- `crates/proximity/tests/it/link_tests.rs`: PLE1–PLE3.
- `crates/proximity/tests/it/gatt_profile_tests.rs`: PLE9–PLE11.
- `tests/invariants/src/proximity_le_link_contract.rs`: PLE4–PLE8, PLE12–PLE14.
- No existing test was edited (PXY21 still passes unchanged).

## 7. Owner hardware check (PLE15)

`Docs/PROXIMITY_TAP_UNLOCK.md` "The Bluetooth link: LE only": after a lock, the phone out of
range and back, a `bluetooth.service` restart, a suspend and resume, one hour unlocked, and an
LE-only phone if available: no `btd_service_connect`, `reconnect_timeout` or `Hands-Free unit`
line in the `bluetoothd` journal, no `(AVRCP)` input device, "Proximity link: GATT profile
registered with BlueZ (LE auto-connect)" in the `soos-daemon` journal, and a working tap unlock.
