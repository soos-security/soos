# Candid Review Report

- **Date**: 2026-12-04
- **Target Branch**: `feat/remote-ring`
- **Base (merge-base)**: `11ac64c`
- **Reviewed-Diff-Fingerprint**: `a4dfa1dbcb3b44b2f33049f4dc4142539f004821fdb347313037d3e1e94d2496`
- **Audited Files**: PR 1 of GitHub #678 (re-review at 65b3bc1: the code is unchanged since the approved 79cf86d; the delta is the Phase 6 documentation plus the fix of my two documentation findings): new crate `crates/ring` (supervisor, restore file, PipeWire and Pulse adapters, tools, tone, mock), `crates/remote/src/{ring.rs,server/ring_handlers.rs,server.rs,routes.rs,challenge.rs,auth.rs,audit.rs,push.rs,config.rs,main.rs,lib.rs}`, web assets (`app.js`, `index.html`, `style.css`, `sw.js`), `scripts/{setup.sh,install_remote.sh}`, Android tour step (`Tour.kt`, `TourCard.kt`, `strings.xml`, `TourControllerTest.kt`), setup fixtures, ring tests in `crates/ring/tests` and `crates/remote/tests`, `tests/invariants` (`remote_ring_contract.rs` plus migrations), `Docs/`, `AI/` and `README.md`.

## 1. Executive Summary

The diff was read in full (static review, no build). The architecture holds: `soos-ring` is a leaf crate with `#![forbid(unsafe_code)]`, no async runtime, one supervisor thread that alone owns the sink, the snapshot and the deadline, and one place that spawns processes (absolute root-owned candidates, cleared environment, cwd `/`, bounded time and bytes). The ring start requires a fresh user-verified passkey assertion under its own `Ring` challenge purpose and pools, and the cooldown and hourly cap are re-checked after the passkey await, under the start lock, immediately before `start` (constraint 21, verified in code below). Restore is persisted before the first mutation, silences the playback first, is retried with a bound, and runs on every end path including `Drop`, supervisor panic (`catch_unwind` then `finish`), and `serve` shutdown (`finish_ring` after the supervised tasks are aborted and before the connections are aborted).

Every change to a pre-existing test or fixture matches spec sections 20, 20.4 and 20.5 and only adds a key, field, pool or step to an exact contract; no assertion got weaker (section 2). No volume, duration, device name or tool name reaches logs, audit lines, HTTP bodies or push payloads. No lexical contract is evaded (the `make` conflict was resolved by rewording, not by splitting the word). English-only policy is respected.

Phase 6 delta (1db081d, `git diff 79cf86d HEAD`: `AI/VERIFICATION_MATRIX.md`, `AI/BACKLOG.md`, `AI/DECISIONS.md`, `AI/walkthroughs/279_remote_ring.md`, `Docs/RING_CRATE.md`, `Docs/REMOTE_COMPANION.md`, documentation only, no code) was checked against the code and for honesty; see section 4. Findings: no CRITICAL, no MAJOR; the two MINOR documentation inaccuracies and the NOTE found in the previous round are fixed in 65b3bc1 (checked below). The three MINOR supervisor defects of the first round (an abandoned queued start could still ring unwatched, an unbounded stale-probe backlog, a missing backend hint when adopting a leftover record) are fixed in 79cf86d with regression tests in cadb01b; section 4 records the verification. Two suggestions remain, and the owed physical evidence R1 and R9 is not something the diff can prove; see the verdict note.

## 2. Test Changes (mechanical listing, with justification per change)

Commands run on `target/candid_diff.patch` (task step 3). Removed or changed assertion lines are all in files listed here; the only escape-hatch hit is the production constant `let tolerance = 656_u64;` in `crates/ring/src/supervisor.rs` (`level_matches`, Pulse raw values within 1 percent; a runtime read-back rule, not a test tolerance). No `#[ignore]`, `should_panic` or `cfg(any())` was added.

Pre-existing tests and fixtures touched, each checked against the spec list:

