# Plan Evaluation Report
- **Date**: 2026-12-03
- **Issue**: GitHub #678 — feat(remote): ring the PC from the phone at a forced volume ("find my PC")
- **Spec evaluated**: `AI/architect_spec_remote_ring.md` (commits 54f8b48, 787645a), with the owner decisions and the output-device amendment in the issue comments
- **Branch**: `feat/remote-ring`
- **Base commit**: `11ac64c` (main at branch creation)

## 1. Coverage Matrix

| Issue acceptance line / owner decision | Spec element | Status |
|---|---|---|
| ADR, bounds, volume override, #570 interaction, "ring" moved out of section 9 | §15 ADR draft, RNG-S18 (`Docs/REMOTE_COMPANION.md:2287` is the bullet) | Covered. The ADR draft is inconsistent with the spec (finding 11) |
| Route refuses no session / no fresh passkey / out of range / Funnel policy | §6.1 gates, §6.3 table, RNG-S8/S9/F4 | Covered, except the unreachable `ring_tailnet_only` row (finding 8) |
| Restore after stop, timeout, unlock, SIGTERM; mock sink asserts each | §5, RNG-S1/S13/S14 | Partly: S14 is untestable as written (finding 2), crash recovery is unsafe as written (findings 5, 6), shutdown during Starting is a hole (finding 7) |
| Never longer than `duration_s` when the phone disconnects | §3.5, §8.3, RNG-S2 | Mapped, but no time seam exists to test it (finding 3) |
| Absolute tool paths, cleared environment, invariant forbids a bare name | §9.1, RNG-S5 | Covered (finding 10 for the unverified pw-cat/env claim) |
| No new dependency on `pam_soos.so` or the daemon | §1, RNG-S7 | Covered |
| Web Ring button + slider, tour step (Android in PR 2) | §10, RNG-F5, §16 | Covered for the web; Android is deferred, so PR 1 must not close #678 (finding 11) |
| `Docs/REMOTE_COMPANION.md` limits section | RNG-F6 | Covered |
| Owner Q1 installer writes `ring = true` only when passkeys are configured | §8.6 / §17 only as a question | **Not specified**: no file, script change or test for `scripts/install_remote.sh` / `setup.sh` (finding 12) |
| Owner Q2 PulseAudio adapter in PR 1 | §9.3, RNG-F2 | Covered |
| Owner Q3 re-assert every 1 s | T7, RNG-F8 | Covered |
| Owner Q6 Funnel activity push in PR 1 | §11 says "not added", §14 and §16 exclude it | **Not specified** (finding 1) |
| Output amendment (internal speaker, enum only) | §3.7, RNG-F9/F10/F3 | Covered |

## 2. Facts Verified Against Code

| Fact cited by the spec | Code location | Actual value | Match |
|---|---|---|---|
| Unlock gate order, shared 5 failures / 300 s limiter | `crates/remote/src/lib.rs:267,269`; `server.rs:1335` (`unlock_key`) | `MAX_AUTH_FAILURES = 5`, `AUTH_FAILURE_WINDOW_MS = 300_000`, per tailnet caller or per Funnel web session | Yes |
| Camera is the precedent (own purpose, options route, `check(now)`, `camera_stop` without passkey) | `server.rs:2693,2724,2854`; `camera_slot.rs:213` | Same shape. Camera's slot takes `now: Instant` as a parameter | Yes |
| `ChallengePurpose` pools are separate per `(class, purpose)` | `challenge.rs:33-45,122,160-195,226-300` | `in_pool` keys on class and purpose. A `Ring` arm is needed in `pool_of` (5 combinations) and in the capacity doc formula | Yes. The doc formula at `challenge.rs:130-133` also needs updating |
| `CAMERA_SESSION_CHECK_MS` 5000, `RUNTIME_SHUTDOWN_TIMEOUT_MS` 1000 | `lib.rs:603,713` | 5000 / 1000 | Yes |
| `run()` awaits `serve`, then the runtime is dropped with `shutdown_timeout` | `main.rs:556,640`, `server.rs:1104-1124` | Yes. `serve` itself already awaits a bounded offline stop marker after the watchers end (`server.rs:1116-1124`, only when `result` is `Ok`) | Yes. The spec ignores this in-`serve` precedent (finding 2) |
| `JOURNALCTL_PATH` is a single absolute path, `env_clear`, `current_dir("/")` | `journal.rs:38,911-926` | True, but it is `tokio::process::Command` with `kill_on_drop`. The ring uses blocking `std` | Yes. The spec's "same pattern" is only partly true |
| Funnel without `allow_funnel` is refused before routing | `server.rs:1474` (`classify_request(.., allow_funnel)`) | The request never reaches a route handler | **No**: `ring_tailnet_only` is unreachable (finding 8) |
| Kill switch is a `symlink_metadata` check, unreadable means engaged | `server.rs:575-587` | Yes | Yes |
| Activity push payload | `push.rs:1052-1160`; `assets/sw.js:49` | `ActivityNotice { passkeys_added, passkeys_removed, funnel_unlocks }`, `PayloadActivity`, `activity_sentences`, `merge`, `is_empty`. Nothing for a ring | **No** (finding 1) |
| Unit sandbox (MDWE, `AF_UNIX`, seccomp, no `Protect*`) | `packaging/soos-remote.service` | Matches. `LimitCORE=0` and `MemorySwapMax=0` also apply to the children | Yes |
| `nix` and `getuid` are available in `soos-remote` only | `main.rs:157`, `config.rs:1099` | The ring crate is specified as no-`nix` | The spec never says how the ring crate learns the uid (finding 6) |
| Existing exact-name bans on `ring` | `remote_passkey_contract.rs:60`, `remote_push_contract.rs:205,362` | Exact crate-name match, so `soos-ring` does not trip them | Yes. A directory `crates/ring` does invite substring greps (finding 12) |
| Last walkthrough is 278, matrix prefix `RNG` unused | `AI/walkthroughs/`, `AI/VERIFICATION_MATRIX.md` | 278, no `RNG` row | Yes |
| `MAX_AUTH_BODY_BYTES`, `read_request_body`, `decode_assertion`, `persist_counter` reused | `server.rs` camera and unlock paths | Present | Yes |

