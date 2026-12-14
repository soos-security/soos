# Plan Evaluation Report
- **Date**: 2026-12-14 (re-evaluation of revision 2, commit `9711c97f`)
- **Issue**: Phone-set intruder alarm threshold (GitHub #839, Linear SOOS-62); spec `AI/architect_spec_intruder_threshold_phone.md` revision 1
- **Branch**: `feat/intruder-threshold-phone`
- **Base commit**: `3376ac05` (spec committed at `34be5b2e`)

## 1. Coverage Matrix
GitHub #839 is not in `AI/BACKLOG.md` (planning moved to Linear); the acceptance lines are the
issue's "Wanted" list and its agent notes.

| Acceptance line | Spec element | Status |
|---|---|---|
| Phone card shows and changes the threshold, 1–10 | §5 card select + Save, D-6 status `threshold` = effective | Covered |
| Persistence across restarts | D-1, §3.2 `remote-intruder-threshold.json`, test 36 | Covered |
| Applies to the next failure without a restart | §4.2 `sync_threshold` per tick + route, D-4, tests 16–18, 34–35 | Covered |
| Authorisation not weaker than arm/disarm | D-3 fresh UV passkey, own purpose, disarm posture, tests 24–28 | Covered |
| GUI and docs show effective value and source | §6 `ThresholdInfo`/`threshold_line`, §12 docs, tests 41–43, 47 | Covered |
| Source of truth and precedence | D-1, `effective_threshold`, tests 11–14 | Covered |
| Bounded validation, never clamp | D-2, tests 4–5, 26–27 | Covered |
| Push notice decision | D-5 (none, like arm/disarm, F10) | Covered |
| Interaction with a count in progress | D-4, tests 16–22 | Covered |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| MIN/DEFAULT/MAX threshold 1/3/10, `Threshold::new(u64)` | `crates/intruder/src/lib.rs:27-31,79` | 1/3/10, `new(u64)` | Yes |
| Machine threshold private, no getter/setter | `machine.rs:161,178` | yes | Yes |
| Fire rule `count + 1 >= threshold` | `machine.rs:349-350` (`next < threshold` else fire) | equivalent | Yes |
| Runtime copies the config threshold; snapshot reports the copy | `crates/remote/src/intruder.rs:208,257,366` | yes | Yes |
| `ArmedState` `deny_unknown_fields`, `v` check | `state_file.rs:35,147` | yes | Yes |
| Shared atomic writer `write_atomic_owned(.., Durability::Synced)` | `state_file.rs:240` (`pub(crate)`) | dir owner + `0o022` check, `O_EXCL|O_NOFOLLOW` 0600 temp, fsync, rename, dir fsync | Yes |
| `accepts_body` lists twelve routes, doc says eleven | `routes.rs:480-504` | 12 arms, "eleven" | Yes (F7 drift real) |
| Pinned phrase "eleven body routes" | `tests/invariants/src/intruder_alarm_contract.rs:511` | yes | Yes |
| Challenge formula `7×… + 5×… + 4×…×… + …` | `challenge.rs:143`, pin `intruder_alarm_contract.rs:528` | `pool_of` today: authenticated 7, caller 7 (Login, Locate omitted from doc), per-session 5 (Locate omitted) | Yes (F8 drift real) |
| New formula 8/8/6 | `pool_of` + new purpose | 8/8/6 | Yes |
| Per-session cap arm | `challenge.rs` `ChallengePurpose::IntruderDisarm => MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES`; `_ =>` falls to the UNLOCK cap | yes | Yes (explicit arm specified) |
| Disarm route gate order | `server/intruder_handlers.rs:319-411` | CSRF, enabled, runtime, rp_id, body, host gate, lockout, body read, decode, assertion decode, check, persist, apply | Yes |
| Disarm not in `requires_tailnet_session` | `routes.rs:535-549` | not listed (Locate is) | Yes |
| `INTRUDER_ROUTE_LOCK_WAIT_MS` 11 s, tick 1 s | `crates/remote/src/lib.rs:840,855` | 11_000 / 1_000 | Yes |
| `intruder_handlers.rs` size | `wc -l` | 444 | Yes |
| `soos-remote` `src/` past 20,000 lines | AGENTS.md | ~20,190 | Yes |
| Status nine keys; card reads `view.threshold` | `app.js:2597` | yes | Yes |
| GUI `IntruderSnapshot.threshold` from `remote.toml` | `crates/gui/src/intruder_switch.rs:52,92-97` | yes | Yes |
| ITA64..ITA70 free, walkthrough 422 next | matrix ends at ITA63; walkthroughs end at 421 | yes | Yes |
| Same-uid forgery outside the threat model | ADR 2026-12-10 "Intruder Alarm…", Residuals ("same trust class as `remote.toml`") | yes | Yes |
| "Every existing test stays byte-identical except 48 and 49" | `tests/invariants/src/remote_direct_biometric_contract.rs:213-237`; `crates/remote/src/intruder.rs:997` | see findings 1 and 2 | **No** |

## 3. Pillar Analysis
### Pillar 1 — Architecture & threat model
- Scenario: a same-uid process writes `{"threshold":10}` to weaken the alarm. In the recorded
  threat model (same-uid deletion of the armed-state file already disarms; same trust class as
  `remote.toml`); the engine audits a `changed` line. PASS.
- Scenario: the file becomes corrupt after a phone value of 1. Fallback to the `remote.toml`
  value (weaker) with one WARN; never disarms, never rings; visible in the GUI line and journal;
  stateless, so GUI and engine agree on the file part. PASS (see finding 6 on repair).
- Scenario: a GUI or another local writer races the file. Only `soos-remote` writes it, under the
  transition lock, by atomic rename; the GUI is display-only and test 45 pins the writers. A hand
  edit racing a phone write is last-rename-wins, never a torn read. PASS.
- Scenario: GUI and engine disagree. The engine uses the start-up `remote.toml` value, the GUI
  the live file; after an unrestarted `remote.toml` edit they differ. Pre-existing. MINOR (7).
### Pillar 2 — PAM deadline & concurrency
- No PAM, daemon or camera change. `sync_threshold` is a bounded ≤128-byte read under the
  transition lock (same pattern as `read_armed`); the route write runs on `spawn_blocking` under
  the lock with the 11 s lock wait. Lock order unchanged. PASS.
### Pillar 3 — Panic safety & fail-closed
- Scenario: a lowered threshold already reached. D-4 clamps the count to `t-1` and never fires on
  the change; the next failure fires. A wrong implementation (fire immediately, reset to 0)
  fails tests 16 and 34. PASS. Firing at the next failure rather than immediately is the right
  call: the change is made by the owner holding the phone, and an immediate ring would be a
  passkey-gated ring start outside the machine's trigger path.
- Scenario: the directory fsync fails after the rename: `write_atomic_owned` returns `Io`, the
  route answers `503 state_not_saved`, the machine is unchanged, but the file holds the new value
  and the next tick applies it with a `changed` line. Same as the arm path. MINOR (5).
- Nothing can start a ring or disarm (separate file, `set_threshold` returns no action,
  proptest 22). PASS.
### Pillar 4 — Dependencies
- No new crate or dependency (`serde`, `serde_json`, `proptest` already in `soos-intruder`);
  `#![forbid(unsafe_code)]` kept. PASS.
### Pillar 5 — Data confidentiality
- Audit lines carry a `u8`, the path class and an 8-hex credential hash; the body echoes only the
  integer. The reader reuses `O_NOFOLLOW|O_NONBLOCK`, fstat owner/mode/size and `take(max+1)`; the
  writer reuses the owner-checked atomic helper. PASS.
- Challenge store: one new `(class, IntruderThreshold)` pool per class, each bounded like disarm;
  the corrected formula stays a valid (loose) upper bound. PASS.
### Pillar 6 — Test integrity
- Scenario: the developer adds the card ceremony.
  `test_rdb_s2_unlock_and_camera_name_the_registered_credentials` pins
  `app.matches("getAssertion(options.body, true)").count() == 6`, `getAssertion(` count 8, and
  the literal inside `function disarmIntruder(`. A new ceremony adds a seventh call (fails the
  count); "reuse the disarm ceremony helper" moves the call out of `disarmIntruder` (fails the
  body check; no such helper exists, `disarmIntruder` is monolithic). An existing test must
  change, and the spec declares only two migrations. MAJOR (1).
- Adding `threshold_path` to `IntruderWiring` breaks the struct literal of the in-crate test
  helper `ringing_runtime` (`crates/remote/src/intruder.rs:997`). MINOR (2).
- The two declared migrations: both are doc-text pins whose text is already false (F7, F8) and
  would be more false after the change; migration 1 adds assertions, migration 2 keeps the
  existing arm string and adds one. Necessary and minimal. PASS.
- Determinism: paused Tokio time, scripted ring double, pure machine and proptests. No audio
  (no real `soos-ring`, no sink). PASS.

## 4. Findings
1. **[MAJOR]** Undeclared third contract migration:
   `tests/invariants/src/remote_direct_biometric_contract.rs`
   `test_rdb_s2_unlock_and_camera_name_the_registered_credentials` (lines 213–237) pins six
   `getAssertion(options.body, true)` call sites, eight `getAssertion(` occurrences and the
   literal inside `function disarmIntruder(`. The §5 ceremony cannot ship without changing it,
   and §5's "Reuse the disarm ceremony helper" names a helper that does not exist. Required:
   choose and declare in §7 and §11 Q1 (owner authorization): (a) recommended, a new
   `function saveIntruderThreshold(` with its own `getAssertion(options.body, true)`, migrating
   6→7 and 8→9 and adding it to the function list (additive, `disarmIntruder` untouched); or
   (b) an extracted helper, migrating the body check. Drop or align the "no new helper copy"
   sentence; totals become 50 tests, 3 migrations.
2. **[MINOR]** `IntruderWiring.threshold_path` breaks the in-crate test helper literal
   (`crates/remote/src/intruder.rs:997`). Prefer deriving the path inside the runtime from
   `state_path`'s directory and `THRESHOLD_FILE_NAME` (same directory by D-1; no wiring change,
   no test touched), or declare the compile-only `threshold_path: None` addition.
