## Audit Constraints — Issue #743, Part 6 (bounded runtime-record retry)

Phase 3 audit of `AI/architect_spec_intruder_alarm.md` "Part 6 — Bounded runtime-record retry",
revision 1 (`1fd12516`, §6.0–§6.10, plan evaluation APPROVED at `19456805`). Scope: `soos-lights`
only (`crates/lights/src/lifecycle.rs`), its tests, `Docs/LIGHTS_CRATE.md`, the matrix, the ADR
register and walkthrough 419. Rules audited: R6-1 (per-process `SavingGuard`, one idle restore
attempt per saving entry, read-only checks with the 5 s → 300 s back-off, ≤ 64 ids then
fail-safe saturation, cleared on a verified restore, never consulted by an activation's own
restore), F1 (the base copy keeps a spent entry whatever the device shows, Docs residual R-9) and
R6-2 (the keyboard record replay waits while an OpenRGB activation drives a laptop device).

Red contract: commit `733af752`. Checked on 2026-12-13 in the worktree `soos-retry` with
`nix develop --command cargo test --locked -p soos-lights --all-features --no-fail-fast --test
lifecycle_tests --test base_copy_tests --test kbd_tests -- ita62 ita63` (`CARGO_TARGET_DIR` shared
with the main checkout). It compiles with zero warnings and fails on its assertions:
- `lifecycle_tests`: 11 failing, 2 passing. R6-T3 (non-saving keeps retrying) and R6-T4 (failure
  before any write is retried) pass on the stubs by design: they are regression guards against an
  over-eager guard. R6-T17 fails on its classifier half; its black-box half passes on the stubs
  (it guards against spending on a failure before the first send).
- `base_copy_tests`: R6-T15 and R6-T16 failing.
- `kbd_tests`: R6-T13 failing, R6-T14 passing by design (the replay beside a non-laptop
  activation must keep running).
- `tests/common/fake_server.rs` gains only the additive `close_on_controller_read` knob (default
  empty); no existing assertion changed. No dependency or `Cargo.lock` change.

Nothing ran against a real OpenRGB server, real lights, the real system bus or an audio device:
the OpenRGB fake server listens on loopback in the test process and the UPower bus is the
`soos-kbd-backlight` `fake_bus`.

### Facts verified for this audit

- `restore_device` (`lifecycle.rs:441-519` on this branch) returns `Failed` on every early check
  and on any send or re-read error, with no distinction between "nothing sent" and "sent". The
  first `conn.send(&mode_packet)` of the two-pass loop is the only point where an attempt starts.
- `restore_all` runs one scoped thread per record entry and maps a spawn failure or a join error
  to `Failed`. The guard therefore cannot be touched inside the threads; it must be read before
  (`spent: &[bool]`) and updated after the scope returns.
- `recover_base_copy` (`:849-929`) checks `in_base_off_state` before `state.failed`; the early
  return without I/O consults `state.failed` only. `forget_restored` (`:783`) edits the copy after
  an activation's restore.
- `after_recovery` (`:1541`) is private; the stub already folds `Held` into `Kept` (wrong values,
  replaced by the developer). `later()` saturates (`checked_add(..).unwrap_or(start)`).
- `Active::end` (`:1576`) is called on the stop path and when the signal stops; the panic path of
  `run` (`:1760-1777`) and `probe flash` (`probe.rs:294`) call `deactivate()` directly.
- The K8 replay check (`:1742`) runs after both the live and the idle branches; in the tick where
  the signal stops, `active.end()` has already taken `active.openrgb`.
- No `unwrap`/`expect`/`panic!`/`todo!`/`unreachable!` in `crates/lights/src/lifecycle.rs`;
  `crates/lights/src/lib.rs` keeps `#![forbid(unsafe_code)]`.
- No production code outside `lifecycle.rs` matches `RecoveryOutcome` (the new variant breaks no
  exhaustive match); the CLI only prints exit codes.
- The alarm signal of the K8 tests stays live for 30 s (`AlarmSignal::flashing(now, now)`, TTL
  35 s), longer than R6-T13's 8 s window and R6-T14's 12 s worst case.

### Rulings on the tester's resolved ambiguities