## 3. Pillar Analysis

### Pillar 1 — Architecture and threat model
- Scenario: a thief with the owner's phone cookie rings the PC. A fresh UV passkey assertion of its own `Ring` purpose is required on both paths, so the claim holds.
- Scenario: a SIGKILL during a ring leaves the sink at 100 %. The restore file is the only cover, and its design has holes. Result: FINDING (5, 6).
- PAM and daemon are untouched and RNG-S7 pins it. PASS.

### Pillar 2 — PAM deadline and concurrency
- Not touched. PASS.
- Inside soos-remote, the ring child processes run on a std thread, not on the current-thread Tokio runtime. A blocking GET probe could stall behind the supervisor (finding 9).

### Pillar 3 — Panic safety and fail-closed
- Scenario: `list_sinks` fails, so the choice falls back to the default sink. Correct fail-safe.
- Scenario: `SIGTERM` arrives during `Starting`. The spec guarantees a restore only within 2500 ms, but setup can take 3000 ms (finding 7). FINDING.
- The `catch_unwind` plus `RestoreGuard` design is sound.

### Pillar 4 — Dependencies
- Four light dependencies, all already in `Cargo.lock`, no Tokio, no network. PASS.

### Pillar 5 — Data confidentiality
- Scenario: a hostile Bluetooth device name. The `SinkId` charset, the no-leading-dash rule and the drop-from-candidates rule are well specified. PASS.
- Scenario: the restore file under `$XDG_RUNTIME_DIR` with a stale temp. Result: FINDING (6).

### Pillar 6 — Test integrity
- No existing test is weakened. The allow-list edits (`remote_companion_contract` lines ~684-697, the camera and battery contracts) are listed and justified by ADR. PASS.
- Several named tests cannot be written without an unspecified seam (findings 2, 3, 4, 8).

## 4. Findings

1. **[MAJOR] Q6, the Funnel activity push, is not specified although the owner put it in PR 1.**
   Evidence: spec §11 (line 509) says "push 'activity' notice is not added". §14 lists no `push.rs` or `sw.js` edit, and §16 item 3 calls it a "follow-up". §12/§13/§15 have no RNG row for it. The code shows what a Funnel unlock push needs: `ActivityNotice` has three counters (`push.rs:1052-1059`) and `merge`/`is_empty` (`1064,1077`). `PayloadActivity` carries `funnel_unlocks` (`1088-1095,1145`). `activity_sentences` has fixed English sentences (`1099-1103`). The notice is raised at `server.rs:2452`. `assets/sw.js:49` consumes the payload, and the Android app (PR 2) will consume it as well.
   Required change: add a section that fixes the following:
   - the new `ActivityNotice` field (for example `funnel_rings`) with saturating `merge` and `is_empty`;
   - the wire field name and `PAYLOAD_VERSION` impact, and whether the Android parser and `sw.js` need a change;
   - the exact English sentences for 1 and n rings, and the `Generic` previews behaviour;
   - that only a Funnel start that reached `RingStarted` pushes (not refusals, not tailnet), and at which handler step;
   - the files to modify (`push.rs`, `server.rs`, `ring.rs`, push tests, the push contract invariants);
   - the test names, with matrix rows.
   Also remove the contradictions in §11 and §16 and in the ADR draft.