3. **[MINOR]** AGENTS.md: the next #671 extraction of `remote` is due "before it grows further";
   §11 calls the +260 lines "no answer needed". Make it an explicit owner question (Q2) with the
   default stated.
4. **[MINOR]** §4.4 maps `ThresholdSource::Phone` to `source=file` and `RemoteToml` to
   `source=remote_toml`; state the mapping in one table so the tester pins exact strings, and say
   whether test 38 expects a `changed source=remote_toml` line alongside the WARN when a valid
   file turns unreadable.
5. **[MINOR]** Add to §8 and the docs the after-rename `NotSaved` case (route says
   `state_not_saved`, the next tick applies the value with a `changed` line).
6. **[MINOR]** `Unchanged` when the source is `remote.toml` (or the file is unreadable) writes
   nothing, so the card hint ("The PC keeps it and uses it instead of remote.toml") is false and
   a corrupt file cannot be repaired from the phone. Recommended: `Unchanged` only when the
   source is already a readable `Phone` file; otherwise write, and test it.
7. **[MINOR]** D-1's "same stateless rule" holds for the threshold file only: the engine keeps
   the start-up `remote.toml` value, the GUI reads it live (pre-existing). Note it in
   `Docs/GUI_APPLICATION.md` and `Docs/REMOTE_COMPANION.md`.
