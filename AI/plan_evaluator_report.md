# Plan Evaluation Report
- **Date**: 2026-12-11
- **Issue**: Intruder alarm part 1c — phone arm and disarm, `IntruderDisarm`, the card, the 1b review follow-ups (GitHub #743; no backlog id)
- **Branch**: `feat/intruder-alarm-phone` (HEAD `73377bc` + uncommitted revision 4 of the spec)
- **Base commit**: `c14b5ab` (origin/main, contains 1a #744 and 1b #745)
- **Scope evaluated**: `AI/architect_spec_intruder_alarm.md` Part 1c, revision 4 (§1c.1–§1c.10 and the "Revision 4 (1c)" table), checked against Part 0, the owner answers D5 and Q7, and the code 1b shipped. Second pass; the first pass (same date) returned REVISION_REQUIRED with 4 MAJOR findings.

## 1. Coverage Matrix
| Acceptance line / TDD test | Spec element | Status |
|---|---|---|
| D5 phone arm, signed-in caller only | §1c.4 arm, test 34, `ia1c` | Covered |
| D5 phone disarm: fresh UV passkey, own purpose, independent pools, shared lockout | §1c.3, §1c.4, tests 35, 36 | Covered |
| D5 stop through `/api/ring/stop` | §1c.7 stop feedback, test 38 | Covered |
| Q7 arm under the kill switch, inert and visible | §1c.2 step 5, test 34 | Covered |
| Route/engine race (previous F3) | §1c.2 transition lock, `set_armed_from_phone`, test 37 | Covered; test 37 seam unusable (finding 1) |
| ITA21–ITA25, ITA14 addition | §1c.9 | Mapped |
| Previous F1–F11 | "Revision 4 (1c)" table | All addressed |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `STOP_DEADLINE_MS` 2.5 s | `crates/ring/src/supervisor.rs:26`; `stop_and_wait` `crates/remote/src/ring.rs:206-217` | 2500; it calls `control.stop(Stopped)`, then polls in real time; returns `!restore_pending()` | Match |
| Real start while Stopping → `Busy` | `supervisor.rs:969-970` | `Err(RingError::Busy)` | Match |
| Real start bound | `supervisor.rs:981` | `START_DEADLINE_MS + STOP_DEADLINE_MS + 500` = 6000 ms | Larger than §1c.2 assumes (finding 2) |
| logind read bound | `lib.rs:141`, `server.rs:632-640` | `SNAPSHOT_DEADLINE_MS` = 1500 | — |
| Double `stop` ends at once | `crates/remote/tests/common/intruder.rs:144-149` | `idle_on_stop` default `true` → `Idle` on any stop | F-2 tests must clear it (finding 3) |
| Engine probe | `intruder.rs:50,209-211`; tests use `#[tokio::test(start_paused = true)]` (current-thread) | `Arc<dyn Fn() + Send + Sync>`, synchronous | Cannot "hold" a tick without blocking the runtime (finding 1) |
| `emit_path`, `PATH_ONLY`, `emit_attributed` | `audit.rs:54,448,466` | present | Match |
| Body on a non-body route | `http.rs:200-213` | `413` / `400` with `Transfer-Encoding` | Match (test 34) |
| `accepts_body` pinned to nine routes? | `routes_tests.rs:427-454`, `ring_routes_tests.rs:111-121`, `camera_routes_tests.rs:138-150` | per-path assertions only; no count, no exhaustive negative list containing the new paths | Additive; no unlisted migration |
| 1b tests naming 1c paths | grep `intruder-alarm/`, `disarm` in tests | none | No conflict |
| 1b engine tests counting disarm lines | `intruder_engine_tests.rs:444` | `count_lines(.., "disarmed source=pc")`; no test deletes the state file | `source=file` line does not disturb 1b tests |
| Setup fixture list | `setup_deps_contract.rs:3210` | literal array `["remote.toml", "remote_carried.toml", "remote_android.toml"]` | Additive |
| `setup_render_tests.rs`, `parse_config` | `crates/remote/tests/setup_render_tests.rs:20,54` | exists | Match |
| Machine `RingEnded` | `machine.rs:284` | acts only when armed and `Ringing` | §1c.2 step 6 "feed `RingEnded`" after `Disarm` is a harmless no-op |
| Lock order | ring handlers take only `start_lock`; `ring_stop` takes no lock | nothing takes `start_lock` then `transition` | No deadlock |

## 3. Pillar Analysis
### Pillar 1 — Architecture & threat model
- Scenario: a stolen web session arms; it cannot disarm (purpose-bound UV passkey, independent pools, shared lockout); it can stop a ring (D5). PASS.
- Scenario: setup with `--ring off` and a user `intruder_alarm = true` → render writes `false` with a note; SRD-IA2 and the parse test prove there is no exit 78. PASS.
### Pillar 2 — Concurrency (no PAM change)
- Deadlock: the lock order is always `transition` → `start_lock`; ring routes never take `transition`. The `tokio::sync::Mutex` is held across awaits, which is legal on the current-thread runtime; blocking work (`write_state`, `stop_and_wait`, `start`) runs on the blocking pool. A panic in a tick drops the guard during unwind (a Tokio mutex has no poisoning). PASS.
- Bound: the engine can hold `transition` for longer than the route's 8 s wait (finding 2). The result is a `503 unavailable` after a consumed assertion: fail-safe (the alarm stays armed), but the spec's budget claim is wrong.
- Staleness: the route decides from the machine, which can lag a GUI write by up to one tick (finding 4).
### Pillar 3 — Panic safety & fail-closed
- F-2 now always ends a trigger in `RingStarted` or `RingStartFailed`; the never-idle variant asserts `Watching`. PASS.
### Pillar 4 — Dependencies
- None added. PASS.
### Pillar 5 — Data confidentiality
- Phone lines carry `path` and the 8-hex fingerprint only; card strings are fixed; no `innerHTML`; no new id. PASS.
### Pillar 6 — Test integrity
- The test changes are additive: the opt-in `refuse_while_busy`, fixture-list entries, and the `accepts_body` doc. No existing assertion is weakened.
- Test 37's seam (finding 1) and the F-2 double setup (finding 3) need precise wording.

## 4. Findings
1. **[MINOR] Test 37 cannot use the engine probe to hold a tick.** The probe is a synchronous `Fn()` called at the start of `on_tick`, and the intruder tests run on the current-thread runtime. A probe that blocks freezes the whole runtime, the route included. An async gate (for example a pending logind read) does not work either: under paused time, Tokio auto-advances and fires the route's 8 s `timeout` at once. Required wording: hold the tick inside a blocking-pool wait under the transition lock. For example, set the double to `idle_on_stop = false` with a ring in flight, so that `stop_and_wait` runs in real time, and have a helper thread release it after about 50 ms. That is the same technique as the F-2 test.
2. **[MINOR] The `INTRUDER_ROUTE_LOCK_WAIT_MS = 8000` budget is understated.** The engine's worst-case hold is about 10 s, not one start deadline: `on_attempt` does a logind read (1.5 s), then the F-2 `stop_and_wait` (2.5 s), then a real `start` (`recv_timeout` up to 6 s, `supervisor.rs:981`). A phone disarm during that window answers `503 unavailable` after consuming the assertion. That is fail-safe, but the §1c.2 sentence is false. Required change: either raise the wait to at least `SNAPSHOT_DEADLINE_MS + STOP_DEADLINE_MS + START_DEADLINE_MS + STOP_DEADLINE_MS + 500` plus a margin (about 11 s), or keep 8 s and correct the sentence, documenting the `503`.
3. **[MINOR] The F-2 tests must set `idle_on_stop = false`.** `stop_and_wait` calls `control.stop` first, and with the default `idle_on_stop = true` the double goes `Idle` at once. The "holds `Stopping`" setup and the helper thread are then moot, and the never-idle variant cannot be built. Also write `clear_owner_if(o)` only when `owner == Some(o)`: the API takes a `RingOwner`, not an `Option`.
4. **[MINOR] `set_armed_from_phone` decides from a machine that can lag the file by up to one tick.** Example: the GUI arms 0.5 s before a phone disarm. The route sees the machine disarmed, answers `already_disarmed` without writing, and the next tick arms the alarm. Required change: under the transition lock, first do what a tick does (read the file, step `Arm`/`Disarm`, with the engine's own audit), then decide. Add one case to test 37 or 35.
5. **[MINOR] The F-1 note should appear only when a found `true` is turned off.** A user file with `intruder_alarm = false` and `--ring off` should print no "needs ring and password_alerts" line. State this, and assert it in SRD-IA2/IA3 (the note is present only for the `true` input).
6. **[INFO] Previous findings F1–F11 are resolved as stated in the Revision 4 table.** F-4 holds by code. The `accepts_body` change from nine to ten routes is not pinned by any test: only the doc comment changes, so there is no unlisted migration.

## 5. Verdict
No CRITICAL or MAJOR finding remains. Findings 1–5 are wording and test-precision changes that the tester and developer can apply in Phase 2 without a new architect round; the tester must apply 1 and 3 literally.

VALIDATION_VERDICT: APPROVED