| Item | Change in the diff | Spec | Verdict |
|---|---|---|---|
| `activity_push_tests.rs` helper `notice` and exact key set | `funnel_rings: 0` added; expected sorted vector gains `"funnel_rings"`; one new equality assertion; still an exact-set equality | 20 items 1, 2 | PASS, additive |
| `server.rs` `passkey_change_sink` | `..ActivityNotice::default()` added (production compile fix) | 20 item 3 | PASS |
| `alerts_server_tests.rs` (and 11 other harness literals) | `ring: RingConfig::default()` field added to `RemoteConfig` literals | config migration | PASS, no behaviour change |
| `auth_store_tests.rs` `test_rmc_challenge_pools_are_bounded_without_eviction` | two pools `(Tailnet, Ring, None)` and `(Funnel, Ring, session)` appended to the table; nothing removed | 20 item 14 | PASS |
| `tests/fixtures/setup/remote*.toml` (3) | one line `ring = true` after `camera_view_funnel`; still byte-equal to the rendered config | 20 item 5 | PASS |
| `setup_user_phase_contract.rs` (`BOOL_KEYS` 7 to 8, `managed_remote`, 10 call sites) | each site gains a trailing `true` for `ring` | 20.1 | PASS, all ten resolve to `true` |
| `setup_deps_contract.rs` (`BOOL_KEYS`, `managed`, `SRD_DEFAULT`, `managed_carried`, SDP14, SDP27, SRD2 to SRD6, every site) | trailing `true`; the two documented `false` sites are `[false; 8]` (`escapedkey` row, whose needle list gains `, ring`, and SRD5) | 20.2 | PASS; I checked that exactly those two resolve to `false` and every other site is `true`, none forced by rule |
| `readme_contract.rs` RDM10 | `COMPANION_EXPOSURE_KEYS` gains `ring`; the key check moved from `contains(key)` to `contains("`key`")` (a code span); RDM12 expectation gains `"ring"` | 20.3 | PASS and stricter: the bare word `ring` inside "during" or "bring" can no longer satisfy it |
| `remote_battery_contract.rs`, `remote_companion_contract.rs` RMC-S4 | `soos-ring` added to the exact dependency allow-list and to the dev-dependency allow-list; "no other soos crate" kept for everything else | 20 item 12 | PASS. Note: spec item 12 also names `remote_camera_contract.rs` RLC-S1, which needed no edit (it only requires `soos-protocol` and `jpeg-encoder` to be present) |
| `tests/invariants/src/lib.rs` | `"ring"` added to `test_business_crates_forbid_unsafe_code` | 20 item 13 | PASS |
| `remote_tour_contract.rs` | `STEPS` 8 to 9 with "Find my PC" at the documented position; phone-only list and step indexes extended; new text assertion | 20 item 11 | PASS, additive |
| `android_tour_contract.rs` | `STEPS` 10 to 11, `WEB_APP_STEPS` gains `find_my_pc` | 20.4 item 4 | PASS |
| `remote_direct_biometric_contract.rs` S-2 and S-5 | `all_handlers()` also scans `server/ring_handlers.rs`; named set is exactly `["unlock_options","camera_options","ring_options"]`; `getAssertion(options.body, true)` 2 to 3, total `getAssertion(` 4 to 5, naming handlers 2 to 3 | 20.4 item 3 | PASS. Verified the scan did not get weaker by the file move: it reads both files and the equality stays exact |
| `crates/ring/tests/restore_file_tests.rs`, `common/mod.rs`, `remote/tests/common/ring.rs` | every `tempfile::tempdir()` became `private_tempdir()` (chmod 0700) | 20.5 item 1 | PASS. The production rule (directory must have no group or other bits) is unchanged and `test_rng_persist_refuses_loose_or_foreign_directory` still sets 0755 and 0770 and asserts `BadDirectory` |
| `ring_server_tests.rs`, `ring_routes_tests.rs`, `remote_ring_contract.rs` | wire names `ring_cooldown` to `ring_too_soon`, `cooldown_s` to `retry_after_s` (a pure rename, same assertions) | 20.5 item 2 | PASS |
| `ring_server_tests.rs::test_rng_stop_does_not_push` | ring started with `Some(120)` s instead of the 30 s default | 20.5 item 5 | PASS. The old 61 s of virtual time outlived the 30 s ring, so the test never reached a stop; the change makes the assertion bite instead of weakening it |
| `setup_deps_contract.rs::test_rng_installer_summary_sentence` | "make this PC play an alarm" became "ring this PC with an alarm" | 20.5 item 6 | PASS. `test_set_s2` forbids the shell word `make`; the author reworded instead of using a split-word evasion |
| `TourControllerTest.kt::stepsAreTheIntroductionThenTheFeaturesInOrder` | `FIND_MY_PC` inserted after `REMOTE_LOCK`, `TOTAL` 10 to 11, `LAST` 9 to 10, shared steps 8 to 9; all assertions stay exact | 20.5 | PASS (CI only, see section 6) |
| `crates/remote/assets/sw.js` | comment-only | 20 item 15 | PASS |

