## Audit Constraints — Issue #743, Part 2b (flash until disarm or unlock)

Phase 3 audit of `AI/architect_spec_intruder_alarm.md` "Part 2b — Flash until disarm or unlock"
(§2b.0 to §2b.11), with Revision 8 and the status precedence row (binding). The owner decisions of
2026-12-12 and QF1 are binding:
- the siren still stops after 30 s;
- the flash starts at the fire, even without a siren;
- the flash lasts until a disarm (GUI, phone with a passkey, state-file deletion) or an observed
  unlock;
- the kill switch, session loss, `engine_failed`, shutdown and service start end or suppress it;
- disarm never unlocks;
- signal v2: 10 s heartbeat, readers capped at `refreshed + 35 s`;
- a find ring never starts the flash.

The red contract is commit `2de76ed`, with its stubs. The audit checked it against the stubs:
- `soos-intruder`: `alarm_signal_tests` has 8 failing tests and `machine_tests` 6;
- `soos-remote --test it intruder_`: 18 failing, 104 passing.

### Facts checked during the audit

- F-1. `sync_light` (`crates/remote/src/intruder.rs:283`) is synchronous and runs under the
  transition lock at the end of `on_tick`, `on_attempt` and `set_armed_from_phone`. It holds the
  `light_shown` std mutex across the light call and takes `machine()` inside it. The lock order
  `light_shown` → `machine` → ring owner (Part 2 C7) is unchanged by Part 2b. Once `desired`
  comes only from `machine().flashing()`, `sync_light` no longer touches the ring owner at all.
- F-2. `soos-remote` runs on a `current_thread` runtime. A heartbeat is one `write_alarm_signal`:
  - a directory `fstat`, then `O_EXCL | O_NOFOLLOW` temp, write and rename on tmpfs;
  - `Durability::Volatile`, so no fsync;
  - at most 135 bytes.
  It runs at most once per 10 s, or once per backward clock step, and at most once per tick in
  any case. The cost is negligible and the write is bounded. The `FileLight::write` doc still says
  "under 128 bytes", which is now false (C8).
- F-3. Logind polling while flashing (`needs_lock_polling` gains `|| flashing`) is one
  `fresh_read` per 1 s tick: `ListSessions` plus one `GetAll` per own session, bounded by
  `SNAPSHOT_DEADLINE_MS` = 1500. Today the same read already runs while `count > 0`, for up to
  10 min (Q1). Under #706 (a stuck `LockedHint`) it runs until the alarm is disarmed, which can
  be hours. That costs about 2 D-Bus round trips per second, well under 0.1 % CPU, and it never
  blocks a route for longer than the existing tick bound. **Accepted.** The engine must not add a
  second read per tick (C4).
- F-4. While flashing, the observed lock is always `Locked`. A fire requires `Locked`. The
  only inputs that move the observation to `Unknown` or `Unlocked` are `SessionGone` and
  `Lock{false}`, and both clear the flash. `Arm` resets the observation only when the machine was
  disarmed. So the edge rule of `Lock{false}` (`lock == Locked || phase != Watching`) always
  holds while flashing. Clearing on every armed `Lock{false}` and clearing only on the edge are
  observably equal, but C1 fixes the unconditional form, which is the one in the spec table.
- F-5. The status code (`intruder_handlers.rs::document`) maps `armed` and `phase` only. `reason`
  is computed only when armed, and `engine_failed` is checked first (priority 1).
  `IntruderSnapshot` has no `flashing` field yet.