8. **[MINOR]** Step 10 (`threshold_out_of_range` neither counted nor consuming) deviates from
   "every malformed body is counted"; it leaks nothing and cannot help a brute force, but record
   it in the ADR consequences. List the `test_ia839_` invariant prefix in the ITA70 matrix row.

## 5. Verdict (revision 1, superseded)
REVISION_REQUIRED for revision 1 (`34be5b2e`); see §6 for the final verdict.

Previous verdict line: REVISION_REQUIRED

The design (separate owner-checked file, stateless precedence, fresh UV passkey under its own
purpose, fire at the next failure) is sound and grounded in the code. The revision is narrow:
finding 1 (a third, undeclared contract migration needing owner authorization) plus the minor
clarifications 2–8.

## 6. Re-evaluation of Revision 2 (`9711c97f`)

| Finding | Resolution in revision 2 | Verified | Status |
|---|---|---|---|
| 1 MAJOR | §5 new top-level `function saveIntruderThreshold(` with its own `getAssertion(options.body, true)`; `disarmIntruder` untouched; §7.3 migration of `test_rdb_s2_…` (function added to the list, 6→7, 8→9, handler list and `false` count unchanged); test 50; handlers kept out of `server.rs`/`ring_handlers.rs` (the files `all_handlers` scans) | `remote_direct_biometric_contract.rs:75-82,213-237` | Resolved |
| 2 MINOR | `threshold_path` derived in `IntruderRuntime::new` from `state_path`'s directory; `IntruderWiring` unchanged | `main.rs:276` `state_path_next_to(&config_path)`, so the same directory as `remote.toml`; `intruder.rs:997` literal untouched | Resolved |
| 3 MINOR | Owner ruling F3: feature first, #671 extraction in the next PR; walkthrough "Next" names it | §0, D-7, §12 | Resolved (owner ruling) |
| 4 MINOR | §4.4 mapping table (`Phone`→`source=file`, `RemoteToml`→`source=remote_toml`); WARN plus one `changed` line only when the value changes; test 38 pins both cases | §4.4, test 38 | Resolved |
| 5 MINOR | §8 row for the after-rename fsync failure; REMOTE_COMPANION note | §8, §12 | Resolved |
| 6 MINOR | `Unchanged` only when a readable phone file already holds the value; otherwise written (a corrupt file is repaired); test 30 covers the three cases | §4.2, §4.3, test 30 | Resolved |
| 7 MINOR | D-1 note, GUI and companion docs, ADR consequence | D-1, §12 | Resolved |
| 8 MINOR | ADR consequence for the uncounted `threshold_out_of_range`; ITA70 row names `test_ia839_` | §10, §12 | Resolved |

Owner authorization: ruling Q1 of 2026-12-14 authorizes all three migrations (48, 49, 50). Each one
changes only an expected value or adds an assertion. No check is weakened, and every other existing
test stays byte-identical.

New checks on revision 2:
- With no `state_path`, the derived `threshold_path` is `None`. The engine treats the file as missing,
  and the route answers `Unavailable`, the same as the arm and disarm path. Consistent.
- Test 30's third case (a corrupt file, then setting the `remote.toml` value) writes and audits `set`.
  The machine value does not change, so the engine sees no change on later ticks and logs no
  `changed` line. Consistent with test 29's "no `changed` line".
- Nothing audible: the tests use the scripted ring double and paused time only.

No open findings.

## 7. Final Verdict
VALIDATION_VERDICT: APPROVED
