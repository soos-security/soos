# Architect Spec: LE-Only Proximity Link Through a BlueZ GATT Profile (GitHub #917)

Branch `fix/proximity-le-only-link`. Matrix PLE1–PLE15. Walkthrough 480. Revision 3 (owner
decision of 2026-12-24: option C, the stock `GattManager1.RegisterApplication` +
`org.bluez.GattProfile1` route; the root daemon may export one static D-Bus object to BlueZ;
invariant PXY21 may be migrated for exactly that object, not needed). Revision 3 answers the
plan evaluator's second report (`AI/plan_evaluator_report.md`): pure module instead of a crate
(F1), budget stated (F2), `futures-core` named (F3), residuals F4–F6, PXY21 untouched (F7),
hardware checks F8, serving rules F9.

## 1. Problem

`ZbusBluez::tap_characteristic` (`crates/daemon/src/proximity/bluez.rs`) called
`org.bluez.Device1.Connect` on the bonded phone before every tap challenge write and answer read
(every 2 s while the owner's session is locked), also on an up link. On a dual-mode phone bonded
on both transports, BlueZ answers by connecting the classic profiles; the phone is not `Trusted`,
so the desktop's agent was asked to authorize each service and, on the owner's desktop, took the
keyboard from the lock screen.

## 2. BlueZ source facts

Fetched from `https://git.kernel.org/pub/scm/bluetooth/bluez.git/plain/src/<file>?h=<tag>`.

### 2.1 Why `Device1.Connect` must go (5.86 `src/device.c`)
- `dev_connect()` (line 2807) picks the bearer at lines 2816–2830:
  - BR/EDR link up (2816): LE (`dev->bdaddr_type`) when the BR/EDR services are resolved and one
    is connected (2821–2823), else BR/EDR (2825);
  - LE link up and the device known on BR/EDR (`le_state.connected && dev->bredr`, 2827–2828):
    BR/EDR;
  - nothing up: `select_conn_bearer()` (2830).
  BR/EDR goes to `device_connect_profiles`, which connects every classic profile.
- `select_conn_bearer()` (2660–2706): a random static identity address gives LE (2673–2675);
  otherwise the bearer seen most recently within 300 s wins, BR/EDR on a tie. 5.86 `src/adapter.c`
  lines 7418–7422 stamp the BR/EDR last-seen time on every LE advertisement whose Flags lack
  "BR/EDR Not Supported", so for a dual-mode phone with a public identity address a cold
  `Connect` ties and picks BR/EDR. No variant of "call `Connect` less often" is LE-only.
- The per-bearer API is experimental: `Bearer.LE1`/`BREDR1` methods and properties
  (`src/bearer.c` 198–201, 258–265) and `Device1.PreferredBearer` (device.c 3714–3717).

### 2.2 Why a `GattProfile1` gives an LE-only link (5.86, verified also in 5.66)
- `RegisterApplication` is a stable method (`GDBUS_ASYNC_METHOD`, 5.86 gatt-database.c 3937,
  5.66 3747). BlueZ makes a `GDBusClient` on the caller's unique name and root path
  (`create_app`, 5.86 3818–3864), calls only `ObjectManager.GetManagedObjects` on the root
  (gdbus/client.c 1355–1374; `Properties.GetAll` only for proxies created by name, 448–470 and
  1163–1173, never for ours), and watches the caller's name: the app is removed when the
  caller's connection closes (`client_disconnect_cb`).
- `create_profile` (3635–3684) reads the `UUIDs` property of each `org.bluez.GattProfile1`
  object; `profile_add` (3593–3626) makes one external `btd_profile` per UUID with
  `p->accept` set and `p->auto_connect = true` (3616–3617; 5.66 3426–3427), and `add_profile`
  (3628–3632) calls `adapter_add_profile`, which probes every known device
  (adapter.c 5229–5239; 5.66 5070).
- `device_probe_profile` (device.c 5713–5733) → `probe_service` (5658–5700): the device must list
  the UUID (`device_match_profile`, 4656–4670: the soos service UUID is in the bonded phone's
  cached GATT primary services); then `profile->auto_connect && profile->accept` →
  `device_set_auto_connect(device, TRUE)` (5.66 4556). For an already connected device the
  service is queued and `connect_next` runs, which calls `btd_service_connect`: our profile has
  no `connect` callback, so it returns `-ENOTSUP` at once (`src/service.c` 347–348): nothing is
  connected by the probe itself.
- `device_set_auto_connect` (2271–2312) returns for a non-LE device, for a private (unresolved)
  address and when `PreferredBearer` is `bredr`; otherwise `adapter_auto_connect_add`
  (adapter.c 5710–5747) refuses `BDADDR_BREDR` (5730–5733) and sends `MGMT_OP_ADD_DEVICE` with
  `action = 0x02` (5738): the kernel connects the device over **LE** when it sees it advertise.
  5.66: same refusal (5540) and action (5548).
- `RegisterApplication` again from the same unique name and path returns
  `org.bluez.Error.AlreadyExists` with no other effect (`match_app` 1648–1655,
  `manager_register_app` 3886–3888); it is the liveness probe of the registration.

### 2.3 Lifecycle
- **`bluetooth.service` restart**: the new `bluetoothd` clears the kernel device list at adapter
  init (`clear_devices`, adapter.c 10312) and knows no application: the daemon's next periodic
  `RegisterApplication` returns success instead of `AlreadyExists`, which re-registers and
  re-probes (auto-connect restored). Bound: the verify interval (15 s) plus one call.
- **Adapter power cycle**: the application and the device's auto-connect flag stay in
  `bluetoothd`; the kernel keeps its `le_conn_params` and re-arms the pending LE connections at
  power on (`restart_le_actions`, Linux 6.18 `net/bluetooth/mgmt.c` 1288–1310, called at 1336).
- **Suspend and resume**: the kernel keeps `le_conn_params`; `hci_resume_sync`
  (`net/bluetooth/hci_sync.c` 6297) resumes scanning, so passive-scan auto-connect resumes.
- **Adapter removed and plugged back**: the database and its applications go with the adapter;
  the periodic `RegisterApplication` re-registers when `hci0` is back.
- **Manual disconnect** in a desktop panel (`Device1.Disconnect` on an untrusted device) sets
  `disable_auto_connect` and drops auto-connect (device.c 2316–2325) until a `Device1.Connect`;
  soos never calls it: residual (tap unlock waits until `bluetooth.service` or `soos-daemon`
  restarts, both of which re-register and re-probe).
- **Daemon shutdown**: best-effort `UnregisterApplication` under a deadline; the connection
  close removes the app anyway.

### 2.4 Who can reach the exported object
- Stock system bus policy (`system.conf`): default context denies every method call; stock BlueZ
  policy (`src/bluetooth.conf`, 5.86 identical in 5.66 apart from the interface list) allows
  user `root` to send `org.freedesktop.DBus.ObjectManager` and `org.freedesktop.DBus.Properties`
  calls (and the other listed BlueZ interfaces) to any destination; the default context may only
  send to `org.bluez`. `org.bluez.GattProfile1` is not in the list, so even BlueZ's `Release`
  call is refused by the bus (harmless: the daemon does not rely on it). So only root processes
  reach the object; the daemon owns no well-known name.
- The daemon answers only the sender that owns `org.bluez` (asked with `GetNameOwner` before
  every registration attempt); any other sender gets `org.freedesktop.DBus.Error.AccessDenied`.

## 3. Design

### 3.1 Pure: `soos-proximity::link` (existing crate, std only)
`link_step(connected: Option<bool>) -> LinkStep { Use, Wait }`: `Use` only for `Some(true)`.
The tap path never connects.

### 3.2 Pure: new module `soos_proximity::gatt_profile` (existing crate, std only)
Revision 3 (plan evaluator F1): a new crate would need an entry in the existing test
`test_business_crates_forbid_unsafe_code`, which the owner did not allow to be edited, so the pure
part is a module of `soos-proximity` (std only, PXY13; PXY14 unchanged: only the daemon uses it).
- `APP_ROOT_PATH = "/org/soos/gatt"`, `PROFILE_PATH = "/org/soos/gatt/profile0"`,
  `PROFILE_INTERFACE = "org.bluez.GattProfile1"`.
- `dispatch(&Call, sender_is_bluez) -> Reply`: `Call { path, interface, member, arg0, arg1 }`
  (all `&str`); replies: `ManagedObjects` (root, `ObjectManager.GetManagedObjects`),
  `ProfileProperties` (profile, `Properties.GetAll("org.bluez.GattProfile1")`), `ProfileUuids`
  (profile, `Properties.Get("org.bluez.GattProfile1", "UUIDs")`), `Released` (profile,
  `GattProfile1.Release`: empty acknowledgement, no effect; the stock bus policy refuses that
  call anyway), `Error(CallError)` with fixed names `AccessDenied`, `UnknownObject`,
  `UnknownInterface`, `UnknownMethod`, `UnknownProperty`, `PropertyReadOnly` (every
  `Properties.Set`). A non-BlueZ sender (or any sender while the `org.bluez` owner is unknown)
  gets `AccessDenied` for everything. Static answers only, no state change.
- `Registrar` (pure re-registration state machine, monotonic milliseconds from the caller):
  `due(now) -> bool`; `record(outcome, now) -> Option<RegistrarEvent>` with outcomes
  `Registered`, `AlreadyRegistered`, `Failed`. Verify interval 15 s while registered; after a
  failure, backoff 1, 2, 4, 8, 16, 32 s, then 60 s for every later attempt; events (each logged
  once, fixed text): `Registered`, `Reregistered` (BlueZ had lost it), `Failing`, `Recovered`.

### 3.3 Daemon adapter `crates/daemon/src/proximity/gatt_link.rs` (thin, ~250 lines)
- Built only when tap unlock runs (`[proximity] tap_unlock = true` and a paired phone): spawned
  next to the tap driver, stopped with it.
- One dedicated connection to the pinned system bus (`method_timeout`, `max_queued`, explicit
  `tokio::time::timeout` per call). The serving task is spawned when the connection opens, before
  the first registration (F9); it reads a `zbus::MessageStream`, skips everything but method calls
  and every call flagged `NO_REPLY_EXPECTED`, parses arguments only for the `org.bluez` owner and
  only from bodies of at most 1,024 bytes, passes the call to `dispatch` and sends the reply under
  a deadline. The registration step asks `GetNameOwner("org.bluez")` (stored for the sender
  check), then `RegisterApplication(APP_ROOT_PATH, {})` on `/org/bluez/hci0` when
  `Registrar::due`. `org.bluez.Error.AlreadyExists` = `AlreadyRegistered`. A failure drops the
  connection. Shutdown: one bounded `UnregisterApplication`, then the connection drops.
- zbus has no `service` feature in this workspace (pinned by PAU17), so no `ObjectServer`,
  `serve_at` or `#[interface]`: the replies are built by hand (`Message::method_return`,
  `Message::error`). New direct daemon dependency: `futures-core` (the `Stream` trait; already in
  the lock file, no new crate in the graph; F3, stated in the ADR and the PR for the owner).

### 3.4 Tap path
`tap_characteristic`: `Get(Device1, Connected)`; `link_step` → `Use` continues to the existing
characteristic resolution (PTU31 unchanged), `Wait` returns `BluezError::Call` (fail closed;
the driver retries at the next challenge). No `Connect` anywhere in the daemon.

### 3.5 Pairing client
`read_characteristic_async` keeps the guarded `Connect` (only when `Connected` is false): right
after the bond the LE link is up, so it does not run in practice; if it did, the phone was just
bonded over LE and the CLI needs the key now. Its existing `Disconnect` after the read sets
`disable_auto_connect` on the untrusted phone (F6); the `systemctl restart soos-daemon` that
pairing already requires registers the profile again and re-arms auto-connect. Kept (removing it
would change the pairing flow beyond #917), documented as a residual.

### 3.6 Placement and budget
The zbus parts stay in `soos-daemon` because PAU17 allows zbus only in five manifests and pins
the workspace zbus features to `["tokio"]`. The daemon grows by about 280 lines (adapter 248, tap
path, wiring) of the 560 lines of margin under BL7 (F2): above the earlier owner target of 150
lines; reported to the owner in the PR rather than shrunk by moving zbus code into a crate the
PAU17 contract forbids.

## 4. Invariants: PXY21 not edited
PXY21 (`test_pxy21_bluez_backend_uses_pinned_bus_and_deadlines`) checks `bluez.rs` only and still
passes with `gatt_link.rs` added; the owner's narrow migration authorization was not used (F7).
The stricter rules for the new module are in the new contract PLE12: the pinned bus, deadlines,
`GetNameOwner`, `AlreadyExists`, `UnregisterApplication`, `dispatch` only, never a reply to a
no-reply call, bodies of at most 1,024 bytes, exported paths only from the pure module, no
`serve_at`, `ObjectServer`, `#[interface`, `request_name`, `add_match` or system-bus shortcut; only
`gatt_link.rs` in the daemon may name `MessageStream`, `method_return`, `Message::error` or
`RegisterApplication`.

## 5. Tests (new files only; no existing test edited)
- `crates/proximity/tests/it/link_tests.rs`: PLE1–PLE3.
- `crates/proximity/tests/it/gatt_profile_tests.rs`: PLE9 dispatch table (every row, non-BlueZ
  sender refused, `Set` refused), PLE10 registrar schedule and events, PLE11 bounds.
- `tests/invariants/src/proximity_le_link_contract.rs`: PLE4 (no `"Connect"` in the daemon),
  PLE5 (tap path reads `Connected`, `Wait` fails closed), PLE6 (pairing guard), PLE7 (no
  experimental API), PLE8 (docs, ADR, matrix, walkthrough), PLE12 (adapter rules above), PLE13
  (pure module contents, daemon-only use, documented), PLE14 (the link is kept only when tap
  unlock runs).
- PLE15: owner hardware checks (lock; leave and come back; `bluetooth.service` restart; resume;
  one hour unlocked with the link held, no false walk-away; an LE-only phone if available).

## 6. Residuals
- Unregistering does not clear BlueZ's auto-connect flag (`device_remove_profile`, 5.86 device.c
  5735–5750): after `tap_unlock = false`, a daemon stop or an uninstall the kernel keeps
  reconnecting the phone over LE until `bluetooth.service` restarts or the phone is unpaired (F4).
- Manual `Disconnect` from a desktop panel (or the pairing client's) disables BlueZ auto-connect
  until a BlueZ or daemon restart.
- A phone without the soos service in BlueZ's cached GATT database is not probed until BlueZ
  browses it (it does during pairing).
- Up to 15 s after a `bluetooth.service` restart, up to 60 s after a replugged adapter (backoff),
  before auto-connect is restored (F5).
- The phone-side switch-off of calls, media, contacts and messages stays recommended
  (confirmed on the owner's hardware on 2026-12-24); the PC no longer starts classic
  connections, the phone may still start them unless switched off.