2. **[MAJOR] The SIGTERM restore is placed where the named test cannot observe it.**
   Evidence: §8.4 puts the restore in `main.rs::run()` after `serve` returns. RNG-S14 (line 542) is `test_rng_shutdown_restores_before_serve_returns` and "drives `serve` with a shutdown future". A `serve`-level test never reaches `run()`, and `test_rng_s14_main_awaits_ring_shutdown_before_runtime_drop` is only a source-order grep. The existing precedent (`server.rs:1116-1124`) does the bounded shutdown work inside `serve`, but only when `result` is `Ok`, so a server error exits without the restore.
   Required change: do the bounded `ring.shutdown(...)` inside `serve`, after the watchers end and on both `Ok` and `Err` results, like the offline stop marker. Then the integration test is meaningful. Add the `Err` path to RNG-S14. If it stays in `run()`, name a seam that lets a test call it.

3. **[MAJOR] No time seam, so RNG-S2, the cooldown and the hourly-cap tests cannot be written.**
   Evidence: §3.5 uses `Instant` and `recv_timeout`, and `RingSupervisor::spawn` has no clock parameter. R7 and RNG-S2 say "injected `Clock` trait, or real 5 s". `MIN_DURATION_S` is 5, so any timeout test costs at least 5 s of wall time. A fake clock cannot drive `recv_timeout`. The cooldown test needs a 10 s wait between 12 starts for `test_rng_hourly_cap_13th_start_429` (about 2 min), and the 3600 s window is never testable in real time. §7 describes `RingGate` as "same style as `unlock_gate`", which has no `now` parameter (`server.rs:441,2418`), whereas camera's `check(now: Instant)` does. The watcher polls every 1000 ms.
   Required change: pick and specify one design:
   - a `Clock` trait with `now()` and `wait(timeout)` on a command channel that the test advances, with a `spawn_with_clock` constructor; and
   - `RingGate::check(now)` / `record_start(now)` taking an explicit `Instant`, with `tokio::time::pause` or an injectable interval for the watcher.
   State which test uses which, and whether `RingRequest::new` has a test-only way to build a sub-5 s request. Delete the "or real 5 s" alternative.

4. **[MAJOR] How the gate learns that a ring ended is unspecified, and a start-failure variant is missing.**
   Evidence: §7 anchors the cooldown on the end "of any reason" (`last_end`), and a timeout end happens inside the supervisor thread. `RingControl` exposes only `phase()`. `RingObserver` is the only push channel, it is already consumed by `NoopObserver` in PR 1 and by `RingStateFile` in PR 2, and `RingSupervisor::spawn` takes a single `Box<dyn RingObserver>`. Item 4 of §7 says a failure after the override (T3) records the anchor, but `RingError` has no "start failed after override" variant (§3.3), so the handler cannot tell it from `NoAudioTool`.
   Required change: specify who updates `last_end` (for example `RingControl::last_end() -> Option<Instant>`, or a composed observer chain with a defined ordering) and add the T3 outcome to `RingError` or to the start result, with its HTTP mapping. Add a test that a timeout end starts the cooldown and that a T3 failure counts.

5. **[MAJOR] Crash recovery can write to the wrong PipeWire node.**
   Evidence: §8.5 restores "sink id" from the file. §9.2 uses `wpctl set-volume <id>`, a numeric node id. PipeWire node ids are reassigned when the server or the device restarts, which happens without a logout, so `/run/user/<uid>` and the restore file survive. `SinkHandle::PipeWire` holds `node_id` and `node_name` (§3.4), and the spec does not say which one is persisted or how it is re-resolved. A stale id can set the volume and mute of an unrelated node (a source, or a stream). `wpctl` has no by-name addressing, so recovery needs `pw-dump`, which the backend selection (§9.1) treats as optional.
   Required change: persist the `node.name` (and the backend), re-resolve the id through the enumeration, verify `media.class == Audio/Sink` and the same name before any write, and discard the file with a `warn!` if the sink is not found. Decide what happens when `pw-dump` is missing. Add tests for a changed id, a missing sink and a node that is no longer a sink.