No other existing test was modified. The new test files (`crates/ring/tests/*`, `crates/remote/tests/ring_*`, `challenge_tests.rs`, `remote_ring_contract.rs`, the `test_rng_*` additions) are all new in this branch.

## 3. Deep Reasoning Audit

### Logic & Architecture

- **(b) Auditor constraint 21, cooldown and hourly cap after the passkey await.** `ring_start` (`crates/remote/src/server/ring_handlers.rs`) pre-checks the gate before the body (no budget burned), then awaits the body, the assertion check and the counter persist. `run_start` then takes `ring.start_lock()` (a `tokio::sync::Mutex` held across the whole start), calls `precheck(ring)` again (phase busy check, then `RingGate::check` with a fresh `since_last_end`), runs `control.start` inside `spawn_blocking`, and only then calls `gate.record_start`. The re-check, the start and the record are one critical section, so two valid starts cannot both pass a cooldown the first one creates. Scenario tried: two requests that both passed the early pre-check, the first wins the lock and rings; the second sees `already_ringing` or `ring_too_soon`. PASS by reading the code, not only by T-10.
- Gate order matches spec 6.1: CSRF, enabled, kill switch, `rp_id`, body present, host, lockout, pre-check, logind snapshot, bounded body, strict decode (`StrictU64` rejects negative, fractional, string, null), request bounds, UV assertion, counter, audit, start. Refusals before the passkey count no failure. User verification is enforced for every non-Login purpose in `check_assertion`.
- `ring_options` shares the unlock limiter key and the lockout; Ring challenge pools are separate (tailnet 4, per-session Funnel plus a total of 16, never evicting) and a Ring challenge cannot validate as Unlock or Camera and the reverse (`challenge_tests.rs`).
- Stop requires no passkey (spec section 13) but the route is not Funnel-public (`is_funnel_public` unchanged), so Funnel callers need a web session; CSRF requires the custom header.
- Watcher: stops on the unlock edge, vanished session, kill switch, revoked web session or shutdown; a logind read error keeps the previous observation (never "unlocked"). The lock state is snapshotted before the body and passkey, so a stale snapshot can only make the watcher stop earlier, never later.
- One residual: a watcher that is mid-await when its ring ends could call `stop` on a following ring. The 10 s cooldown makes this unreachable in practice (see SUGGESTION 1).

### PAM Concurrency & Deadlines

Not applicable: no change to `crates/pam`, `crates/daemon`, or any dependency edge into them (`soos-ring` is depended on only by `soos-remote`, guarded by the new invariants). `soos-remote` keeps its current-thread runtime; blocking audio work runs on the supervisor thread or in `spawn_blocking`.

### Panic Safety & Fail-Closed

- **(c) Restore on every end path.**
  - Normal end (stop, timeout, unlock, kill switch, session revoked or gone, playback failed, shutdown): `end()` records the end, drops `ring`, stops the playback, then `restore_held()` (3 attempts, 250 ms apart, within a 2.5 s budget on the supervisor clock), then Idle. Silence strictly precedes the restore.
  - Failure to restore keeps `held` and the record and sets `restore_pending`; the next start runs `retry_pending` first and refuses with `restore_pending` (503) while it cannot restore. The owed snapshot is never overwritten while `held` is set.
  - Start aborted or failed after the commit point (`persist` succeeded): `abandon_start` ends the phase, stops any playback and restores. The final abort check sits in the same critical section that sets `Ringing`, so a stop is ordered strictly before or after it.
  - Panic in the event loop: `worker_main` wraps it in `catch_unwind`, then runs `finish()` (stop playback, one best-effort restore) in a second `catch_unwind`, then `mark_closed`. All locks recover from poisoning.
  - `Drop` of `RingSupervisor`: latches closing, aborts a start, queues `Shutdown`, waits at most `DROP_JOIN_MS` and detaches a thread that misses the bound; it never waits on itself.
  - SIGTERM inside `serve`: after `shutdown` resolves, `closing` is latched, the supervised tasks are aborted, then `finish_ring` aborts the watcher and runs `control.shutdown(4 s)` in `spawn_blocking` under a 5 s `timeout`, before the connection set is aborted. This runs on both the `Ok` and the `Err` result. A start in flight sees the closing latch at the next `guard`. If `serve` itself never runs to that point, the `Arc<dyn RingControl>` drop path above restores.
  - Crash or SIGKILL: the record is in `$XDG_RUNTIME_DIR` (checked absolute, a directory, owned by the uid, no group or other bits, never replaced by `/tmp`); `ring_wiring` runs `recover` at startup under a `START_DEADLINE_MS` timeout (`Restored`, `KeptForRetry` or `Discarded`, never fatal). A record older than one hour or from the future is refused and cleared on purpose. The child playback process exits on stdin EOF when the parent dies.