1. **R6-T17 (F3, classifier `restore_verdict`).** Accepted, with a routing constraint. Whether a
   socket send fails is a race against the peer's reset, so no black-box test can force a failed
   first send deterministically; the pure classifier pins the rule. The classifier alone does not
   prove that `restore_device` uses it, so constraint 3 makes the routing structural (one flag,
   one call, no other construction of `SavingUnverified`), and the routing is proven by the
   black-box tests that exercise every other input of the classifier through `restore_device`:
   `saving=true, first_send_ok=true, verified=false` → spent (R6-T1, R6-T5, R6-T6, R6-T16);
   `saving=false, first_send_ok=true, verified=false` → not spent (R6-T3); `verified=true` →
   cleared (R6-T2, R6-T7); failure before the first send → not spent (R6-T4, R6-T17 black box).
   A developer who bypassed the classifier would have to re-implement the same truth table and
   would fail constraint 3's grep. The candid reviewer checks the routing by reading the diff.
2. **R6-T12 (`pending_delays_ms`).** Accepted, provided the seam is not a second implementation
   of the schedule (constraint 8): it must drive the real `after_recovery` from a fixed `Instant`
   and report `next - now` of each step. A copy of the arithmetic would let `run_loop` drift from
   the tested schedule. R6-T9 is the loop-level cross-check (exactly 2 writes in 11 s).
3. **Real-time tests R6-T9, R6-T13, R6-T14, R6-T15, R6-T16.** Accepted. With the fix each asserts
   counts that do not depend on scheduling: R6-T9's held passes write nothing whenever they run;
   R6-T15/T16 wait for the HELD line, and the startup copy pass runs synchronously right after the
   runtime pass in the same thread (no I/O at all for an all-spent copy), so 500 ms is a wide
   margin; R6-T13's replay is already due when the signal stops (next at start + 5 s, the window
   ends at 8 s) and runs in that same tick after `active.end()`; R6-T14's replay is due at
   start + 5 s, after UPower is back (≤ 4 s). The residual timing risk is a host slower than
   `RESTORE_DEADLINE_MS` (5 s) for one C13 pair, shared with the existing ITA40/ITA54 real-time
   tests. Constraint 14 requires 10 consecutive green runs of these five tests.

## Audit Constraints — Issue #743, Part 6

