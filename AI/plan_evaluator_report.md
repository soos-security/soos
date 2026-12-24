# Plan Evaluation Report (revision 2 of the spec)
- **Date**: 2026-12-24
- **Issue**: LE-only proximity link: tap unlock brings up the phone's classic Bluetooth profiles at every lock (GitHub #917)
- **Branch**: `fix/proximity-le-only-link`
- **Base commit**: `bd01204a` (worktree HEAD)
- **Spec**: `AI/architect_spec_proximity_le_only_link.md`, revision 2 (option C, owner decision of 2026-12-24)
- **Note**: a draft implementation is already in the worktree (`crates/gatt-profile/`,
  `crates/daemon/src/proximity/gatt_link.rs` of 295 lines, manifest and lock changes, a staged
  walkthrough rename). It was read only to measure budgets and check existing contracts.

## 1. Coverage Matrix
| Acceptance line / issue item | Spec element | Status |
|---|---|---|
| No `btd_service_connect` / `reconnect_timeout` / `Hands-Free unit` / `(AVRCP)` after a lock | 3.4 (no `Connect` anywhere in the daemon) + 2.2 (LE-only kernel auto-connect) | OK. The PC never starts a BR/EDR connection; a phone-started one is residual 4, with the phone-side setting |
| Tap unlock works after a lock, after leave/return, after a `bluetooth.service` restart | 2.2 auto-connect, 2.3 lifecycle, `Registrar` | OK by design (restart within 15 s; replug within 60 s, see F5); hardware row PLE15 |
| Automated tests cover the connect decision | PLE1–PLE3, PLE9–PLE11, PLE4/5/12/14 | OK |
| Tests first: no `Connect` on an up link | PLE4 (no `"Connect"` literal in the daemon) | OK, stronger than asked |
| Tests first: a dropped link reconnects over LE | kernel auto-connect (2.2); PLE15 hardware | OK (cannot be unit-tested; mapped to hardware) |
| Tests first: no regression for a LE-only phone | `dev->bredr` false; auto-connect identical | OK. Should be named in PLE15 |
| Other `Connect` callers, RSSI path | 3.5 | OK, but see F6 (`Device1.Disconnect` in the same function) |
| Docs | PLE8 | OK. The pages must also say that auto-connect outlives the daemon (F4) |