- No `unwrap`, `expect`, `panic!`, `todo!`, `unreachable!` or indexing in production code of `crates/ring` and `crates/remote` additions (mechanical scan); the only hits are in `mock.rs`, which exists only behind the `mock-audio` feature, enabled solely as a dev-dependency of `soos-remote` and `soos-ring`.
- Fail-closed: every audio error maps to a fixed 503 code; nothing converts an error into a started ring.

### Test Integrity & Anti-Weakening

Section 2. New tests are specific: `test_rng_ring_pools_are_separate` proves purpose confusion both ways with consumption; `test_rng_funnel_rings_merge_saturates` pins saturation; the RDM12 migration got stricter. A plausible wrong implementation (cooldown only checked before the passkey) would be caught by T-10 only if it interleaves two starts, which is why the code read in section (b) above was necessary.

### Memory, Bounds & Secrets

- **(d) Child-process hygiene.** `base_command` is the one command builder: absolute program (fixed candidate lists, root-owned, no group or other write, executable, resolved afresh on every call), arguments passed separately (never a shell), `env_clear()` plus only `XDG_RUNTIME_DIR`, cwd `/`, stdin and stderr null, stdout null for setters. Queries read at most `max + 1` bytes on a reader thread (16 KiB, 1 MiB for the two enumerations) and are killed and reaped past 1.5 s; the reader wait after a kill is 100 ms and the thread is detached. Playback is `pw-cat` or `pacat` fed by a pump thread in fixed chunks; `stop` kills, reaps and waits at most 300 ms for the pump; `Drop` calls `stop`. Sink names that reach an argument are validated by `SinkId` (`[A-Za-z0-9._:-]{1,128}`, no leading `-`), ids are `u32`, every write is preceded by a `wpctl inspect` that re-checks the node name, duplicates are dropped and the list is capped at 32. Request body, JSON numbers and restore file (read through the opened handle, bounded) are all bounded.
- **(e) No leak.** The wire carries only one of two output words, fixed English reasons, `retry_after_s` and the constant bounds. Audit lines are `ring requested path credential` (the same attribution as unlock), `ring started`, `ring ended`, and a rate-gated `ring refused`; none has a volume, a duration or a device. The only `tracing` lines in `crates/ring` are fixed sentences; `debug!` lines in `ring_handlers.rs` carry only error enums. The Funnel push carries a count only (`funnel_rings`), the generic preview hides the word "ring", and `sw.js` is comment-only. The web app never renders a value a device reported.
- Zeroize: the assertion body is dropped right after decode, as the unlock path does.

### Supply Chain & Automation

`Cargo.lock` adds only the workspace crate (no external crate; the crate uses `thiserror`, `serde`, `serde_json`, `tracing` and dev `tempfile`, `proptest`). No `deny.toml`, `.github/` or hook change. The remote dependency tree check for the third-party crate named `ring` compares package names exactly, and the new package is `soos-ring`, so it is not caught. `scripts/setup.sh` changes: `COMPANION_KEYS` gains `ring`, the associative arrays are populated then marked `readonly`; the upgrade note is explicit; a hand-written file is never edited.

### English-Only Policy

- **(f)** Scanned every added line for French words and non-ASCII characters outside typographic punctuation: none. Commit subjects are English and conventional.
- **(g)** No evasion of a lexical contract found: the one collision (`test_set_s2` forbids `make`) was fixed by rewording the sentence and the spec records that the split-word route was rejected; no `concat!`, string concatenation, `""` splitting or `OsStr::from_bytes` in ring sources; the only `Command::new` takes a resolved absolute path (T-7 `test_rng_s5_no_bare_command_name`). The RDM10 change closes, not opens, a lexical hole.

