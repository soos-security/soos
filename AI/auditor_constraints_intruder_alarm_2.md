## Audit Constraints — Issue #743, Part 2 (screen vignette)

Phase 3 audit of `AI/architect_spec_intruder_alarm.md` Part 2 (§2.1 to §2.8), as revised by
Revisions 5, 6, 7 and 7b. Part 0 and the owner answers are binding. Q9 is one of them: the strobe
stays the default, and photosensitivity is a recorded limit.

The red contract is commit `12c2362`:
- `crates/intruder/tests/alarm_signal_tests.rs` (tests 1 to 5);
- unit test 5b in `crates/intruder/src/state_file.rs`;
- unit tests 8(h'') and 8(h''') in `crates/remote/src/intruder.rs` (`mod light_tests`);
- `crates/remote/tests/intruder_light_tests.rs` (tests 6 to 12, 8(a) to 8(i), 8(h'), and the 200x
  smoke test);
- the additive fixture changes in `crates/remote/tests/common/intruder.rs` (`LightMode`,
  `LightRecorder`, `IntruderSpec.light`, `IntruderRig.light_dir`, `EngineProbe::arm_sleep`);
- module `ia2` of `tests/invariants/src/intruder_alarm_contract.rs` (tests 13 to 18).

The stubs: `alarm_signal.rs`; `Durability` and `write_atomic_owned` in `state_file.rs`;
`AlarmLight`, `FileLight`, `LightState`, `sync_light` and `clear_light_final` in `intruder.rs`;
`IntruderLightHook`, `with_intruder_light_dir` and `with_intruder_light_hook` in `server.rs`.

### Facts checked during the audit

- F-1. `stop_owned` (`intruder.rs:539`) neither steps the machine nor clears the ring owner when it
  stops a ring. After `run_engine`'s final `stop_owned(Shutdown)` (`:814`) and the
  `engine_failed` stop in `supervise` (`:773`), the machine is still `Ringing` and the owner is
  still `Intruder`. A `sync_light` placed there, as §2.3 items 2 and 3 say, computes
  `desired = true` and never clears. **The tester's ambiguity 2 is a real spec defect.** C9
  resolves it without any test change.
- F-2. After `engine_failed` no engine runs again: nothing ever steps `RingEnded`. If the light
  were only cleared and not closed, the next phone request (its final `sync_light`) would see
  `desired = true` and `shown = None`, and would **show the vignette again** with no end path
  left. C9 closes the light for good on that path.
- F-3. In 8(h'), `serve` aborts the engine while the probe blocks inside `block_in_place`. Tokio
  only cancels an aborted task at its next `Pending`. The rest of `on_tick` and, through the
  `closing` break, `run_engine`'s end (`stop_owned`, then the engine's terminal light call) can
  therefore still run after the probe wakes. That happens after `clear_light_final`. An engine
  terminal clear that ignores `closed` would record a second `clear`, and 8(h') would fail some
  of the time. C9 makes that call a no-op once closed.
- F-4. The 200x smoke test lets a phone request race the shutdown. If the engine's terminal clear
  did not close the light, a request between that clear and `clear_light_final` would re-show
  (`shows == 2`). C9 covers this too.
- F-5. `RingRuntime::owner` and the machine are `std::sync::Mutex`es, and both recover from
  poisoning. `sync_light` and `clear_light_final` are synchronous. The barrier test calls them
  from bare `std::thread`s, with no Tokio context.
- F-6. `soos-remote` runs on a `current_thread` runtime (`main.rs:585`). The engine already does
  a synchronous `read_state` on every tick (auditor constraint C6 of 1b).
- F-7. `create_temp` (`state_file.rs:166`) hard-codes `STATE_FILE_NAME` in the temp name.
  `fill_and_rename` always fsyncs the temp file, and `write_state` always fsyncs the directory.
- F-8. `AuditGate` interval: `INTRUDER_REFUSED_AUDIT_MIN_INTERVAL_MS` = 5 000 ms. The audit lines
  are `intruder_meta!` constants plus one `pub fn` each in `audit.rs`. No doc or invariant
  enumerates the intruder audit lines.
- F-9. The reader rule has no upper bound on `until − started`. A same-uid process can write
  `until_unix_ms = u64::MAX`, and the vignette then stays live until the next legitimate write.
  This is the V2 trust class (nuisance only, input is never blocked). But V2's wording ("at most
  35 s per write") is then false (C17).
- F-10. `soos-intruder` already depends on `serde`, `serde_json`, `libc` and `nix`. Part 2 adds
  no dependency, and the manifest is unchanged, so `test_ia1b_intruder_dependencies_are_exact`
  and `test_ia1b_only_remote_and_gui_depend_on_intruder` hold.

### Judgement of the tester's ambiguities

1. **Public builders `with_intruder_light_dir` and `with_intruder_light_hook`: accepted.** They
   are Rust API of the `soos-remote` library, in the same class as the existing public test hooks
   `with_intruder_engine_probe`, `with_random` and the clocks. No configuration key, environment
   variable, IPC message or HTTP route can reach them, so the runtime attack surface does not
   grow. Two safeguards remain:
   - production never wires the hook (C12);
   - every write re-validates the directory, whatever path is passed (C3).
2. **Shutdown and `engine_failed` leave `desired` true: a confirmed spec defect (F-1, F-2).** The
   developer follows C9. The tolerance of 8(h), 1 or 2 clears, is accepted: C9 gives exactly 2
   there (the engine's terminal clear, then the unconditional final one). The safety properties
   are still asserted: the light ends cleared and `shows == 1`. 8(i) gets exactly one clear,
   because `serve` does not exit in that test.
3. **Test 12 makes the directory group-writable after start-up: accepted.** The start-up clear
   succeeds, so the one gated line comes from the failed `show`. The test stays deterministic
   because a failed `show` is not retried (C11).
4. **`activeFocusOnTab: false` pinned, and `ringing(10).is_live(0)`: accepted.** The first is
   literally in the §2.4 snippet, so pinning it is stricter, not a change. A saturating
   `started − SKEW` is the only panic-free `u64` reading. QML's real-number arithmetic gives the
   same verdict (−990 ≤ 0).

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | `write_atomic_owned` is the only temp, rename and directory code. `write_state` keeps its exact behaviour: <br>• directory check `is_dir && uid == uid && mode & 0o022 == 0`, else `UnsafeDir`; <br>• temp file `create_new`, `0o600`, `O_NOFOLLOW` and `O_CLOEXEC`, with its uid and mode re-checked; <br>• `write_all`; <br>• `Synced`: fsync of the temp file; <br>• rename; <br>• `Synced`: directory fsync (a failure there is `Io`, and the complete file stays in place); <br>• on any error before or during the rename, the temp file is removed. <br>`write_state` passes `Synced`, `write_alarm_signal` passes `Volatile`. | `crates/intruder/src/state_file.rs::{write_atomic_owned, write_state, create_temp, fill_and_rename}` | the existing 16 state-file tests unchanged; 5b; tests 5 |
| C2 | The temp name is built from the `name` argument (`.{name}.{pid}.{nanos}.{attempt}.tmp`), never from `STATE_FILE_NAME` (F-7). Bounded at `TEMP_ATTEMPTS`. | `state_file.rs::create_temp` | review; test 5 (directory empty after an error) |
| C3 | `write_alarm_signal` re-validates the directory on **every** write (uid and `0o022`). It never follows a planted link: the temp file is `O_NOFOLLOW`, and `rename(2)` replaces the link itself. There is no `chmod` after the write, no read-back, and no fsync. | `crates/intruder/src/alarm_signal.rs::write_alarm_signal` | tests 5 (0600, symlink replaced and its target unchanged, `UnsafeDir` for `0o770`/`0o702`/`0o777`, foreign uid) |
| C4 | The fsync counter (`cfg(test)` thread-local) is incremented **next to each real `sync_all` call**, on success, and never where `Durability` is merely matched. A counter that counts intentions would make 5b meaningless. | `state_file.rs` | 5b; review |
| C5 | Parsing is bounded and panic-free. `bytes.len() > MAX_ALARM_SIGNAL_BYTES` gives `None` **before** `serde_json`; then `serde_json::from_slice` with `deny_unknown_fields`, and any error gives `None`. `ringing()` uses `saturating_add(ALARM_SIGNAL_TTL_MS)`. `is_live` = `v == ALARM_SIGNAL_VERSION && ringing && started.saturating_sub(SKEW) <= now && now < until`, with no `-`/`+` on `u64` (`arithmetic_side_effects`). `idle()` is `v: 1`. The five constant lines keep their exact shapes (test 13/14 read them as text). | `alarm_signal.rs` | tests 1 to 4; clippy `-D warnings` |
| C6 | `sync_light(&self, now_us)` is synchronous. It **first** locks `light_shown` (recovering from poison with `PoisonError::into_inner`, never `unwrap`). If `closed`, it returns. Then, **still under that guard**, it computes `desired = machine().phase() == Phase::Ringing && ring.owner() == Some(RingOwner::Intruder)` (`false` without a ring). Then: <br>• if `desired && shown.is_none()`: set `shown = Some(now_us / 1000)`, then `light.show(...)`; <br>• if `!desired && shown.is_some()`: set `shown = None`, then `light.clear()`; <br>• otherwise nothing. <br>`desired` must never be computed before the guard is taken: the engine's terminal path and `clear_light_final` run outside the transition lock, so a stale `desired` could write a late `show`. | `crates/remote/src/intruder.rs::sync_light` | tests 7, 8(a)–(g), 10, 11, 8(h''') |
| C7 | **Lock order: `light_shown`, then `machine`, then the ring owner.** `sync_light`, `clear_light_final` and the C9 terminal close are never called while a `self.machine()` guard is alive (std mutexes are not reentrant: that would self-deadlock). No `.await` happens while `light_shown` is held (clippy `await_holding_lock`). No Tokio API (`spawn`, `Handle::current`, `block_in_place`) is used in these functions: the barrier test calls them from plain threads. | `intruder.rs` | 8(h'''); clippy; review |
| C8 | `sync_light` runs at the **very end** of `on_tick` (after `detect_ring_end`) and of `on_attempt`, while the transition guard is still held, with a fresh `host.now_us()`. It runs on **every** return path that follows the acquisition of the transition lock, including the `!machine.armed()` early return of `on_attempt`. In `set_armed_from_phone` it also runs on every return after the lock is taken (`AlreadyArmed`, `AlreadyDisarmed`, `NotSaved`, `Armed`, `Disarmed`), for example by wrapping an inner function. Two returns skip it: the `Unavailable` return on a lock timeout, and the `Unavailable` return with no state path (no state change). `show` receives the server clock (`host.now_us()` or the route's `now_us`), never `SystemTime::now()`. | `intruder.rs::{on_tick, on_attempt, set_armed_from_phone}` | tests 7 (clock bounds), 8(e) ("cleared before the answer"), 8(h'') |
| C9 | **Terminal paths (resolves ambiguity 2).** A private `close_light(&self)`: <br>• locks `light_shown` (poison-recovered); <br>• **returns at once if `closed`** (F-3); <br>• otherwise sets `closed = true` and `shown = None`, then calls `light.clear()` unconditionally. <br>Two call sites: right after `run_engine`'s final `stop_owned(EndReason::Shutdown)`, and right after `stop_owned(EndReason::Shutdown)` on the `engine_failed` path of `supervise`. Do **not** place `sync_light` there (F-1). Do **not** step `RingEnded` or change the ring owner only to make `desired` false: that would change the machine, the audit lines and the status. | `intruder.rs::{close_light, run_engine, supervise}` | 8(h) (2 clears), 8(i) (exactly 1), 8(h') (nothing after the probe wakes), the 200x smoke test (`shows == 1`) |
| C10 | `clear_light_final()` locks `light_shown` (poison-recovered), sets `closed = true` and `shown = None`, and calls `light.clear()` **unconditionally**, all under that one guard. It never takes the transition lock or any async lock: in 8(h') the engine holds the transition lock. `serve` calls it on `Ok` and `Err` right after `finish_ring` and before the connections are aborted, through `shared.intruder` (or a clone kept before `spawn_engine` takes the `Arc`). `IntruderRuntime::new` calls `light.clear()` once, unconditionally, before returning (start-up crash recovery). | `intruder.rs::{clear_light_final, new}`, `server.rs::serve` | tests 6, 8(h), 8(h'), 8(h''), 8(h'''), 12 |
| C11 | `FileLight::show` writes `AlarmSignal::ringing(started)`, and `clear` writes `AlarmSignal::idle()`, through `write_alarm_signal(&self.dir, self.uid, ...)`, synchronously. This is accepted on the current-thread runtime (F-6): under 128 bytes, tmpfs, `Volatile` (no fsync), one temp file plus one rename, and the same bounded class as the per-tick `read_state`. Do not move the write to `spawn_blocking`: the check and the write must stay under the `light_shown` guard (C6). On `Err`: `if self.failed_gate.pass() { audit::intruder_alarm_light_failed() }`. **No retry**: `sync_light` records `shown` whatever the write result (the trait returns `()`). A failed `clear` is bounded by `until_unix_ms` (35 s) and by the next start-up clear. A failure never changes the machine, the ring, the push or the status. Neither function panics. | `intruder.rs::FileLight`, `audit.rs` | tests 12 (content, 0600, owner), ITA28 (one line, alarm still rings, `state == ringing`) |
| C12 | New audit line `WARN intruder alarm light failed`: an `intruder_meta!` constant plus `pub fn intruder_alarm_light_failed()` in `audit.rs`. Fixed text, **no fields**: no path, no errno, no `StateFileError` debug, no time. `main.rs` wires the light only with `with_intruder_light_dir(dir)`, where `dir` comes from `ring_runtime_dir(uid)` (`Some` only). **It never calls `with_intruder_light_hook` or `with_intruder_engine_probe`.** When both builders are set, the hook wins (test rigs). Production builds `FileLight::new(dir, state.file_owner_uid)`. Mark both test hooks `#[doc(hidden)]`, or keep the "Test hook ... never set in production" wording. | `audit.rs`, `main.rs`, `server.rs::serve` | ITA28 (no path in the line); `grep -n 'with_intruder_light_hook\|with_intruder_engine_probe' crates/remote/src/main.rs` is empty |
| C13 | Test 18: `.show(` appears in `crates/remote/src` production code only inside `fn sync_light`. The hook adapter (for example `struct HookLight(IntruderLightHook)`) implements `fn show` by calling `(self.0)(Some(ms))`, never `.show(`. `write_alarm_signal(` appears only in `intruder.rs`. | `intruder.rs`, `server.rs` | invariant test 18 |
| C14 | Remove every `TDD Red stub` comment and every `allow(dead_code, reason = "TDD Red stub ...")` of `12c2362` once the item is used. Add no new `allow` without a real `reason`. Zero `unwrap`, `expect`, indexing or unchecked arithmetic in production code. `#![forbid(unsafe_code)]` stays in `soos-intruder`. | `alarm_signal.rs`, `state_file.rs`, `intruder.rs`, `server.rs` | `grep -n 'TDD Red stub' crates/intruder/src crates/remote/src` is empty; clippy `-D warnings` |
| C15 | QML snippet (`Docs/LOCKSCREEN_WIDGET.md`, new section `## 12. Intruder alarm vignette (quickshell)`, appended after section 11, no renumbering). It is exactly the §2.4 parts A, B and C. The vignette item has `enabled: false`, `focus: false` and `activeFocusOnTab: false`. There is no `MouseArea`, `TapHandler`, `HoverHandler`, `Keys.*`, `forceActiveFocus` or `FocusScope` anywhere in the snippet. The snippet contains no `${` and no `''`. The `FileView` keeps the default asynchronous loading: no `blockLoading: true` and no `blockAllReads: true`, so a FIFO planted at the path can never freeze the locker's UI thread and block the password entry. The reduced-motion switch is `Quickshell.env("SOOS_REDUCE_MOTION") === "1"`, with `[500, 500]`. | `Docs/LOCKSCREEN_WIDGET.md` §12 | invariant tests 13 to 16; review (FileView flags); host evidence E5 and E7 |
| C16 | Photosensitivity. Section 12 **opens** with the warning: about 8.3 Hz inside a burst, saturated red, above the WCAG 2.3.1 general flash threshold (3 per second), the red-flash rule, the transparent centre reducing but not removing the risk. It gives the mitigation `SOOS_REDUCE_MOTION=1` in the **locker's** environment, which gives the 1 Hz pulse (500/500 ms), and states that `--reduce-motion` does not apply to a QML locker. The same limit appears in the ADR amendment, in `Docs/REMOTE_COMPANION.md` and in the walkthrough, with E8 recorded. | `Docs/LOCKSCREEN_WIDGET.md`, `AI/DECISIONS.md`, `Docs/REMOTE_COMPANION.md` | invariant test 17; review |
| C17 | Forged-signal bound (F-9). **Either** (a) the reader rule also requires `until_unix_ms <= started_unix_ms.saturating_add(ALARM_SIGNAL_TTL_MS)`, both in `is_live` and in the QML `soosAlarmLive()` (for example `&& soosAlarmUntil - soosAlarmStarted <= 35000`), with a developer-added unit test (`ringing(s)` with `until` raised by 1 is not live), **or** (b) V2 in the docs and the ADR amendment says plainly that a same-uid forged file can keep the vignette until the next legitimate write (the next alarm end or the next start-up), and does not claim "at most 35 s per write". (a) is preferred. It does not conflict with tests 3, 14 or 15. | `alarm_signal.rs::is_live`, §12 snippet, or the docs | the added unit test (a), or review (b) |
| C18 | Docs: the §2.8 items, including the V7 and V8 limits (a tail of up to about 1 s, plus 1 s on a lost watch; suspend), the 35 s stale bound, start-up crash recovery only while the intruder alarm is configured (otherwise only the 35 s expiry applies), and the `intruder alarm light failed` line in the audit-line list of `Docs/REMOTE_COMPANION.md` "Intruder alarm". The `alarm_signal` module goes in `Docs/INTRUDER_CRATE.md`. All in English. | Docs, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md` (ITA26 to ITA30) | review |

### Test strength and determinism (no change required)

- **8(h')**: real time, about 16 s, two workers.
  - Its margins: `serve` returns about 4.0 s after the shutdown against a 5.5 s bound, and the
    probe sleeps 6 s. That leaves about 1.5 s of slack. Its "nothing after the wake" assertion
    is only deterministic under C9's closed check (F-3).
  - Accepted. If CI ever flakes on it, the remedy is a tester change that lengthens the probe
    sleep and the bound together. It is never a developer change, and never a weakening.
- **200x smoke**: paused time, so cheap per round. It is a smoke test, not the proof. The proof
  is 8(h''') (two-thread barrier, 200 rounds, an order-independent assertion), and it is sound.
- `test_ita26_failed_write_leaves_no_temp_file` fails at `create_temp` (read-only directory), so
  it never exercises the cleanup after a failed rename. That is weak but correct. C1 keeps
  `write_state`'s proven cleanup in the shared helper.
- Test 12 (ITA28) is deterministic because of the no-retry rule (C11). A retrying implementation
  would make the line count depend on the 5 s gate.

### Pre-existing violations found (not introduced by this change)

- `write_state`'s doc lists `StateFileError::NotRegular`, which its body never returns.
  Cosmetic.
- Most of the 1b/1c test hooks on `ServerState` are public and undocumented as hidden (see C12).
  This is not a vulnerability.

### Clearance: CLEARED

No test has to change. Ambiguities 1, 3 and 4 are accepted as written. Ambiguity 2 is a spec
defect (§2.3 items 2 and 3 cannot clear, because `desired` stays true), and C9 resolves it inside
the existing contract (8(h) gives 2 clears, 8(i) exactly 1, 8(h') none late). The developer may
start Phase 4 under C1 to C18.