## 2. Facts Verified Against Code (BlueZ 5.86 / 5.66, Linux 6.18, workspace)
| Fact cited | Actual | Match |
|---|---|---|
| `RegisterApplication` is `GDBUS_ASYNC_METHOD` (5.86 gatt-database.c 3937, 5.66 3747) | yes | yes |
| `create_app` 3818–3864: `g_dbus_client_new_full(conn, sender, path, path)`, disconnect watch | yes | yes |
| gdbus client calls only `GetManagedObjects` on the root (client.c 1355–1374); `GetAll` only for `pending` proxies (448–470, 1163–1173) | yes | yes |
| A profiles-only app is accepted | `client_ready_cb` fails only when services AND profiles are both empty (3795) | yes (not stated in the spec; worth one line) |
| `create_profile` 3635–3684 reads `UUIDs`; `profile_add` 3593–3626 sets `accept` and `auto_connect = true` (3616–3617; 5.66 3426–3427); `add_profile` 3628–3632 | yes | yes |
| `adapter_add_profile` probes every known device (adapter.c 5229–5239; 5.66 5068–5071); returns early when the adapter is not initialized | yes; `load_devices` probes later through `btd_profile_foreach` | yes |
| `probe_service` 5658–5700 → `device_set_auto_connect(TRUE)` when `auto_connect && accept` (5.66 4556) | yes (5.86 also: a temporary device only gets `disable_auto_connect`) | yes |
| `device_match_profile` 4656–4670 | matches `remote_uuid` against `device->uuids` | yes |
| Probe of a connected device queues the service; `btd_service_connect` returns `-ENOTSUP` with no `connect` callback (service.c 347–348); `connect_next` (2333–2349) drops it | yes; nothing is connected | yes |
| `device_set_auto_connect` 2271–2312: returns for non-LE, private address, preferred `bredr` | yes | yes |
| `adapter_auto_connect_add` 5710–5747: refuses `BDADDR_BREDR` (5730–5733), `MGMT_OP_ADD_DEVICE` action `0x02` (5738); 5.66 5540/5548 | yes | yes |
| `AlreadyExists` on the same sender and path with no side effect (`match_app` 1648–1655, `manager_register_app` 3886–3888) | yes | yes |
| `clear_devices` at adapter init (adapter.c 10312) | yes | yes |
| `restart_le_actions` (mgmt.c 1288–1310, called at 1336); `hci_resume_sync` (hci_sync.c 6297) | yes | yes |
| Untrusted `Device1.Disconnect` sets `disable_auto_connect` (device.c 2316–2325) | yes | yes |
| `bluetooth.conf`: root may send `ObjectManager` / `Properties`; `GattProfile1` not listed; default context may send only to `org.bluez` (identical in 5.66) | yes | yes |
| Removing the profile clears auto-connect | NO: `device_remove_profile` (5736–5750) only removes the service; `device->auto_connect` stays on until `bluetoothd` restarts or the device is removed | not stated (F4) |
| PAU17 pins zbus to 5 manifests; the workspace has `default-features = false, features = ["tokio"]`; ObjectServer is behind zbus 6's `service` feature | yes (zbus 6.0.0 `connection/mod.rs` `cfg(feature = "service")`) | yes, 3.6 is sound |
| `futures-core` is needed for `Stream` | `zbus::export::futures_core` is `doc(hidden)`, "not part of the public API"; `soos-bluez-pairing` already depends on `futures-core = "0.3"` | yes; still a new direct daemon dependency (F3) |
| Daemon growth "~150 lines" (3.3) / "under 200" (3.6) | base `crates/daemon/src` 19,432 lines; with the draft 19,759 (+327); BL7 cap 20,000 | NO (F2) |
| A new business crate needs no edit of an existing test | AGENTS.md "Crate Granularity" requires an entry in `test_business_crates_forbid_unsafe_code` (`tests/invariants/src/lib.rs:711`); every recent crate PR edited that list (for example #884) | NO (F1) |
| PXY21 must be migrated for `gatt_link.rs` to pass | `test_pxy21_bluez_backend_uses_pinned_bus_and_deadlines` reads only `bluez.rs`; `module_files()` requires listed files to exist and allows new ones; the log-site scan bans `path`, `device`, `key`, `address`, `rssi` in log text (the draft's four log lines pass) | no migration is needed (F7) |
| `MessageStream` banned elsewhere | banned in the presence family (`crates/daemon/src/presence`, `crates/presence-core/src`), the companion and the GUI, not in `crates/daemon/src/proximity` | OK |

## 3. Pillar Analysis
### Pillar 1 — Architecture and threat model
- Scenario: another local process calls the exported object. Non-root users cannot send to it
  (stock policy: the default context may send only to `org.bluez`). Root processes can; the
  sender rule (owner of `org.bluez` from `GetNameOwner`, which the bus enforces) answers them
  `AccessDenied`. The answers are static (one UUID). No well-known name. PASS.
- Scenario: the kernel auto-connect brings BR/EDR. It cannot: `MGMT_OP_ADD_DEVICE` with an LE
  address type, BR/EDR refused at 5730–5733. Nothing in the LE connect path (`connect_next`,
  `device_profile_connected`; the SDP browse needs `dev->connect`, a pending `Device1.Connect`)
  starts BR/EDR. PASS.
- Scenario: a link held while unlocked starves the RSSI readings (`Device1.RSSI` comes from
  advertising reports). It does not get worse: the tap path already kept a connected link with
  the phone `Near` on the owner's hardware, so the phone keeps advertising while connected.
  Keep it as a hardware row (MINOR, F8).
### Pillar 2 — Deadlines and concurrency
- Scenario: BlueZ waits for `GetManagedObjects` while the daemon waits for the `RegisterApplication`
  reply. The spec separates the serving and registration tasks. The serving task must be polling
  before the first `RegisterApplication` is sent. Make that explicit and pin it in PLE12 (MINOR, F9).
  A late registration is then seen as `AlreadyExists`, so the design is robust.
- Every call is under an explicit timeout on a dedicated connection, so a stalled stream cannot
  block the tap path's connection. PASS.
### Pillar 3 — Panic safety and fail-closed
- Tap path: `Connected` absent or false → `Wait` → `TransportFailed`. No connect, no unlock. Over
  BR/EDR only (`Connected` true) the GATT call fails and is retried, and the kernel still
  auto-connects LE. Revision 1's stale-`ServicesResolved` deadlock (old F1) is gone. PASS.
### Pillar 4 — Dependencies
- No new crate in the graph; `futures-core` is already locked. But it is a new direct edge of
  `soos-daemon` against the owner rule "no new dependency" (F3).
### Pillar 5 — Data confidentiality
- The object exposes the soos service UUID only (already public in the adverts); log lines use
  fixed text and pass the PXY21 scan. PASS.
### Pillar 6 — Test integrity
- Under the owner rule only PXY21 may be edited. Creating `soos-gatt-profile` forces an edit of
  `test_business_crates_forbid_unsafe_code` (F1). The PXY21 edit itself is unnecessary (F7).
  Test power: PLE4 fails on any `"Connect"` literal; PLE9 fails if a non-BlueZ sender gets data;
  PLE10/11 fail on an unbounded backoff. PASS otherwise.

## 4. Findings
- **[MAJOR] F1 — the new crate needs an existing-test edit the owner did not grant.** AGENTS.md
  requires a new business crate in `test_business_crates_forbid_unsafe_code`, and only PXY21 may
  be edited. Required: put the pure parts (dispatch table, `Registrar`, paths, interface name)
  in `soos-proximity` as a new module, for example `gatt_profile.rs`. It is std only (PXY13 holds:
  no `zbus`, `Instant` or `std::time` in code, milliseconds passed in) and already a daemon
  dependency (PXY14 unchanged). It also lets the profile `UUIDs` reuse the crate's service UUID
  constant instead of a copy in a dependency-free crate, and saves the new crate page, the tree
  entries and the `--timings` statement. Otherwise ask the owner for the list entry.
- **[MAJOR] F2 — daemon budget.** The owner rule is under 150 lines of net growth in
  `crates/daemon/src`. The spec says ~150 for `gatt_link.rs` alone and "under 200" in total. The
  draft is +327, which leaves 241 lines under BL7. Required: a hard budget that meets the owner
  rule, or the owner's explicit relaxation. Means: move every zbus-free piece into
  `soos-proximity`, for example parsing a call into `Call`, choosing the reply body shape, and
  the error names. Drop dead branches: BlueZ's `Release` is refused by the bus (2.4), so the
  `Released` handling is unreachable from BlueZ.
- **[MINOR] F3 — `futures-core`.** Name it in the ADR as a new direct edge of `soos-daemon` with
  no new crate in the lock graph (`cargo deny` unchanged), and get the owner's nod under the "no
  new dependency" rule.
- **[MINOR] F4 — missing residual: auto-connect outlives soos.** Unregistering the app does not
  clear `device->auto_connect` (`device_remove_profile` 5736–5750). After `tap_unlock = false`,
  a daemon stop or an uninstall, the kernel keeps connecting the phone over LE until
  `bluetoothd` restarts or the phone is unpaired. Say so in the residuals, the docs and the ADR.
- **[MINOR] F5 — replug bound.** After the adapter comes back, re-registration waits for the
  backoff, up to 60 s, not 15 s. State it in 2.3 and section 6.
- **[MINOR] F6 — the pairing client's `Device1.Disconnect`** (`zbus_client.rs:617-625`). On an
  untrusted device with auto-connect on, it sets `disable_auto_connect` (2316–2325). It is
  harmless only because the daemon registers after pairing (pair refuses while a record exists).
  Either drop the call or state that ordering in 3.5 and pin it in PLE6.
- **[MINOR] F7 — no PXY21 edit is needed.** The existing PXY21 passes with `gatt_link.rs` added.
  Put the new rules (banned list on `gatt_link.rs`, paths, no `ObjectServer`/`serve_at`/`#[interface`/
  `request_name`/`add_match`, `MessageStream` only in `gatt_link.rs`) in PLE12, and leave PXY21
  untouched: zero existing-test edits.
- **[MINOR] F8 — hardware rows (PLE15)**: also check a long unlocked session with the phone near
  (no false walk-away with the held link) and a LE-only phone.
- **[MINOR] F9 — dispatch details.** Start serving before registering. Never reply to a method
  call flagged `NO_REPLY_EXPECTED`, nor to signals or returns. Refuse every call while the
  `org.bluez` owner is unknown. Pin these in PLE9/PLE12.

## 5. Verdict
Option C is technically sound, and every BlueZ and kernel citation in sections 2.2 to 2.4 checks
out. Two plan-level conflicts with the owner's rules remain (F1 new crate, F2 daemon budget).
Both are fixed by moving the pure parts into `soos-proximity` and trimming the adapter, or by an
explicit owner relaxation.

VALIDATION_VERDICT: REVISION_REQUIRED
