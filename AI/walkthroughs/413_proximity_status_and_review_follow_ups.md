# Walkthrough 413 — Proximity status in the GUI and the review follow-ups of #823 and #824

- **Date**: 2026-12-12
- **Issue**: GitHub #682 (epic #681), last code slice — **Branch**: `feat/proximity-gui-status`
- **ADR**: amendments (12)–(13) of 2026-12-12 "Proximity Pairing, Calibration and the Phone
  Contract" and (11) of 2026-12-12 "Android Proximity Token Service"
- **Spec**: `AI/architect_spec_proximity_gui_status.md`
- **Matrix criteria**: PXY41–PXY46, PXA7 (new); PXY14 (widened: `soos-gui` may depend on
  `soos-proximity`)
- **Number**: 401–412 were claimed by parallel branches, so this walkthrough is 413.

## 1. Context

After #823 (pairing and calibration) and #824 (the Android token service), #682 still listed the
proximity state in the GUI, two minor findings of the #824 review and two suggestions of the #823
review. This slice finishes every code item, so only hardware validation remains.

## 2. Change

- **Shared labels** (`crates/proximity/src/status.rs`): `GateView` and `gate_view` (from the pure
  `decide`), `gate_effect` (the long `soos-admin` labels, moved unchanged), `GateView::short_label`,
  `pairing_label`, `phone_label`, `bluetooth_label`. Fixed texts, no digit, no address or key.
- **`soos-admin`**: `gate_effect` is re-exported from `soos-proximity`; the `Proximity Gate:` line
  of `soos-admin status` names the pairing; `soos-admin proximity status` shows the calibrated
  thresholds (`Thresholds:`, JSON `thresholds`).
- **Daemon status file** (`crates/daemon/src/proximity/status_file.rs`): the temporary file takes
  the group of the runtime directory (`fchown` on the open descriptor before the rename), so the
  record is `root:soos 0640` like `/run/soos`. A failed `fchown` keeps the creator's group.
- **Daemon BlueZ lookup** (`crates/daemon/src/proximity/bluez.rs`): the pairing side's rule (one
  match, or the single bonded one among several; anything else gives no reading), and a 3 s
  not-found cache (`LookupThrottle`, one `Option<Instant>`, cleared on reset).
- **GUI** (`crates/gui/src/proximity_status.rs`, `app.rs`): a bounded, non-following,
  non-blocking reader of `/run/soos/proximity-status`, `proximity_rows` / `shown_rows`, and a 2 s
  `ProximityPoll`. The telemetry card shows `Proximity Phone:` and `Proximity Gate:` only while the
  daemon publishes a status. The README capture uses `ProximityPoll::disabled`, so the committed
  screenshots do not change.
- **Android** (`ProximityService.kt`): `enterForeground()` falls back to the plain
  `startForeground` below Android 14 and otherwise returns `false` (the service stops); the
  Keystore key is made on a single-thread executor and `serve(key)` opens the GATT server on the
  main thread. The three proximity Kotlin files stay under the 600-line cap of ATW2 (598 lines).
- **Docs**: the passive-scanner note and the Android behaviour in `Docs/PROXIMITY_PAIRING.md`;
  status, labels and lookup in `Docs/PROXIMITY_CRATE.md`; `Docs/GUI_APPLICATION.md` §1g;
  `Docs/DAEMON.md` §8; the matrix note "Still open on #682: hardware validation only".

## 3. Tests

- `crates/proximity/tests/it/status_tests.rs`: PXY41 (three tests).
- `crates/admin-cli/tests/proximity_status_tests.rs`: PXY42 (two tests).
- `crates/daemon/tests/it/proximity_gate_tests.rs`: PXY43 (the directory is moved to a
  supplementary group of the test user, so the file must be re-grouped).
- `crates/daemon/src/proximity/bluez.rs` unit tests: PXY44 (ambiguity, throttle).
- `crates/gui/src/proximity_status.rs` unit tests: PXY45 (reader, rows, hidden while off, poll).
- `soos-invariants`: PXA7 (`android_proximity_contract`), PXY46 (`proximity_pairing_contract`).

Changed assertion (owner scope of #682, recorded in the ADR amendment): PXY14
`ALLOWED_CONSUMERS` `["crates/daemon/Cargo.toml", "crates/admin-cli/Cargo.toml"]` →
`[..., "crates/gui/Cargo.toml"]`. No other assertion changed.

## 4. Verifiable only on CI or hardware

- CI: the Kotlin compiles and the JVM tests run in the `Android (release build)` job (no SDK on
  the development host).
- Hardware: the nine checks of the matrix note "Still open on #682" (a real bond on Android 12, 13
  and 14+, the key read with StrongBox and the TEE fallback, desk calibration and address
  rotation, walk-away and return, Bluetooth off on either side, the status readable without root on
  an installed system, Android 14+ start with a revoked permission, the shortcut and notification,
  and `unpair`).
