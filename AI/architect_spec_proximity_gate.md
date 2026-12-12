# Architect Spec — Proximity Gate and Walk-Away Lock (GitHub #683, with the wiring left on #682)

Epic #681. Branch `feat/proximity-phone-gate`. Walkthrough 405. ADR 2026-12-12 "Proximity Gate
and Walk-Away Lock". Matrix PXY22–PXY30.

## Owner decisions (2026-12-12, posted on #681 and #683)

1. The gate and the walk-away lock ship together.
2. The phone first; the watch later (#684).
3. Bluetooth off or broken: the gate is **ignored** (face and presence keep working). Not fail
   closed. Logged once per change, shown in `soos-admin status` and `soos-admin proximity status`.
   An adapter that is present but returns errors is "broken" and is ignored too.
4. The gate also covers `sudo`, `su` and polkit: it applies to every face `Auth`. It only restricts.
5. Off by default, opt-in through `daemon.toml`.

## Pure logic (`soos-proximity`, still `std` only)

### `gate` module

| Item | Meaning |
|---|---|
| `GateMode` | `Off` (default), `FaceAndPresence`, `PresenceOnly`; `parse` accepts exactly `off`, `face_and_presence`, `presence_only` (ASCII case-insensitive) |
| `GatePath` | `Face` (every PAM `Auth`, elevation services included), `Presence` |
| `AdapterHealth` | `Unknown` (no poll answered yet), `Working`, `Off` (powered off), `Missing` (no adapter, no BlueZ), `Broken` (timeout, bus error, malformed reply, BlueZ error) |
| `PairingState` | `NotPaired`, `Paired`, `Invalid` |
| `GateDecision` | `NotGated`, `Allow`, `Ignored(IgnoreReason)`, `Refuse(RefuseReason)`; `allows()` is `false` only for `Refuse` |
| `decide(GateInputs, GatePath)` | the table below |

Decision table, in order:

1. `mode` does not cover `path` → `NotGated`.
2. `pairing == NotPaired` → `Ignored(NotPaired)` (nothing to follow).
3. `pairing == Invalid` → `Refuse(PairingInvalid)` (fail closed: not a Bluetooth condition).
4. `health` is `Off` / `Missing` / `Broken` → `Ignored(AdapterOff | AdapterMissing |
   AdapterBroken)` (owner decision 3).
5. `health` is `Unknown` or `Working`: `Near` → `Allow`; `Uncertain` → `Refuse(Uncertain)`;
   `Away` → `Refuse(Away)`.

### `walk_away` module

`WalkAwayTimer::new(delay_s)` with `delay_s` in `10..=600` (default 30). `observe(now_ms, state,
health) -> bool` returns `true` exactly once per departure:

- starts disarmed; `Near` (with a working adapter) arms it;
- `Away` with `health == Working` starts the away clock (kept while `Away` holds);
- anything else (`Near`, `Uncertain`, an unavailable adapter) clears the away clock; only `Near`
  re-arms;
- fires when armed and `now - away_since >= delay`; firing disarms (never twice per departure);
- time is clamped monotonic like the machine.

### `status` module

Runtime status record written by the daemon, read by `soos-admin`: six canonical lines,
at most 256 bytes; `encode_status` / `decode_status`; anything else refused.

```text
soos-proximity-status v1
gate=<off|face_and_presence|presence_only>
walk_away=<off|on>
pairing=<not_paired|paired|invalid>
state=<near|uncertain|away>
adapter=<unknown|working|off|missing|broken>
```

## Daemon (`crates/daemon/src/proximity/`)

- `ProximityGate` (cheap `Clone`, atomics): mode, walk-away flag, pairing, state, health;
  `check(GatePath) -> GateDecision`, `update(state, health)`, `status()`.
- `ProximityMonitor::health()` → `AdapterHealth` from the last poll (`PoweredOff` → `Off`,
  `AdapterMissing` → `Missing`, every other `BluezError` → `Broken`).
- `SessionLocker` trait (`lock_unlocked_seat_sessions`), implemented for `ZbusLogind` (new
  bounded `LockSession` call); test double in the tests.
- `ProximityRunner<A, L>`: `step(now_ms)` polls the monitor, updates the gate, logs a health
  change once (`HealthNotice`), feeds the walk-away timer and calls the locker under
  `WALK_AWAY_LOCK_TIMEOUT_MS`; writes the status file on change. `run` steps every
  `PROXIMITY_POLL_INTERVAL_MS` until shutdown.
- Status file `<socket_dir>/proximity-status`, root-owned `0640`, atomic (`create_new`,
  `O_NOFOLLOW`, `rename`), removed at shutdown.
- `[proximity]` config: `gate`, `walk_away_lock` (bool), `walk_away_delay_s` (`10..=600`,
  default 30); `deny_unknown_fields`; a bad value is a hard config error naming the key only.
- Dispatcher step 6e'': after lost mode, before the elevation policy, the deadline, the
  reservation and any camera wake: `Refuse` → `Unavailable` / `PolicyRefused` (PAM_IGNORE,
  password).
- Presence worker step 7c (before lid, reservation, camera wake): `Refuse` →
  `SkipReason::ProximityGate`; re-checked right before `UnlockSession` → `ScanOutcome::
  ProximityRefused`.

## Admin

- `soos-admin proximity status` gains `--runtime-dir` (default `/run/soos`) and reports the
  runtime gate, monitor, state and adapter from the status file; unchanged when absent.
- `soos-admin status` prints one `Proximity Gate:` line from the same file (table output).

## Invariants

- PAM never links `soos-proximity`, zbus or a Bluetooth crate (unchanged).
- Only `main.rs`, `dispatcher.rs`, `config.rs`, `presence/worker.rs` and `lib.rs` name the
  proximity module outside it; the dispatcher and the worker use only `ProximityGate` and
  `GatePath`/`GateDecision`.
- No log call site names an address, RSSI, key, nonce, signature or path.

## Not in this slice (plan for the next PRs)

1. `soos-admin proximity pair | unpair` (BlueZ bonding, GATT service check, confirmation code).
2. Android foreground service advertising the soos service UUID and the GATT key characteristic.
3. GUI state; optional lock-screen "Phone not nearby" text (owner question 2 of #683 still open:
   the generic text stays).
4. #684 signed challenge unlock.
