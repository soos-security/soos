# Walkthrough 419 — Intruder alarm Part 6: the runtime-record retry no longer wears the flash

- **Date**: 2026-12-13
- **Issue**: GitHub #743 follow-up (auditor pre-existing finding 3 of walkthrough 411, and the
  optional K8 note of the Part 5 candid review) — **Branch**: `fix/lights-restore-retry-bound`
- **Spec**: `AI/architect_spec_intruder_alarm.md` Part 6 (revision 1, `1fd12516`, §6.0 to §6.10;
  plan evaluation APPROVED at `19456805`); audit `AI/auditor_constraints_intruder_alarm_6.md`
  (constraints 1 to 18, CLEARED); red contract `733af752`
- **ADR**: amendment line of 2026-12-13 under ADR 2026-12-12 "Intruder Alarm Lights Through
  OpenRGB in the New soos-lights Crate" (the C11 posture is unchanged, it is now enforced on the
  idle path); one sentence on ADR 2026-12-13 "UPower Keyboard Backlight Fallback of soos-lights in
  the New soos-kbd-backlight Crate" (R6-2)
- **Matrix criteria**: ITA62, ITA63
- **Number**: 418 is taken by the parallel PR #834 (`418_lockstatus_mode_flags.md`); 419 is free.

## 1. The defect

`restore_device` (`lifecycle.rs:358-432` on `ec461395`) writes `UPDATEMODE` (plus `UPDATELEDS`
for a per-LED mode), re-reads and retries once (C13). The service loop kept a failed record and
called the stateless `recover_once` every `RESTORE_RETRY_MS` (5 s) for an hour. For a saving
device (the Legion `Static`, `MODE_FLAG_AUTOMATIC_SAVE`, `driver.rs:93`) whose restore never
verifies, that is up to 2 + 720 × 2 = **1,442 `UPDATEMODE` per hour**, each one a firmware flash
write, against the C11 posture "two saving steps per activation" (amended by Part 3b). The base
copy replay (`recover_base_copy`, `:766-846`) was already bounded but did not know the runtime
outcome, so it could write the same device once more in the same process.

## 2. The rule (R6-1)

In one `soos-lights` process a saving entry gets at most **one restore attempt from the idle
replays** (startup, the pending retry, the base copy), and none once any restore of it, the
activation's own restore included, sent its `UPDATEMODE` and did not verify. After that the idle
passes only read the device: resolved silently when it shows its snapshot, else kept with no
write until the record's hour ends, a new activation restores it, or the process restarts.

- **Saving**: the auto-save flag of the device's mode at the entry's index as read, **or** of the
  stored mode record.
- **Attempt** (F3): the first `conn.send(&mode_packet)` returned `Ok`. Anything earlier (server
  down, negotiation, enumeration, device absent, a refused stored mode, a driver not ended by the
  deadline, the owner check) spends nothing and keeps the 5 s retry.
- **Memory**: `SavingGuard`, one per process (created in `run_loop`, never persisted), keyed by
  the 64-hex identity hash shared by the runtime record and the base copy; at most 64 ids, then
  saturated (every saving entry held, WARN `light saving restore memory full` once).