## 4. Detailed Findings & Action Items

### Phase 6 documentation delta (1db081d)

Verified:
- Every test name cited in the added matrix and walkthrough text (about 106 names, extracted mechanically) exists as a `fn` in `crates/` or `tests/`; the only two non-matches are the glob prefixes `test_rng_` and `test_rng_installer_` used as wildcards.
- Backlog ticks are only #678.1, #678.2, #678.3; #678.4 (PR 2) stays open and now says the Android tour step already landed in PR 1. The issue stays open (`Refs #678`).
- RNG18 (R1 and R9) is `Pending hardware evidence (not verified; no automated test can prove it)`; no row claims R1 or R9 verified. RNG17 (Android tour) is `Implemented`, with the Android unit test labelled CI-only. RNG14 is `Implemented`, saying five of the eight tests need `/usr/bin/bash` and are authoritative in CI only; this matches the host fact and the test list (five run `setup.sh`). `cargo deny` is labelled CI-only in RNG10 and the walkthrough. The walkthrough records the 80 versus 75 differential honestly.
- Walkthrough 279 is the next number (277, 278 exist), English, with no absolute `/home` path; the three issue-comment links exist on issue 678 (`gh`); `python3 scripts/sync_issue.py --check` prints OK; the ADR and the two Docs updates (RNG1 to RNG18, the regression paragraph) match the code of 79cf86d.

Previous-round findings, all fixed in 65b3bc1 (`git diff 1db081d HEAD` is exactly two files, four changed lines):
- **[RESOLVED]** Row RNG12 now says "see RNG18" (the pending R9 evidence); verified in the diff.
- **[RESOLVED]** Row RNG11 no longer cites `alerts_server_tests.rs`; the remaining citations were already checked to exist.
- **[RESOLVED]** Walkthrough 279 section 8 no longer states unrecorded per-binary counts; it says every ring test binary is green with 0 failed and that the per-binary counts were not recorded. No other line of either file changed. The coordinator reports `matrix_citations` 10 passed; I did not re-run it.

### Code (carried over from the 79cf86d review; unchanged)

Re-review of the fixes (`git diff 8262753 HEAD`: only `crates/ring/src/supervisor.rs`, `crates/ring/src/mock.rs`, the new `crates/ring/tests/candid_regression_tests.rs` and spec section 20.6 changed; every other file is unchanged, so the conclusions of section 3 are carried over).

- **[RESOLVED]** Abandoned queued start. `Command::Start` now carries an `Arc<AtomicU8>` claim (pending, taken, abandoned). The supervisor does a compare-and-swap pending to taken before any other work in `handle_start`; the timed-out caller does pending to abandoned. Exactly one wins. Case A, caller wins: it returns `AudioUnavailable`, and the later dequeue fails its swap, answers `Aborted` and returns before any sink call or phase change (phase stays Idle, no snapshot, record or playback). Case B, supervisor already claimed it: the caller waits one more bounded interval (setup is bounded by the start deadline), returns the real result if it arrives, and only then falls back to `stop(StartFailed)`, which aborts a `Starting` phase or queues a `Stop` for a `Ringing` one. I found no window where the caller sees a failure while the start proceeds unknown: the claim is taken before the phase leaves Idle, and the late `stop` covers the remainder. Residual: if the second wait also times out the supervisor is wedged inside a tool call; the abort flag is then honoured at the next `guard`, which is the same guarantee as before.
- **[RESOLVED]** Probe backlog. `current_output` pushes the caller's reply onto `Inner::probe_waiters` and queues a `Probe` only when `probe_active` is false, all under the state lock; `handle_probe` re-checks the cache (or the live output while ringing), runs the tools at most once, then clears `probe_active` and takes every waiter under the lock and answers them all. A caller that joins after the answer was computed but before the take is still answered; one that arrives after the take queues a fresh probe. No lost wakeup. Closing paths: `mark_closed` (also reached after a worker panic, because `worker_main` catches the unwind and calls it) drains the waiters with `SupervisorGone` and resets `probe_active`; `current_output` refuses once `closing` is latched; a `Probe` queued before a `Shutdown` is still popped and answered before the loop exits. Waiters whose caller timed out leave a dead sender that is dropped at the next answer; its number is bounded by the request rate over one probe duration. Nothing can deadlock: the lock is never held across a tool call or a `send`.
- **[RESOLVED]** `adopt_leftover_file` now calls `self.sink.prefer_backend(record.backend)` before `resolve`, like `RestoreFile::recover`.
- **Regression tests are not vacuous.** `test_rng_abandoned_queued_start_never_rings` parks the supervisor in `list_sinks` with a real probe, lets a real `start` time out behind it, releases, forces a queue drain with a second probe and asserts no snapshot, force, playback or restore call, phase Idle, no record file; against the old code the dequeued start would mutate and the assertion fails. `test_rng_concurrent_probes_run_the_tools_at_most_once` asserts exactly one `ListSinks` and one `DefaultSink` for five concurrent callers (the old code ran five) and none for a later in-cache probe. `test_rng_leftover_record_is_restored_through_its_own_backend` uses a mock that answers `Gone` unless `prefer_backend` named the family, and asserts the record's own level is written back before the new ring forces its level.
- **Mock changes do not weaken any existing test.** They only add `prefer_backend`, `require_backend_for_resolve` and `preferred_backend`; both new state fields default to `None`, so `resolve` is unchanged for every existing test. No existing test was edited in 79cf86d or cadb01b (spec 20.6 says the same and the diffstat agrees).
- **[SUGGESTION]** `crates/remote/src/server/ring_handlers.rs:449` — The watcher cannot tell its own ring from a later one; it re-checks only `phase` before awaits. Safe today because of the 10 s cooldown, but a generation number returned by `start` and checked by `stop` would make it structural.
- **[SUGGESTION]** `crates/remote/src/server/ring_handlers.rs:96` (`ring_status`) — `reachable` mirrors `enabled`, so an enabled ring whose supervisor could not be wired (bad runtime directory) shows an enabled button that always answers 503. Consider `reachable = ring wired`.

