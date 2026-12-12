# Architect Spec: Proximity Status in the GUI and Review Follow-Ups (GitHub #682, last code slice)

Branch `feat/proximity-gui-status`, walkthrough 413, matrix PXY41–PXY45 and PXA7. ADR amendment
of 2026-12-12 "Proximity Pairing, Calibration and the Phone Contract" (item "Status and review
follow-ups").

## 1. Proximity state shown to the user

What exists: the daemon writes `<socket_dir>/proximity-status` (`soos_proximity::encode_status`,
six enum lines, `create_new` + `O_NOFOLLOW` + `0640`, atomic rename) whenever `[proximity]` is
enabled; `soos-admin status` prints a `Proximity Gate:` line and `soos-admin proximity status` the
full report. The file is `root:root`, so a user (the GUI) cannot read it, and the summary line does
not name the pairing.

Changes:

- `soos_proximity::status` (pure) gains the display vocabulary shared by `soos-admin` and
  `soos-gui`:
  - `enum GateView { Off, Open, Ignored(IgnoreReason), Closed(RefuseReason) }` and
    `gate_view(&RuntimeStatus) -> GateView` (from `decide`, face path for `face_and_presence`,
    presence path for `presence_only`);
  - `gate_effect(&RuntimeStatus) -> &'static str`: the long labels `soos-admin` printed so far,
    moved unchanged (admin re-exports it);
  - `GateView::short_label() -> &'static str` for a table row (`open`, `IGNORED: Bluetooth off`,
    `closed: phone away`, ...);
  - `pairing_label(PairingState)`, `phone_label(ProximityState)`, `bluetooth_label(AdapterHealth)`.
  No I/O, no address, no key, no RSSI value.
- `soos-admin status`: the `Proximity Gate:` line also names the pairing
  (`[pairing paired, gate ..., ...]`).
- `soos-admin proximity status` shows the calibrated thresholds of the record (root reads the
  store): `Thresholds: near >= -60 dBm, away <= -72 dBm (calibrated)` or `default (not
  calibrated)`; JSON `thresholds` `{ near_dbm, away_dbm }` or `null`.
- Daemon `status_file::write_status`: the temporary file takes the group of the runtime
  directory (`fchown(fd, None, dir_gid)` before the rename), so in production the record is
  `root:soos 0640` like `/run/soos` itself (`0750 root:soos`): members of the socket group (the
  users allowed to talk to the daemon) read it, nobody else. A failed `fchown` (unprivileged test
  harness) keeps the file `0640` with the creator's group: never wider.
- `soos-gui`: module `proximity_status` (thin): `read_proximity_view(dir) -> ProximityView`
  (`O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, regular file only, at most `MAX_STATUS_LEN + 1` bytes,
  `decode_status`); `ProximityPoll` rereads at most every 2 s on the UI thread (one 256-byte tmpfs
  read); `proximity_rows(view)` gives two rows for the Live Inspection telemetry card:
  `Proximity Phone:` (pairing and phone state) and `Proximity Gate:` (short label, coloured: open
  green, ignored amber, closed red, off muted). `soos-gui` joins the allowed consumers of
  `soos-proximity` (PXY14 widened: it needs the codec, not a copy).

## 2. Android `ProximityService.kt` (review of #824)

- (a) `enterForeground()`: the typed `startForeground(..., FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)`;
  if it throws and the API level is below 34, the plain two-argument `startForeground` with the
  same notification. On 34+ the plain form applies the manifest type and its prerequisites again,
  so no fallback exists there: the exception is caught and the service stops (`START_FAILED`).
  The switch only starts the service with both permissions granted, and revoking a run-time
  permission kills the process, so this path needs a revocation between the check and the start.
- (b) The first Keystore key generation runs on a single-thread executor of the service; the
  result is posted to the main thread, which then opens the GATT server and adds the service
  (advertising still starts in `onServiceAdded`). A result that arrives after a stop or after
  `onDestroy` is dropped. The executor is shut down in `onDestroy`.

## 3. Daemon BlueZ lookup (review of #823)

- `find_device_object` follows the pairing side's rule (`soos_bluez_pairing` `pick_device`): one
  match, or the single bonded one among several; two or more bonded (or several unbonded) matches
  are ambiguous and give no reading (`None`).
- A lookup that finds nothing (or is ambiguous) is cached for `DEVICE_LOOKUP_RETRY_MS` (3 000 ms):
  no `GetManagedObjects` before then. One `Option<Instant>`, cleared on a connection reset.

## 4. Documentation

`Docs/PROXIMITY_PAIRING.md`: a passive scanner recognises a soos token by the advertised UUID
until the #684 challenge exists. Matrix and "Still open on #682": only hardware validation
remains.

## Invariants touched

No `unsafe`, no panic path, bounded reads, enums only in every file and label (no address, key,
RSSI value). The PAM module is unchanged.