- **Who consults**: the startup `recover_once_with`, the pending `recover_once_with` and
  `recover_base_copy`. **Who does not**: `Activation::deactivate_with`, which always writes (the
  activation's own step of the C11 budget) and feeds the memory.

## 3. Implementation (`crates/lights/src/lifecycle.rs` only)

- `SavingGuard` (`is_spent`, `len`, `is_empty`, `spend`, `clear`), `SAVING_GUARD_MAX =
  2 * MAX_CONTROLLERS as usize`, `WARN_SAVING_RESTORE_HELD`, `WARN_SAVING_GUARD_FULL`.
- `restore_verdict(saving, first_send_ok, verified)` is the pure classifier: verified →
  `Restored`; else saving and an attempt → `SavingUnverified`; else `Failed`. `restore_device`
  has its single production call site: the two-pass write loop no longer returns early, it sets
  one `first_send_ok` flag at the first `Ok` `UPDATEMODE` send (never reset), records `verified`
  or an I/O error and `break`s; every post-encoding return is then derived from the verdict.
  `Restore::SavingUnverified` is constructed only there. The existing WARN `light device restore
  unverified <index>` is unchanged (logged only when both passes completed without an I/O error);
  a `SavingUnverified` return adds WARN `light saving restore not repeated <index>`.
- `restore_device` gains `spent: bool`: after `shows_snapshot` (a spent entry that shows its
  snapshot is resolved read-only) and the stored-mode checks, `saving && spent` returns
  `Restore::Held` before any send.
- `restore_all` gains `spent: &[bool]` (read before the scope, `get(pos)` with a `false`
  default); the guard is never touched inside the restore threads. `feed_guard` walks the results
  after the scope: `SavingUnverified` spends, `Restored` clears.
- `settle`: `Held` and `SavingUnverified` are unresolved like `Failed`; WARN `light device
  restore failed` only when a `Failed` or `SavingUnverified` result exists (an all-held pass is
  silent).
- `recover_once_with` holds the former body of `recover_once` and returns the new
  `RecoveryOutcome::Held` when entries remain and every unresolved one is `Held`;
  `recover_once` is `recover_once_with` with a fresh memory, `deactivate` is `deactivate_with`
  with a fresh memory, so every existing contract is unchanged.
- `Pending` gains `delay_ms`: `Kept` keeps the 5 s cadence and resets the delay, `Held` schedules
  `delay_ms` then doubles it up to `COPY_RETRY_MAX_MS` (5, 10, 20, 40, 80, 160, 300 s). The
  `#[doc(hidden)]` seam `pending_delays_ms` drives the real `after_recovery` from one fixed
  `Instant` (no copy of the arithmetic). `since` is kept, so `RESTORE_MAX_AGE_S` is untouched.
- `recover_base_copy` gains `guard`: the no-I/O early return also skips spent ids; a matched
  spent entry is kept with no write **before** the base-off-state check (F1: whatever the device
  shows); the replay itself passes `spent = false`; `SavingUnverified` inserts into
  `CopyState.failed` and spends, `Restored` clears.
- `run_loop` creates one `saving_guard` next to `copy_state` and passes it to the startup and
  pending `recover_once_with`, both `recover_base_copy` calls and both `Active::end` calls (which
  now uses `deactivate_with`). The panic path of `run` and `probe flash` keep `deactivate()`.
- **R6-2 (K8)**: the keyboard record replay condition is now `active.kbd.is_none() &&
  !openrgb_laptop && kbd_replay.next...`, with `openrgb_laptop` computed at the replay check after
  both branches (F4), so the replay runs in the very tick where the OpenRGB activation ended,
  after its restore: UPower is the last writer.

## 4. What the user sees

For a Legion whose restore never verifies, once per process:

```
light device restore unverified 0
light saving restore not repeated 0
light device restore failed
```

then nothing on the held passes. The device keeps what the failed restore left, most often the
last alarm frame in its non-saving mode (`Direct`, red or black), or the right mode with partial
colours when `UPDATEMODE` went through and `UPDATELEDS` did not, until the owner sets the lighting
once (OpenRGB GUI or vendor tool), the next alarm's restore, or the next start (after a reboot,
the base copy replay). A held entry later found showing its snapshot is resolved silently.

## 5. Tests and evidence

Contract `733af752` unchanged (`git diff 733af752 -- crates/lights/tests` is empty). Only the
OpenRGB fake server on loopback and the `soos-kbd-backlight` fake bus were used: nothing audible,
no real light, no real system bus.

- `cargo test --locked -p soos-lights --all-features --no-fail-fast`: every binary green
  (lifecycle 43, base copy 12, kbd 81, the rest unchanged).
- Constraint 14, real-time tests (R6-T9, R6-T13, R6-T14, R6-T15, R6-T16), 10 consecutive runs:
  10/10 green (5 tests per run, the loop of constraint 14).
- `kbd_tests`, `lifecycle_tests` and `base_copy_tests` unfiltered, 10 consecutive runs:
  10/10 green (136 tests per run: 43 + 12 + 81).
- Invariants (filters `lights`, `intruder_alarm`, `kbd_backlight`): 15, 34 and 11 passed, on a `soos-invariants` binary rebuilt from this worktree (`cargo clean -p soos-invariants`: the shared target directory had reused one built from another worktree, which reads that worktree's files).
- Workspace gate: `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets --all-features -D warnings` clean except the pre-existing local lint `crates/daemon/tests/status_memory_locked_tests.rs:69`; workspace tests split as on this host (all features without `soos-inference-ort`, `soos-vision`, `soos-daemon`, `soos-enrollment-cli`, `soos-gui`; then those five with `system-onnxruntime`): 114 failing names, identical to the `main` baseline of this host (sandbox and Nix-shell causes: setup, install and packaging script contracts, `systemd-creds`, `remote serve --check`); none new, none in `soos-lights`.

## 6. Residuals and follow-ups

- **R-9** (`Docs/LIGHTS_CRATE.md` §10): the memory is per process; a unit restart or a new login
  gives one more attempt each (at most 5 in a `Restart=on-failure` crash loop); after a logout
  without a reboot the copy entry is dropped (R-7 family); verification compares the mode only
  (F6), so a restore whose per-LED colours were lost counts as restored.
- **Follow-up (auditor P-3, not fixed):** `restore_all` maps a panicked restore thread (a join
  error) or a failed spawn to `Failed`, which does not spend a saving entry. `restore_device` has
  no panic path today, so this is theoretical; a future change that adds one would reopen the
  unbounded retry for that entry. Fix then by mapping a join error on a saving entry to a spent
  outcome (or by spending conservatively when the thread result is unknown).