## 5. Final Verdict

**Physical evidence R1 and R9.** The code is fail-closed for both risks (a `wpctl` that dies under `MemoryDenyWriteExecute` or a failed sink probe makes `start` return `audio_unavailable` and changes nothing), so neither can corrupt the volume or ring wrongly; they do not justify `CHANGES_REQUESTED` on the diff. They do decide whether the default-on promise holds: `setup.sh` writes `ring = true` for every user (owner answer Q1), so on a distribution where `wpctl` fails under the unit's sandbox the feature would be on by default and always refused. I recommend the PR description records the R1 result on at least one non-NixOS distribution (Arch or Debian family) and the R9 result on a live Bluetooth or HDMI default before merge, as the spec itself requires, and that the merge waits for it. If R1 fails, the correction is a documented unit-level exception or a Pulse-family preference, not a weaker test.

No CRITICAL, MAJOR or open MINOR finding. The two code SUGGESTIONs are optional follow-ups; R1 and R9 remain the owed pre-merge evidence (RNG18).

**VERDICT: APPROVED**

## 6. Not Verified

- Nothing was built or run by this review; only `scripts/sync_issue.py --check` and `gh issue view` were run (the new tests were read, not executed; the 741 passing tests and the 10/10 of `candid_regression_tests` and `supervisor_tests` are the developer's report); fmt, clippy and the 738 passing tests are the developer's host facts. The invariants suite has 80 failures on this NixOS host against 75 at the base; I verified by reading that the 5 new ones are the `test_rng_installer_*` tests that need `/usr/bin/bash`, and I could not rule out a new failure hidden among the 75 baseline ones, so CI on a standard host is the real gate.
- `matrix_citations` and the test runs reported in the walkthrough were not re-run by me.
- Android (`Tour.kt`, `TourCard.kt`, `strings.xml`, `TourControllerTest.kt`) and `cargo deny` are CI-only here; I read the Kotlin test change and the Rust-side byte-equality contract but did not run either.
- Real audio behaviour (R1 `wpctl` under `MemoryDenyWriteExecute`, R9 Bluetooth or HDMI default to internal speaker, ring while the lid is locked) and the PipeWire socket access under the unit's `RestrictAddressFamilies=AF_UNIX` were not exercised.
- Spec section 9 and the Docs claims about distribution tool paths beyond `/usr/bin`, `/usr/local/bin` and the NixOS system profile were not checked on other distributions.
- The `cargo build --timings` critical path that AGENTS.md requires in the PR description is a PR-body item and not visible in the diff.