- F-6. The in-crate unit tests 8(h'') and 8(h''') (`intruder.rs` `mod light_tests`) build a
  `Ringing` machine through a firing `LockScreenFailure`, so the flash is set and `desired`
  stays true under the new rule. Both stay valid unchanged, and the recording doubles inherit the
  no-op `refresh`.
- F-7. The red run of `machine_tests` **appends a seed** to the tracked file
  `crates/intruder/tests/machine_tests.proptest-regressions` (observed during this audit, then
  reverted with `git checkout`). The tester's flagged gap 4 is real (C16).
- F-8. Readers of the signal file in the repository:
  - `soos-remote` (writer);
  - `soos-gui` (new reader);
  - the QML snippet in `Docs/LOCKSCREEN_WIDGET.md` §12.
  `soos-lockstatus` and `soos-lock-widget` do not read the file yet. The v1 strings are still in
  three places: `Docs/INTRUDER_CRATE.md:72,78`, `Docs/REMOTE_COMPANION.md:1889`, and the dry-test
  `printf` in `Docs/LOCKSCREEN_WIDGET.md:578` (C14).
- F-9. `read_user_file_bounded` (`crates/gui/src/onboarding.rs:889`) opens with
  `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC | O_NOCTTY`. It requires a regular file, checks the
  length before reading and reads at most `max + 1`. It has no owner or mode check. The GUI test
  fixtures make 0700 directories and 0600 files owned by the test uid, so the owner and mode
  checks of C11 fit the contract.
- F-10. The QML strobe's `running` binding depends on `soosAlarmRefreshed` and `soosAlarmUntil`,
  not on `Date.now()`.
  - During a heartbeat re-read, the intermediate state (new `refreshed`, old `until`) is still
    live, so `onRunningChanged` never fires and the burst never restarts.
  - An idle read makes `now < 0 + 35000` false, so the vignette stops at once.
  - A frozen writer is caught by the `onTriggered` expiry check within one strobe step
    (≤ 460 ms after `refreshed + 35 s`).
- F-11. Clock analysis of the 35 s fail-off:
  - A crashed or SIGSTOPped writer: every reader stops at `refreshed + 35 s` on its own clock.
  - A reader clock stepped forward: the reader stops sooner. Fail-off.
  - A reader clock stepped backward by more than 1 s: `now < refreshed − 1000`, so not live.
    Fail-off.
  - A backward step under 1 s with a dead writer extends the vignette by less than 1 s. Bounded.
  - On the writer side, a forward step makes `now ≥ refreshed + 10 s`, and a backward step makes
    `now < refreshed`. Either way it refreshes at the next sync, so a live writer
    re-synchronizes every reader within one tick.
  - Suspend (V8): the first tick after resume refreshes.

### Migration review (§2b.9)

Every changed existing assertion matches a §2b.9 row or its notes:
- alarm signal tests 6 to 9 and the four compile-only write tests;
- the six renamed light tests: the timeout test, the `/api/ring/stop` test (split into
  file-disarm and phone-disarm variants, both test 11), re-arm, `FileLight` content, start
  failure and ring unavailable;
- the GUI `flashing: false` literal;
- the fsync unit test (same counts);
- the additive `ia1c` strings;
- `ia2` tests 14 and 15;
- the six status assertions `"watching"` → `"flashing"`: `test_ita10_rearm_after_ring_end`,
  `test_ita10_ring_stop_route_keeps_alarm_armed`,
  `test_ita11_owner_change_ends_alarm_without_stopping_find`,
  `test_ita22_stop_through_ring_stop_keeps_armed`, and, from the QF1 note,
  `test_ita14_no_ring_runtime_is_visible_and_pushes_silent` and
  `test_ita25_trigger_reports_failure_when_our_ring_never_stops`.

None of them weakens a guarantee the decisions do not cover:
- `"flashing"` is only given in phase `Watching` (§2b.4). The "the alarm saw its end" and
  "never stuck Triggered" assertions therefore still prove the phase left `Triggered` and
  `Ringing`.
- "Clear at siren end" becomes "no clear at the siren end, exactly one at unlock or disarm".
  That is the owner decision, asserted at least as strictly.
- "Never shows without a ring" becomes "exactly one show" (QF1). The silent push and the
  `ring failed` line are kept and asserted.
- `test_ita27_find_ring_never_shows_and_preemption_shows_once` and the 8(c) to 8(i) fail-off
  tests are kept unchanged.

One bookkeeping gap: §2b.9 lists `ita14` and `ita25` only in a note ("the tester confirms and
records them in this table"), not as table rows. The traceability phase adds the two rows. No
test change follows from that.

### Judgement of the tester's four flagged gaps

1. **`triggered` precedence untested.** `Triggered` lasts only inside `trigger()`, under the
   transition lock, so an HTTP test cannot observe it deterministically. The developer **adds**
   a pure unit test of the state mapping (C6). It is additive; no contract test changes.
2. **Card `engine_failed` text only through the status.** Accepted. The card is a pure function
   of the status document. 16b proves the document never says `flashing` with
   `engine_failed`, and `ia1c` pins the reason text. C13 forbids the card from inferring a flash
   any other way.
3. **Flakiness run deferred.** The developer runs it (C15).
4. **The proptest regression file must not be committed.** Confirmed by F-7 (C16).

### Constraints

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | **Machine.** `flashing` is set to `true` **only** in the `failure()` branch that returns `Fired` (QF1, before any siren). It is set to `false` **only** in four places, each guarded the way the existing step is: `Disarm` (when armed); `Lock { locked: false }` while armed, unconditionally rather than only on the edge (F-4); `SessionGone` (when armed); `KillSwitch { engaged: true }`. `KillSwitch { engaged: false }`, `Arm`, `Tick` (including a Q1 expiry), `LockReadFailed`, `Lock{true}`, `RingStarted`, `RingEnded`, `RingStartFailed` and a non-firing failure never touch it. `new()` sets `false`. `needs_lock_polling` is `armed && !kill_switch && (count > 0 \|\| phase != Watching \|\| flashing)`. No change to `Phase`, no new `Input`, and no exhaustive `match` added. The machine stays panic-free and allocation-free. | `crates/intruder/src/machine.rs::step`, `failure`, `needs_lock_polling` | `machine_tests` ITA31/ITA32 (tests 1 to 5, proptest) |
| C2 | **Signal v2.** Keep the exact line shapes: `pub const ALARM_SIGNAL_VERSION: u32 = 2;`, `pub const ALARM_SIGNAL_REFRESH_MS: u64 = 10_000;` (once), the unchanged TTL line, and `const _: () = assert!(ALARM_SIGNAL_REFRESH_MS * 3 < ALARM_SIGNAL_TTL_MS);`. `flashing(since, refreshed)` sets `until = refreshed.saturating_add(ALARM_SIGNAL_TTL_MS)`. `is_live(now)` is `v == ALARM_SIGNAL_VERSION && flash && refreshed.saturating_sub(SKEW) <= now && now < until && now < refreshed.saturating_add(TTL)`. `since` never enters `is_live`. Field order `v, flash, since_unix_ms, refreshed_unix_ms, until_unix_ms`, with `deny_unknown_fields` kept, so a v1 document is refused. `parse_alarm_signal` keeps the length check before serde (Part 2 C5). `write_alarm_signal` is unchanged (Part 2 C1 and C3). Remove the two "Part 2b TDD stub" doc lines. | `crates/intruder/src/alarm_signal.rs` | `alarm_signal_tests` 6 to 9; `ia2b` heartbeat test; `ia2` version line |
| C3 | **Light state and heartbeat.** `LightState { shown: Option<u64> /* since */, refreshed_ms: u64, closed: bool }`. `sync_light(now_us)` keeps the Part 2 structure (C6 and C7 of Part 2): lock `light_shown` with poison recovery, return if `closed`, then **under that guard** compute `desired = self.machine().flashing()`. The machine guard is a temporary dropped before any light call. Never `phase`, `owner()` or `RingOwner` in its body. `now_ms = now_us.saturating_div(1000)`. The three branches: (a) `desired && shown.is_none()` gives `show(now_ms)`, `shown = Some(now_ms)`, `refreshed_ms = now_ms`; (b) `desired`, shown, and `now_ms >= refreshed_ms.saturating_add(ALARM_SIGNAL_REFRESH_MS) \|\| now_ms < refreshed_ms` gives `refresh(since, now_ms)` and `refreshed_ms = now_ms`; (c) `!desired` and shown gives `clear()`, `shown = None`, then `audit::intruder_alarm_flash_ended()`. At most one light call per `sync_light`. No retry: `refreshed_ms` advances even when the write fails (fail-off through the reader TTL; the failure line stays rate-gated by `FileLight`). No `.await`, no async lock and no `block_in_place` while `light_shown` is held. `sync_light` stays the only production caller of `.show(` and `.refresh(` in `crates/remote/src` (Part 2 C13). `HookLight` forwards through closures. | `crates/remote/src/intruder.rs::sync_light`, `LightState` | light tests 10 to 16 (`test_ita33_heartbeat_*`, `_backward_clock_step_*`, `_no_heartbeat_*`); `ia2b` `sync_light` test; 8(h''), 8(h''') |
| C4 | **Engine paths unchanged.** `sync_light` still runs on every return path after the transition lock is taken, with a fresh `host.now_us()` (Part 2 C8). The Part 2 terminal paths stay exactly as they are and emit **no** `flash ended` line: `IntruderRuntime::new` (unconditional start-up `clear`), `close_light` (shutdown and `engine_failed`, closes for good, no-op once closed) and `clear_light_final`. A kill switch release never restores the flash: the machine flag is the only source (C1), and nothing caches `desired`. At most one logind read per tick (F-3): the tick's `needs_lock_polling` read, and in `attempt_locked` the read only while not `Locked`. An engine panic restart keeps the machine and `LightState`, so the flash and its heartbeats resume. That is intended: only a service start clears. | `intruder.rs::on_tick`, `attempt_locked`, `supervise`, `run_engine`, `close_light`, `clear_light_final`, `new` | 8(a) to 8(i) kept tests; `test_ita34_engine_failed_while_flashing_is_never_flashing`; `test_ita27_startup_clears_before_the_first_tick` |
| C5 | **Trigger and find ring.** `trigger` is unchanged: on a start failure, or with no `RingRuntime`, `start_failed` keeps the flash (QF1); the silent push and the `ring failed` line are unchanged. If the kill switch is found engaged inside `trigger`, the `KillSwitch{true}` step clears the flash before `sync_light`, so nothing is shown. A find ring never sets `flashing`, and the find precheck is not changed. Push behaviour is unchanged: nothing is sent when the flash ends. | `intruder.rs::trigger`, `start_failed`; `crates/remote/src/ring*` untouched | `test_ita31_start_failure_*`, `_ring_unavailable_*`, `test_ita35_*`, `test_ita32_rearm_*` (one notice per siren), `test_ita25_*` |
| C6 | **Status precedence.** `IntruderSnapshot` gains `flashing: bool`, read under the one `machine()` guard of `snapshot()`. `state` is: `"disarmed"` if not armed; else `"triggered"`/`"ringing"` by phase; else (phase `Watching`) `"flashing"` iff `flashing && !engine_failed`; else `"watching"`. The 9-key set is unchanged, and `remaining_s` stays phase-`Ringing` only. Reasons are unchanged (no new reason). **The developer adds a `#[cfg(test)]` unit test** of the pure mapping in `intruder_handlers.rs` covering `Triggered + flashing` → `"triggered"`, `Ringing + flashing` → `"ringing"`, `Watching + flashing + engine_failed` → `"watching"`, and `!armed + flashing` → `"disarmed"` (tester gap 1). It is additive and modifies no contract test. | `crates/remote/src/server/intruder_handlers.rs::document`, `intruder_status`; `intruder.rs::snapshot` | `test_ita34_status_flashing_after_siren_and_precedence`; 16b; the new unit test |
| C7 | **Audit line.** New `intruder_meta!(IA_FLASH_ENDED_CS, IA_FLASH_ENDED_META, "intruder alarm flash ended", Level::INFO)` and `pub fn intruder_alarm_flash_ended()`. Fixed text with **no fields**: no time, no `since`, no path, no cause, no account. It is emitted only from branch (c) of C3. The `ring started` and `ring ended` lines and the `ring failed` line are unchanged. | `crates/remote/src/audit.rs`; `intruder.rs::sync_light` | `test_ita31_timeout_*` and `_ring_unavailable_*` (exactly 1); review |
| C8 | **Trait and hooks.** `AlarmLight::refresh` keeps its default no-op body. `FileLight::show(s)` writes `flashing(s, s)`. `FileLight::refresh(s, n)` writes `flashing(s, n)` through the same single bounded write (one call, no retry, no fsync). `clear` writes `idle()`. Update the `FileLight::write` doc to "at most 135 bytes" (F-2) and the `show`/`clear` trait docs to the flash semantics. Remove the `#[expect(dead_code, reason = "Part 2b TDD stub …")]` on `refresh` once `sync_light` calls it. `with_intruder_light_refresh_hook` stays `#[doc(hidden)]`, is used only through `with_intruder_light_hook` (it has no effect alone), and is never wired by `main.rs` (Part 2 C12). | `intruder.rs::FileLight`, `AlarmLight`; `server.rs::HookLight`, `intruder_light` | `test_ita33_file_light_writes_the_v2_signal`; `grep -rn "TDD stub" crates/` is empty; clippy |
| C9 | **Phone card** (`assets/app.js`, `index.html`). New fixed constants exactly `The alarm went off. The lock screen keeps flashing until you disarm the alarm or the PC is unlocked.` and `Disarming stops the alarm; it never unlocks the PC.` (the latter appended to the card hint, visible in every state). They are rendered with `setText`/`textContent` only, never `innerHTML`, and keep the class-only hooks (no element id). With `armed && state === "flashing"`: the flashing text is shown, **Disarm** is shown, and **Arm** and **Stop** are hidden. Polling at `RING_POLL_MS` continues while flashing and the page is visible, exactly like `triggered`/`ringing`, and stops when hidden (the existing `visibilitychange` handler). The `Disarmed.` feedback is unchanged. Nothing in the card shows a flash unless `state === "flashing"` (gap 2). | `crates/remote/assets/app.js::renderIntruder`, `index.html` | `ia1c` card strings test (additive); existing card invariants |
| C10 | **GUI subtitle.** `IntruderSnapshot.flashing`. `row_subtitle` precedence: root refusal → unreadable → kill switch → `armed && flashing` gives `SUBTITLE_FLASHING` → armed → off. The GUI never calls the service and never writes the signal file. | `crates/gui/src/intruder_switch.rs::row_subtitle` | `test_ita34_probe_in_live_signal_gives_flashing_and_subtitle`; `test_ita17_row_texts` |
| C11 | **GUI probe.** `probe_intruder_in` reads `runtime_dir.join(ALARM_SIGNAL_FILE_NAME)` through `read_user_file_bounded(path, MAX_ALARM_SIGNAL_BYTES as u64)`, with `u64::try_from` and no cast that can truncate. That gives `O_NOFOLLOW \| O_NONBLOCK`, a regular file only, a length check before the read, and at most 257 bytes read. It additionally requires the file `st_uid == uid` and `mode & 0o022 == 0`, checked from the opened descriptor's metadata, not by path. Then `parse_alarm_signal` and `is_live(now_unix_ms)`. **Every error, missing file or check failure gives `flashing: false`** and never changes `armed` or `None`. `probe_intruder` stays `probe_intruder_in(.., None, 0)`. **App wiring:** the runtime directory comes from `XDG_RUNTIME_DIR` only when it is absolute, `symlink_metadata` says it is a directory (not a link) owned by the GUI uid with `mode & 0o077 == 0`, and the GUI is not running as root. Otherwise `None`. `now_unix_ms` comes from `SystemTime::now()` via `u64::try_from(..as_millis())`; an error gives `None` (no flash). The probe runs only where `probe_intruder` runs today (a feature refresh), never per frame. Zero `unwrap`/`expect`. | `intruder_switch.rs::probe_intruder_in`; `crates/gui/src/app.rs` (the probe call site) | GUI test 18 (three `test_ita34_probe_*`); review |
| C12 | **QML snippet** (`Docs/LOCKSCREEN_WIDGET.md` §12.2 part A): apply **exactly** the §2b.6 diff (header comment "signal v2", `soosAlarmRefreshed`, the `s.v === 2 && s.flash === true && typeof s.refreshed_unix_ms === "number" && typeof s.until_unix_ms === "number"` test, `now >= soosAlarmRefreshed - 1000 && now < soosAlarmUntil && now < soosAlarmRefreshed + 35000`). Keep the assignment order `soosAlarmRefreshed` before `soosAlarmUntil` (F-10). Leave unchanged: Parts B and C, the strobe tables, `SOOS_REDUCE_MOTION`, the 1 s re-read `Timer`, the asynchronous `FileView`, and `enabled: false` / `focus: false` / `activeFocusOnTab: false`. Add no `MouseArea`, no key handler, no `${` and no `''`. The words `ringing`, `soosAlarmStarted` and `started_unix_ms` must not appear in part A, comments included. | `Docs/LOCKSCREEN_WIDGET.md` §12 | `ia2` tests 14, 15, 16 (no input / Nix-safe), the photosensitivity test |
| C13 | **No unlock from a disarm (V10).** No code reachable from the phone disarm, the file disarm or the GUI switch calls logind `Unlock`/`unlock_session`, and no new D-Bus method is added to the companion. The disarm responses keep their shape, with `stopped: true` only when a siren was stopped. | `intruder.rs`, `intruder_handlers.rs` | `test_ia2b_disarm_never_calls_unlock`; `test_ita31_ring_stop_keeps_the_flash_until_phone_disarm` (`unlock_ids` empty) |
| C14 | **Docs** (developer or traceability, before the candid review): rewrite `LOCKSCREEN_WIDGET.md` §12.1 for v2 (the reader rule, the heartbeat, the warning text "until the alarm is disarmed or the PC is unlocked", the rollout note that a v1 snippet with a v2 file stays off, and "Disarming never unlocks the PC."). Update the dry-test `printf` (`:578`) to the v2 form with `refreshed_unix_ms = now` and `until = now + 35000`. `REMOTE_COMPANION.md` "2n. Intruder alarm": the flash outlives the siren, how it ends, the `` `flashing` `` status value, "Disarming never unlocks the PC.", V9 (#706), and `:1889` moved to v2. `INTRUDER_CRATE.md:72,78`: v2 and `flashing()`. The GUI page gets the subtitle. Add the ADR amendment line, matrix ITA31 to ITA35 plus the `ita14`/`ita25` migration rows in §2b.9, and the walkthrough. No v1 wire string may remain outside history sections. | `Docs/*.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md` | `test_ia2b_docs_say_disarm_never_unlocks`; `grep -rn '"ringing":' Docs/` only in clearly historical text |
| C15 | **Flakiness run (gap 3).** Before the commit, run the Part 2b remote tests 20 times in a row and record the result in the walkthrough. A flake is reported to the tester as a timing-margin issue; it is never fixed by changing a test in Phase 4. The command is `nix develop --command bash -c 'for i in $(seq 20); do cargo test --locked -p soos-remote --all-features --test it -- intruder_light_tests intruder_status_tests intruder_engine_tests intruder_followup_tests intruder_phone_tests -q \|\| exit 1; done'`. Run one heavy build at a time. | `crates/remote/tests/it/*` | walkthrough log |
| C16 | **Proptest regressions (gap 4, F-7).** `crates/intruder/tests/machine_tests.proptest-regressions` must be byte-identical to `main` at the commit: `git diff --quiet main -- crates/intruder/tests/machine_tests.proptest-regressions`. Seeds appended by red or intermediate runs are reverted with `git checkout`, never committed. A seed is committed only for a genuine bug found after green, and stated in the PR. | `crates/intruder/tests/` | `git diff` before the commit; candid review |
| C17 | **Hygiene.** Zero `unwrap`, `expect`, `panic!`, indexing and unchecked arithmetic in production code: use `saturating_*` for every ms/µs computation. `#![forbid(unsafe_code)]` is kept in `soos-intruder`, `soos-gui` and the business crates. No new dependency in any manifest (`test_ia1b_intruder_dependencies_are_exact`, `cargo deny --locked check`). Add no `allow` without a real `reason`. No test file is edited in Phase 4 except to add new tests (C6). | all touched crates | full gate (fmt, clippy `-D warnings`, workspace tests, deny); `git diff 2de76ed -- '*/tests/*'` is additive only |

### Test strength and determinism (no change required)

- **Paused-time tests.** The rig advances in 250 ms steps, and `quiet()` uses a short real sleep,
  the existing pattern. The heartbeat test's 10 to 11 s gap window and "5 or 6 refreshes" are
  deterministic under C3: one check per 1 s tick, and the show time is not aligned to a tick.
- **The backward-step test** asserts exactly one extra refresh, then none on the next tick. That
  is deterministic under C3's `now_ms < refreshed_ms` rule.
- **Negative tests pass on the stub.** `test_ita33_no_heartbeat_while_not_flashing` and
  `test_ita35_find_ring_alone_never_shows_or_refreshes` pass vacuously today. They become
  meaningful next to their positive counterparts, which are red. Accepted.
- **The phone-disarm test** uses `assert_ne!(stopped, true)`, which accepts an absent or `false`
  key. That matches the spec ("`stopped: true` only when a siren was stopped").
- **A cosmetic residual.** With no runtime directory (`light: None`), the status can say
  `flashing` although nothing is drawn. The status reports the alarm state (§2b.4), and the
  systemd user service always has `XDG_RUNTIME_DIR`. Accepted as a documentation note in
  `REMOTE_COMPANION.md` (C14).

### Pre-existing violations found (not introduced by this change)

- After `engine_failed`, the machine may stay `Ringing` (Part 2 F-1), so the status can say
  `"ringing"` together with the reason `engine_failed`. That is the 1b mapping, out of scope
  here. The Part 2b flash cannot surface there (C6).
- `write_state`'s doc lists `StateFileError::NotRegular`, which its body never returns. This is
  cosmetic and was already recorded in Part 2.

### Clearance: CLEARED

No contract test must change. Every migration in `2de76ed` matches a §2b.9 row or note and is
justified by the owner decision or QF1. The four flagged gaps are handled by C6 (an additive unit
test), C9 and C13 (the card follows the status), C15 (the flakiness run) and C16 (the regression
file). The developer may start Phase 4 under C1 to C17. The Part 2 constraints C1 to C18 stay
binding where Part 2b does not replace them (C11's "under 128 bytes" is replaced by C8 here).