6. **[MAJOR] The restore file design can permanently disable the feature and its ownership check is not implementable as written.**
   Evidence: §8.5 writes a temp name with `create_new(true)` then `rename`, and §5 T1 persists before the first mutation. No temp name is given. If it is fixed and a crash leaves it behind, every later `create_new` fails with `AlreadyExists` and every start then fails (T1 can never persist). If it is random, §8.5 does not say who cleans up orphans. "owned by the current uid" cannot be checked in a crate that has no `nix` (§1) and a `RestoreFile::in_dir(runtime_dir)` that takes no uid (§8.1). The reader uses `symlink_metadata` then `open`, a check-then-open window (the directory is 0700 and owned by the user, so this is acceptable only if it is stated). The `unix_s` age is wall-clock based.
   Required change: define the temp name (a unique name per attempt, such as pid plus a counter, with orphans of that prefix removed at startup under the same checks), pass the uid into `RestoreFile` (or compare to the runtime directory owner via `MetadataExt::uid`), state that the open uses the metadata of the opened handle, and define the behaviour on a wall-clock jump. Add a test for a stale temp file left by a crash.

7. **[MINOR] SIGTERM during `Starting` can leave the sink loud.**
   Evidence: `START_DEADLINE_MS` is 3000 and `RING_RESTORE_DEADLINE_MS` / `STOP_DEADLINE_MS` is 2500 (§4). The state table (§5) defines no transition for `Shutdown`, `Stop` or an unlock event received while the thread is in `Starting`, and T11 only covers `Start`. Setup is processed sequentially on the supervisor thread, so a queued `Shutdown` waits for it.
   Required change: make setup abort-aware (check a shared shutdown flag between steps) or set the shutdown deadline above start plus stop. Add the `Starting` x `{Stop, Shutdown}` rows to the table and a test.

8. **[MINOR] Two route rows are not testable as specified, and the watcher is silent on a vanished session.**
   Evidence: `403 ring_tailnet_only` for "Funnel class and `!allow_funnel`" (§6.1 step 2) cannot occur, because `classify_request(.., allow_funnel)` already refuses such a request (`server.rs:1474`), unlike `camera_view_funnel` which is a separate flag. In §8.2, `select_session` returning `None` (logout, session ended) while ringing is neither "unlocked" nor an error.
   Required change: delete or re-describe the `ring_tailnet_only` row (and the matching test), and state what the watcher does when the owner session disappears (stop with a named reason, or keep ringing to the deadline).

9. **[MINOR] The GET output probe is unbounded in where it runs.**
   Evidence: `current_output` (§3.5) belongs to a trait whose sink is owned by the supervisor thread. It is called from the GET handler on the current-thread runtime and would block behind a 3 s start. §6.3 says it is cached for `OUTPUT_PROBE_CACHE_MS`, but not which thread spawns `pw-dump`.
   Required change: state that the probe goes through `spawn_blocking` with `TOOL_DEADLINE_MS`, answers `null` while `Starting` or `Stopping` instead of waiting, and is rate-bounded per PC rather than per caller.

10. **[MINOR] Two sandbox claims are only partly verified.**
    Evidence: §2 item 6 shows `wpctl` works with `env -i XDG_RUNTIME_DIR`. The `pw-cat` playback line does not say it ran with a cleared environment, nor with `--target <node.name>` (R9 admits the target path is unverified). The stdio of `pw-cat`, `pacat` and the `set-*` commands is not specified (a piped but unread stdout can block the child).
    Required change: re-run the `pw-cat` check with `env -i`, state the stdio for each tool class (null for everything except the bounded-read query tools), and have the physical evidence for R9 listed in the PR body as a merge condition.

11. **[MINOR] The ADR draft and PR boundary disagree with the spec.**
    Evidence: the ADR text says "matrix RNG1–RNG11" while §15 defines RNG12. It omits the push and the installer behaviour. §0 row S and the acceptance line "Android app gets a Ring button" mean PR 1 does not satisfy #678 on its own.
    Required change: fix the range, add the push and installer text, and state that PR 1 uses "Refs #678" and only PR 2 closes it.

12. **[MINOR] The installer decision (owner Q1) has no design.**
    Evidence: §14 says `scripts/**` is "not modified (except the OWNER question on the installer)", and the owner answered yes. No script, condition ("only when passkeys are configured") or test is named. `Docs/REMOTE_COMPANION.md` section 5 and the config tests are also affected. A related hygiene point: the directory `crates/ring` next to the cryptography crate `ring` invites substring-based scans (the existing ones use exact names), and `challenge.rs:130-133` documents a pool-capacity formula that the new purpose changes.
    Required change: name the script(s), the rule, the output sentence and the invariant or script test, and list the doc comment update in `challenge.rs`.

## 5. Verdict

The design is sound in its core: the passkey-purpose gate, the CSRF split, the supervisor owning the deadline, the output selection and the sandbox verification match the real code. A tester cannot yet write the full PR 1 contract without guessing, because of findings 1 to 6: the push is unspecified, the SIGTERM test is not reachable, there is no clock seam, the end-of-ring signal is missing, and crash recovery is unsafe or unbuildable as written.

VALIDATION_VERDICT: REVISION_REQUIRED