| # | Constraint | Applies to (file::fn) | Verified by (test / lint / invariant / grep) |
|---|---|---|---|
| 1 | **No panic path.** No `unwrap`, `expect`, `panic!`, `unreachable!`, indexing or unchecked arithmetic in the new code. The saving flag reads the device mode with `current.modes.get(mode_index)` (never `[mode_index]`); the back-off uses `saturating_mul(2).min(COPY_RETRY_MAX_MS)`; deadlines use `later()`; the millisecond conversion in `pending_delays_ms` saturates (`u64::try_from(d.as_millis()).unwrap_or(u64::MAX)`; `unwrap_or` is allowed, `unwrap` is not). `spent[pos]` is read with `spent.get(pos).copied().unwrap_or(false)` (missing → `false`, §6.2). | `lifecycle.rs`: `SavingGuard`, `restore_device`, `restore_all`, `after_recovery`, `pending_delays_ms`, `recover_once_with`, `recover_base_copy` | `cargo clippy -p soos-lights --all-targets --all-features -- -D warnings` (workspace denies `unwrap_used`/`expect_used`/`indexing_slicing`/`arithmetic_side_effects`); grep `grep -nE '\.unwrap\(\|\.expect\(\|panic!\|unreachable!' crates/lights/src/lifecycle.rs` = 0 |
| 2 | **Bounded memory.** `SavingGuard::spend` inserts only when `!spent.contains(id) && spent.len() < SAVING_GUARD_MAX`; otherwise, when `id` is not held, it sets `saturated` and logs `WARN_SAVING_GUARD_FULL` only on the `false → true` transition. `clear` never clears `saturated`. `is_spent` = `saturated \|\| spent.contains(id)`. `SAVING_GUARD_MAX = 2 * MAX_CONTROLLERS as usize` (64), written as that expression or with a compile-time assertion tying the two. No other growing collection is added (no per-attempt counter map, no Vec of timestamps). | `lifecycle.rs::SavingGuard` | R6-T10, R6-T11; review |
| 3 | **Attempt = first `UPDATEMODE` send that returned `Ok` (F3), routed through the classifier.** In `restore_device`: one local `first_send_ok: bool`, `false` until the first `conn.send(&mode_packet)` of the first pass returns `Ok`, then `true` for the rest of the call (later sends, the re-read and the C13 retry never reset it). Every return after the encode step (each send error, each re-read error, the verified return and the final unverified return) derives its `Restore` from `restore_verdict(saving, first_send_ok, verified)` (`Restored` → `Restored`, `SavingUnverified` → `SavingUnverified`, `Failed` → `Failed`). `Restore::SavingUnverified` is constructed nowhere else; `restore_verdict` has exactly one production call site, inside `restore_device`. `restore_verdict(_, _, true) == Restored` whatever the other inputs. The early returns before the first send (open, locate, `shows_snapshot`, the stored-mode checks, encoding) are unchanged and never spend. | `lifecycle.rs::restore_device`, `restore_verdict` | R6-T17 (classifier and black box), R6-T1, R6-T3, R6-T4, R6-T5, R6-T16; grep `grep -n 'restore_verdict(' crates/lights/src/*.rs` = definition + 1 call in `restore_device`; grep `grep -n 'Restore::SavingUnverified' crates/lights/src/lifecycle.rs` shows no construction outside the verdict mapping; candid review |
| 4 | **Saving entry and hold order.** `saving = current.modes.get(mode_index).is_some_and(auto_saves) \|\| auto_saves(&mode)` (device flag as read **or** stored record flag). `Held` is returned only when `saving && spent`, after `shows_snapshot` (a spent entry that shows its snapshot is `Restored`, read-only) and after the stored-mode checks, and strictly before any `conn.send`. A `Held` call performs only the open, the locate and its reads: zero `UPDATEMODE`, zero `UPDATELEDS`. A non-saving entry returns exactly what it returns today (spent or not). | `lifecycle.rs::restore_device` | R6-T1, R6-T2, R6-T3, R6-T8; review |
| 5 | **Guard updated outside the restore threads.** `restore_all` takes `spent: &[bool]` (read before the scope); the guard is never shared with, locked by or moved into the scoped threads. After `restore_all` returns, the caller walks `results` with the record entries: `SavingUnverified` → `guard.spend(&entry.id, log)`; `Restored` → `guard.clear(&entry.id)`; `Failed`/`Vanished`/`Held` → no change. A join error or spawn failure stays `Failed` (spends nothing; acceptable because `restore_device` has no panic path, constraint 1). | `lifecycle.rs::restore_all`, `recover_once_with`, `Activation::deactivate_with` | R6-T1, R6-T2, R6-T6, R6-T7; review |
| 6 | **Who consults, who feeds.** Consult (`spent = guard.is_spent(id)`): the startup `recover_once_with`, the pending `recover_once_with` and `recover_base_copy` only. `Activation::deactivate_with` passes `spent = false` for every entry (always writes, C11 budget of that activation) and feeds the guard (constraint 5). `deactivate()` = `deactivate_with(&mut SavingGuard::default())` and `recover_once()` = `recover_once_with(.., &mut SavingGuard::default())`, so their existing contracts are unchanged. `Active::end` takes `&mut SavingGuard` and calls `deactivate_with`; the panic path of `run` and `probe flash` keep `deactivate()`. `forget_restored` is unchanged. | `lifecycle.rs::Activation`, `Active::end`, `run_loop`, `run`; `probe.rs` | R6-T6, R6-T7; all ITA40/ITA50/ITA54/ITA57 tests unchanged and green; grep `grep -n 'deactivate_with\|recover_once_with' crates/lights/src/lifecycle.rs` |
| 7 | **`RecoveryOutcome::Held` only when nothing was written and only `Held` entries remain.** `recover_once_with` returns `Held` iff `report.failed > 0` and every unresolved result is `Restore::Held`; any `Failed` or `SavingUnverified` in the pass → `Kept` (5 s cadence kept for a non-saving entry, §6.3). Every early return of `recover_once` (I/O error, other port, owner refused, open/negotiation/enumeration failure, other protocol) stays `Kept`; `NoRecord`/`Dropped`/`Restored` unchanged. A fresh guard never yields `Held`. | `lifecycle.rs::recover_once_with` | R6-T1, R6-T5, R6-T6, R6-T8, R6-T9; existing ITA40 tests |
| 8 | **Back-off is the real `after_recovery`.** `Pending` gains `delay_ms`, `Pending::new` sets `RESTORE_RETRY_MS`. `Kept` → `next = later(now, RESTORE_RETRY_MS)`, `delay_ms = RESTORE_RETRY_MS`; `Held` → `next = later(now, delay_ms)` then `delay_ms = delay_ms.saturating_mul(2).min(COPY_RETRY_MAX_MS)`; `since` kept across both (a missing `Pending` starts at `now` with `RESTORE_RETRY_MS`); `NoRecord`/`Restored`/`Dropped` → `None`. `pending_delays_ms` is `#[doc(hidden)]`, pure, and calls `after_recovery` on a local `Option<Pending>` with one fixed `Instant`, reporting `next.saturating_duration_since(now)` in ms per step (a step that leaves `None` reports `0`, documented in its doc comment). It contains no copy of the doubling arithmetic. | `lifecycle.rs::Pending`, `after_recovery`, `pending_delays_ms` | R6-T12, R6-T9; grep: `pending_delays_ms` body contains `after_recovery(` and no `saturating_mul` |
| 9 | **`RESTORE_MAX_AGE_S` untouched.** The monotonic `since` bound in `run_loop` and `replay_decision`'s wall-clock drop run before any pass, held or not; `Held` never resets `since`. No new timer, thread, connection kind or file. Held passes per record ≤ ~17 per hour, each one connection + one enumeration + one restore connection per entry (≤ `MAX_RECORD_DEVICES`). | `lifecycle.rs::run_loop`, `recover_once_with` | Review; existing `test_ita40_replay_older_than_one_hour_dropped` green |
| 10 | **Base copy (F1, shared memory).** `recover_base_copy(options, log, state, guard)`: (a) the early return without I/O is `copy.devices.iter().all(\|d\| state.failed.contains(&d.id) \|\| guard.is_spent(&d.id))`; (b) for a matched entry, `guard.is_spent(&entry.id)` is checked **before** `in_base_off_state` and keeps the entry with no write and no drop whatever the device shows; (c) `restore_device` is called with `spent = false`; `SavingUnverified` → `state.failed.insert` **and** `guard.spend`; `Restored` → `guard.clear` + the existing INFO; `Failed`/`Vanished` unchanged; `Held` cannot occur (spent = false) and is mapped like `Failed` if it ever does (no `unreachable!`). A spent entry never causes a copy rewrite (`changed` stays `false` for it). | `lifecycle.rs::recover_base_copy`, `run_loop` | R6-T15, R6-T16; existing ITA54 tests green (`test_ita54_copy_replay_backs_off_and_warns_once` in particular) |
| 11 | **One guard per process, tick order kept.** `run_loop` creates exactly one `SavingGuard::default()` next to `copy_state`, passes the same `&mut` to the startup `recover_once_with`, the startup `recover_base_copy`, the pending `recover_once_with`, the idle `recover_base_copy` and every `active.end(..)` (signal stop and the stop flag). The runtime-record pass stays before the copy pass in the startup block and in the idle tick. The guard is never persisted, never written to a file and never logged. | `lifecycle.rs::run_loop` | R6-T9, R6-T15, R6-T16; grep `grep -c 'SavingGuard::default()' crates/lights/src/lifecycle.rs` (the one in `run_loop` plus the fresh ones of `recover_once`/`deactivate`) |
| 12 | **Logs: fixed text + index, once per state.** `WARN_SAVING_RESTORE_HELD = "light saving restore not repeated"` and `WARN_SAVING_GUARD_FULL = "light saving restore memory full"`. The HELD line is `with_index(WARN_SAVING_RESTORE_HELD, index)`, logged in `restore_device` only on a `SavingUnverified` return, right after the unchanged `light device restore unverified <index>` when that one applies (a send or re-read error after the first send logs HELD alone). `settle` logs `light device restore failed` only when at least one result is `Failed` or `SavingUnverified`; a pass whose unresolved entries are all `Held` logs nothing; a spent copy entry logs nothing. No new INFO. No name, serial, location, colour, mode name or identity hash in any line (L7, Part 3 C29). | `lifecycle.rs::restore_device`, `settle`, `SavingGuard::spend`, `recover_base_copy` | R6-T1 (counts 1/1 over three passes), R6-T6, R6-T9, R6-T11, R6-T15, R6-T16; existing log-content guards of `lifecycle_tests.rs` (forbidden words); invariants filter `lights` |
| 13 | **R6-2, evaluated at the replay check.** The keyboard replay condition becomes `active.kbd.is_none() && !openrgb_laptop && kbd_replay.next.is_some_and(\|t\| now >= t)` with `let openrgb_laptop = active.openrgb.as_ref().is_some_and(Activation::drives_laptop);` computed on the line before it, after both branches; never the `laptop` binding of the live branch. `kbd_replay.next` and `delay_ms` are not modified while the replay waits (no busy re-scheduling, no extra keyboard write). The hand-over (`INFO_KBD_LEFT_TO_OPENRGB_LAPTOP`, `kbd_replay.soon()`) is unchanged. | `lifecycle.rs::run_loop` | R6-T13, R6-T14; existing `test_ita57_l7_handover_when_a_laptop_controller_appears` green |
| 14 | **Determinism of the real-time tests.** R6-T9, R6-T13, R6-T14, R6-T15 and R6-T16 pass 10 consecutive times: `for i in $(seq 10); do cargo test --locked -p soos-lights --all-features --test lifecycle_tests --test base_copy_tests --test kbd_tests -- test_ita62_loop_holds test_ita62_copy test_ita63_k8 \|\| break; done`, one heavy build at a time, never under a short `timeout`. A flaky run is fixed in production code, never by changing a test (Zero Test Weakening). | the five tests | 10/10 log in the developer report and walkthrough 419 |
| 15 | **No flash-wearing loop anywhere.** No path writes a saving mode more than once per idle replay per process after a spent attempt: (a) the activation path is unchanged (base-off + its own restore per activation, C11 as amended by 3b; `next_activation` retries only `activate_with`, which writes nothing before its record, C17); (b) `deactivate_with` writes once per activation, never in a loop; (c) the keyboard path writes UPower brightness, not OpenRGB flash, and R6-2 only defers it; (d) no new retry is added inside `restore_device` (still one C13 retry: ≤ 2 `UPDATEMODE` + ≤ 2 `UPDATELEDS` per call). | `lifecycle.rs` | R6-T1, R6-T5, R6-T9, R6-T16 (write counts); review |
| 16 | **No test change; additive support only.** `git diff 733af752 -- crates/lights/tests` stays empty in the developer commit, except purely additive test-support code in `tests/common/` that changes no existing assertion (none is expected). Every pre-existing `soos-lights` test stays green unchanged (§6.7: no migration). | `crates/lights/tests/` | `git diff`; `cargo test --locked -p soos-lights --all-features --no-fail-fast` |
| 17 | **Gate.** `cargo fmt --all -- --check`; `cargo clippy --locked -p soos-lights --all-targets --all-features -- -D warnings`; `cargo test --locked -p soos-lights --all-features --no-fail-fast`; `cargo test --locked -p soos-invariants -- lights intruder_alarm kbd_backlight` (the contracts that read `crates/lights`); the workspace gate once before the commit per AGENTS.md. No new dependency (`Cargo.lock` unchanged), `#![forbid(unsafe_code)]` kept. | `soos-lights`, `soos-invariants` | CI commands |
| 18 | **Docs and records state the residuals.** `Docs/LIGHTS_CRATE.md` §5, §7, §10 (L5, new R-9: per-process memory, `Restart=on-failure` gives at most 5 more attempts in a crash loop, what a held device shows, reboot vs logout path, mode-only verification), §11 (R6-2, K8 text); matrix ITA62/ITA63; the ADR amendment lines of §6.8; walkthrough `419_lights_bounded_restore_retry.md`. English only. | `Docs/`, `AI/` | Traceability phase; candid review |

### Pre-existing violations found (not introduced by this change)

- P-1 (fixed by this part): the unbounded saving rewrite of the pending retry (walkthrough 411
  auditor finding 3), up to 1,442 `UPDATEMODE` per hour per device.
- P-2 (fixed by this part): the K8 keyboard replay overlap during an OpenRGB laptop activation.
- P-3 (not fixed, recorded): `restore_all` maps a panicked restore thread to `Failed`, which a
  saving entry would not spend. No panic path exists in `restore_device` today (constraint 1), so
  this is theoretical; a future change that adds one would reopen the unbounded retry for that
  entry. No action required now.

### Residual risks (accepted by the spec, recorded)

- R-9: the memory is per process; a unit restart, a new login or a crash loop (systemd start
  limit 5 in 10 s) gives one more attempt each.
- A logout without a reboot after a spent restore drops the copy entry by the §3b.3a rule (R-7
  family); the owner sets the lighting once.
- Verification compares the active mode only (F6): a restore whose per-LED colours were lost is
  cleared and not looked at again.
- Saturation (65 distinct spent ids in one process) holds every saving restore of the idle
  replays for the rest of the process; no host reaches it (a record holds ≤ 32 devices).

### Clearance: CLEARED
