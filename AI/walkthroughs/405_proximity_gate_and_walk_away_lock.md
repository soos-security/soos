# Walkthrough 405 — Proximity gate and walk-away lock

- **Date**: 2026-12-12
- **Issue**: GitHub #683 (epic #681), with the daemon wiring and the `soos-admin` state left open on
  #682 — **Branch**: `feat/proximity-phone-gate`
- **Owner decisions** (2026-12-12, posted on #681 and #683): the gate and the walk-away lock
  together; the phone first; **Bluetooth off or broken ignores the gate** (not fail closed, logged
  once, shown in `soos-admin status`); the gate also covers `sudo`, `su` and polkit; off by default
- **ADR**: 2026-12-12 "Proximity Gate and Walk-Away Lock" (amends the foundation ADR's fail-closed
  answer to Q2 and the adapter ADR's "not wired")
- **Spec**: `AI/architect_spec_proximity_gate.md`
- **Matrix criteria**: PXY22–PXY31 (new), PXY20 and PXY21 (widened)
- **Number**: 401–404 were claimed by parallel branches, so this walkthrough is 405.

## 1. Context

Walkthroughs 360 and 372 delivered the pure `soos-proximity` crate, the BlueZ adapter seam, the
monitor and the pairing store, deliberately not wired. This change wires them: the daemon follows
the paired phone and uses the result to refuse face and presence unlock (the gate) and to lock the
session when the phone leaves (the walk-away lock). Both only remove rights.

## 2. Change

- `soos-proximity` (pure, still `std` only):
  - `gate`: `GateMode`, `GatePath`, `AdapterHealth`, `PairingState`, `GateDecision`, `decide`. The
    decision order is coverage, pairing, adapter, state. `Off`, `Missing` and `Broken` adapters are
    `Ignored`; an invalid pairing refuses; with a working adapter only `Near` allows.
  - `walk_away`: `WalkAwayTimer` (10–600 s, default 30), one fire per departure, armed by `Near`.
  - `status`: the canonical runtime status record (`encode_status` / `decode_status`).
- `soos-daemon`:
  - `[proximity]` (`gate`, `walk_away_lock`, `walk_away_delay_s`), `deny_unknown_fields`, errors
    name the key only; `ProximitySettings`.
  - `proximity::gate::ProximityGate` (lock-free shared handle) and `load_pairing`.
  - `ProximityMonitor::health()` and `health_of(BluezError)`.
  - `proximity::locker`: `SessionLocker`, implemented for `ZbusLogind` with logind `LockSession` on
    every unlocked seat session (the dedicated `ZbusLogind::lock_session`, bounded).
  - `proximity::runner::ProximityRunner`: polls every second, updates the gate, emits one
    `HealthNotice` (and one log line) per adapter change, fires the walk-away lock under a 3 s bound,
    writes `/run/soos/proximity-status` (`0640`, atomic) on change and removes it on stop.
  - Dispatcher step 6e'' (after lost mode, before elevation, the deadline, the reservation and any
    camera wake): a refusal answers `Unavailable`/`PolicyRefused` (PAM module: `PAM_IGNORE`).
  - Presence worker step 7c (`SkipReason::ProximityGate`, new in `soos-presence-core`) and a
    re-check before `UnlockSession` (`ScanOutcome::ProximityRefused`).
  - `main.rs`: loads the pairing when `[proximity]` is enabled, wires the gate into the dispatcher
    and the worker, starts the runner after `READY=1` only with a paired phone, stops it within
    500 ms at shutdown.
- `soos-admin-cli`: `proximity::read_runtime`, `gate_effect`, `runtime_summary`;
  `proximity status --runtime-dir` reports `gate_effect`, `walk_away_lock`, `state`, `adapter`;
  `soos-admin status` prints a `Proximity Gate:` line (upper-case `IGNORED (...)` when Bluetooth is
  off, missing or broken).
- `pam_soos.so`: unchanged (no dependency, no Tokio, same deadline).

## 3. Tests

- `crates/proximity/tests/it/gate_tests.rs` (PXY22), `walk_away_tests.rs` (PXY23, with a property
  test), `status_tests.rs` (PXY24).
- `crates/daemon/tests/it/proximity_gate_tests.rs` (PXY25–PXY29): the `PhoneDouble` BlueZ mock and
  the `LockerDouble` lock mock drive the runner; the dispatcher and the presence worker run over the
  shared `SpyCamera` pipeline (zero wakes, captures, inferences and attempts on a refusal).
- `crates/admin-cli/tests/proximity_status_tests.rs` (PXY30, appended).
- `soos-invariants::proximity_adapter_contract` (PXY21 widened, PXY31 new),
  `presence_unlock_contract` (one `"LockSession"` literal allowed, in `ZbusLogind::lock_session`),
  `daemon_docs_contract` (`ProximityConfigFile` mapped to `[proximity]`).

## 4. Assertions changed (old → new)

- PXY21 `test_pxy21_module_is_not_wired_into_the_daemon` → `test_pxy21_module_is_wired_only_through_the_gate`:
  "no daemon-family source outside the module names `proximity`" → "only `lib.rs`, `main.rs`,
  `config.rs`, `dispatcher.rs`, `presence/worker.rs` and `presence-core/src/skip_reason.rs` may, and
  the dispatcher and the worker use only `ProximityGate` and `GatePath` (never the monitor, runner,
  adapter, store, locker or status writer)". Required by #683 (wiring is the issue).
- `presence_unlock_contract::test_pau_unlock_session_has_exactly_one_production_call_site`:
  `"LockSession"` was in the forbidden literal list → it is counted instead and must appear exactly
  once in the daemon family, in `crates/daemon/src/presence/logind.rs` (the dedicated
  `ZbusLogind::lock_session`; the first review round had it in `proximity/locker.rs`). Every other forbidden
  literal (`UnlockSessions`, `Unlock`, `LockSessions`, `SetLockedHint`, `TerminateSession`,
  `KillSession`, `ActivateSession`) and every `UnlockSession` assertion is unchanged. Required by the
  walk-away lock (ADR item (5)).
- `daemon_docs_contract::CONFIG_FILE_TABLES`: 13 → 14 entries (`ProximityConfigFile` →
  `proximity`); the assertion is unchanged.
- Candid review round (findings MINOR 1, MINOR 2, suggestion 3):
  - `test_pxy26_hanging_adapter_is_broken_and_bounded`: `GateIgnored(Broken)` and `Ignored`
    after one hanging poll → after `UNAVAILABLE_AFTER_FAILURES` (3) hanging polls, with no notice
    and `Refuse(Uncertain)` after each of the first two; every step stays bounded as before.
  - `test_pxy26_status_file_written_and_removed`: setup only, one `PoweredOff` poll → three, so the
    file reads adapter `Off`; the asserted values are unchanged.
  - PXY31 `test_pxy31_status_file_locker_and_runner`: `locker.rs` contains `"LockSession"` → it
    calls `.lock_session(` and holds no `"LockSession"` literal, `logind.rs` declares
    `pub async fn lock_session(&self, id: &SessionId)` and has no `manager_session_call`; the
    "never unlocks" and `DBUS_CONNECT_TIMEOUT_MS` assertions are unchanged.
  - New: `test_pxy25_stale_reading_and_dead_runner_refuse`,
    `test_pxy26_transient_adapter_errors_refuse_and_never_ignore`,
    `test_pxy26_dead_runner_closes_the_gate`, `test_pxy26_requested_stop_is_not_a_dead_runner`,
    `test_pxy26_stalled_runner_closes_the_gate`.
- PXY20 (`soos-admin proximity status`): no assertion changed; `probe(dir)` keeps "gate off, monitor
  not running" when no runtime view is given, and the CLI test passes because no status file exists.

## 5. What only hardware or CI can verify

- BlueZ on a real adapter: discovery filtered on the bonded identity address keeps `RSSI` fresh,
  `PoweredOff` / `NotReady` / `UnknownObject` map as expected when Bluetooth is toggled or the
  adapter is removed, and the thresholds (−65 / −80 dBm) suit a phone in a pocket.
- logind `LockSession` on a real seat session with each supported locker.
- None of this can be exercised end to end until `soos-admin proximity pair` exists: without a
  record the runner never starts and the status reads `IGNORED (no phone paired)`.

## 6. Remaining (plan)

1. `soos-admin proximity pair | unpair` (#682): BlueZ bonding, the soos GATT service check, the
   short confirmation code, nothing stored on failure; the daemon reads the pairing at start, so the
   command restarts it or asks for a restart.
2. Android app (#682): a foreground service advertising the soos service UUID and exposing the GATT
   characteristic with the Keystore (StrongBox) public key.
3. GUI state and, if the owner opts in, a lock-screen "Phone not nearby" state (#683 question 2).
4. Per-phone threshold calibration at pairing.
5. #684: the signed challenge unlock from the phone or a Wear OS watch.
