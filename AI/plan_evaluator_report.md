# Plan Evaluation Report (revision 2 of the spec)
- **Date**: 2026-12-03
- **Issue**: GitHub #678 — feat(remote): ring the PC from the phone at a forced volume ("find my PC")
- **Spec evaluated**: `AI/architect_spec_remote_ring.md` at commit 9b551bf (revision 2, section 19), with the owner decisions and the output amendment in the issue comments
- **Previous evaluation**: 12 findings at commit 68675a5 (REVISION_REQUIRED)
- **Branch**: `feat/remote-ring`

## 1. Resolution of the 12 previous findings (checked against the code, not against section 19)

| # | Previous finding | Resolution verified | Status |
|---|---|---|---|
| 1 | Funnel activity push unspecified | Section 8.7 specifies field, wire name, sentences, trigger (Funnel start that reached `RingStarted`), files and tests. Code facts match: `push.rs:1052-1160`, `server.rs:2452`, `sw.js:49` reads only `kind`. **But** it says existing call sites "compile unchanged" and lists no migration of existing tests; that is false (new finding A) | Resolved in design, new finding A |
| 2 | SIGTERM test unreachable | `finish_ring` inside `serve`, unguarded by `result`, after the watchers end. Matches `server.rs:1104-1124` (the offline marker is the guarded precedent). Tests for Ok, Err and Starting are named | Resolved |
| 3 | No clock seam | `Clock`/`SystemClock`/`ManualClock`, `spawn_with_clock`, `RingGate::check(now, since_last_end)`, injectable watcher interval, tokio paused time. Workable. Small API gaps in minor finding F | Resolved |
| 4 | Gate cannot see the end; T3 outcome missing | `RingControl::since_last_end()`, `RingError::StartFailed` / `Aborted`. Rules for which ends anchor the cooldown contradict each other (new finding B) | Partly resolved, new finding B |
| 5 | Wrong node after PipeWire id change | Record keyed by `sink_name`; `resolve` re-enumerates and verifies `Audio/Sink`; `wpctl inspect` name check before every write; discard when no enumerator and default differs | Resolved |
| 6 | Restore file hardening | Unique temp name `<pid>.<n>.tmp` plus bounded orphan cleanup, `in_dir(dir, expected_uid)`, fstat on the opened handle, time window `[now-3600, now+60]`. No `nix` needed | Resolved |
| 7 | SIGTERM during `Starting` | Shared abort flag, T14-T16, deadline 4000 = 1500 + 2500. The flag lifecycle is not defined (new finding B) | Partly resolved, new finding B |
| 8 | `ring_tailnet_only` unreachable; vanished session | Verified: `server.rs:1474-1480` refuses a Funnel request without `allow_funnel` with `403 forbidden` before routing. `SessionGone` added | Resolved |
| 9 | GET probe blocking | `current_output` returns `Ok(None)` while Starting/Stopping, cached when Idle, bounded by `OUTPUT_PROBE_DEADLINE_MS` | Resolved |
| 10 | Sandbox claims, stdio | Re-verification recorded (`env -i` for `pw-cat`/`pw-dump`; `--target <unknown>` exits 0, so the target is re-validated by enumeration). Stdio table per tool class. R1 and R9 evidence are stated as PR 1 merge conditions (section 13, line 671, and R1/R9) | Resolved |
| 11 | ADR range, PR boundary | ADR says RNG1-RNG15 and includes push and installer; PR 1 says `Refs #678` | Resolved |
| 12 | Installer, naming, challenge doc | Installer rule specified and verified against `scripts/setup.sh` (`COMPANION_KEYS` line 110, `ASKED_KEYS` line 127, `resolve_features` line 597). Naming justified. The challenge formula is wrong (finding D) and the installer's effect on existing tests is unlisted (finding A) | Partly resolved |

## 2. Facts re-verified in this pass

| Fact | Code location | Actual | Match |
|---|---|---|---|
| Funnel without `allow_funnel` is refused before routing | `server.rs:1474-1480` | `403 forbidden` | Yes |
| `serve` shutdown tail | `server.rs:1104-1135` | `closing`, `abort_all`, guarded offline marker, connection abort | Yes |
| `sw.js` reads only `kind` | `sw.js:44-52` | tags only; counts never read | Yes (its header comment, lines 10-11, says "counts of passkey changes and Internet unlocks only" and needs updating) |
| Activity payload keys are pinned by an existing test | `crates/remote/tests/activity_push_tests.rs:76-86` | asserts the exact key set `[funnel_unlocks, kind, passkeys_added, passkeys_removed, v]` | **Breaks** with `funnel_rings` |
| `ActivityNotice` is built without `..Default` in tests | `activity_push_tests.rs:33-40` | struct literal with three fields | **Does not compile** with a fourth field |
| Setup render fixture is byte-equal to setup output | `tests/fixtures/setup/remote.toml`, `crates/remote/tests/setup_render_tests.rs:6`, `setup_user_phase_contract.rs:42` | seven boolean keys | **Changes** (an `ring = true` line) |
| `managed(.., [bool; 7], ..)` and `BOOL_KEYS: [&str; 7]` | `setup_deps_contract.rs:53,1261` (21 call sites), `setup_user_phase_contract.rs:42` | seven | Change needed in two files, not one |
| Pool formula `4 ×` / `2 ×` | `challenge.rs:130-133`, `pool_of` at `160-195` | 4 authenticated pools (T-Register, T-Unlock, T-Camera, F-Camera), 2 tailnet pools | The new `5 ×` / `3 ×` is wrong (finding D) |
| No test sums the pools | grep of `crates/remote/tests`, `tests/invariants` | `auth_store_tests.rs:278-313` iterates a list of three pools; no sum | Yes |

## 3. Findings

A. **[MAJOR] The spec misstates how existing tests are affected and lists no contract migration.**
   Evidence: section 8.7 says existing call sites "compile unchanged" because they use `..ActivityNotice::default()`, but `crates/remote/tests/activity_push_tests.rs:33-40` builds `ActivityNotice` with all three fields and no default, and `:76-86` asserts the exact key set of the `soos` object. Both fail when `funnel_rings` is added (compile error, then assertion). Section 8.8 names only `setup_deps_contract.rs`, but the always-on `ring` key also changes `tests/fixtures/setup/remote.toml` (byte-equal, asserted by `setup_render_tests.rs:6,24` and `setup_user_phase_contract.rs`), `BOOL_KEYS` in `setup_user_phase_contract.rs:42`, the 21 `managed(.., [bool; 7])` sites in `setup_deps_contract.rs`, and possibly `readme_contract.rs:679-690` (`COMPANION_EXPOSURE_KEYS`, the security text on default-on keys). The project rule (AGENTS.md test integrity; tester-agent "Contract Migration") requires every existing test to be listed with the acceptance line that justifies the change.
   Required change: add a "Contract migration" subsection listing each existing test, fixture and constant to change, with the owner decision (Q1, Q6) that justifies it, and correct the sentence in 8.7. State whether the README security section needs a `ring` sentence.

B. **[MAJOR] The abort flag has no lifecycle, and the cooldown anchor rule contradicts itself.**
   Evidence, flag: `RingControl::stop` "sets the shared abort flag at once" (§3.5, line 209) for any reason, including `Stop` while `Ringing` or `Idle`, and `shutdown` sets it too. Nothing says when it is cleared. A late "Stop" press in `Idle` (route returns `not_ringing`) or a completed ring leaves the flag set, and the next `start` aborts at its first check point and returns `Aborted`. A tester cannot write "start after stop works" or "start after timeout works" without guessing the rule. `Drop` and `shutdown` need the opposite (never cleared).
   Evidence, anchor: §3.5 `since_last_end` says an end is recorded only when the `Stopping` followed a `force_level` attempt; §3.3 and §7 item 4 say `Aborted` "also anchors the cooldown", but an abort before `force_level` (steps `default_sink` to persist, T14) has no mutation and so, by §3.5, no anchor. `test_rng_aborted_maps_to_409` and the cooldown-after-abort test cannot be written both ways.
   Required change: define that the flag is raised only when the phase is `Starting` (or by `shutdown`/`Drop`, which latch it), cleared when a `Start` command is dequeued, and ignored in other phases; add a test "stop while idle does not abort the next start". Pick one anchor rule for `Aborted` (record an end for every start that was accepted, mutation or not, or none) and align §3.3, §3.5, §7 item 4 and RNG-F11.

C. **[MINOR] The "unlock event during `Starting`" branch of T14 cannot occur.**
   Evidence: the unlock watcher is spawned at step 13 of §6.1, after `RingControl::start` returned, so no unlock observation exists while `Starting`. The stale `locked_at_start` from step 7 already makes the first poll stop a ring started just before an unlock. T14, the `Aborted` comment (§3.3 line 143) and RNG-F11 ("Stop/Shutdown/unlock") promise a test that has no trigger.
   Required change: drop "unlock" from T14 and RNG-F11, and add the test "unlock between step 7 and the first poll stops the ring at the first poll".

D. **[MINOR] The challenge-pool formula is wrong by the spec's own pool assignment.**
   Evidence: §14 says `(Funnel, Ring)` is an authenticated pool like `(Funnel, CameraView)`. Existing authenticated pools are T-Register, T-Unlock, T-Camera, F-Camera (the "4 ×"); `Ring` adds T-Ring and F-Ring, so the term is `6 ×`, not `5 ×`; the tailnet term is `3 ×`. Also, a shared authenticated Funnel pool of 4 entries means one session can exhaust the ring challenges of the others, whereas Funnel unlock (which owner decision 2 says ring equals) has a per-session pool. No test sums the pools, so nothing breaks, but `test_rng_ring_pools_are_separate` "pins the new terms" and cannot be written from a wrong number.
   Required change: state the pool of `(Funnel, Ring)` (per-session like unlock is the closer match) and derive the formula from it; extend the pool list of `auth_store_tests.rs:292` with the ring pools by addition only.

E. **[MINOR] The always-on default of `ring` silently enables a siren on re-run of setup for existing installs.**
   Evidence: `resolve_features` (`setup.sh:597-640`) turns any absent non-asked key on. Owner Q1 asked for it ("writes `ring = true` only when passkeys are configured, and says so"), and §8.8 says the summary prints a sentence. The summary line applies on every run; no text says that an upgrade of an existing `remote.toml` that lacks `ring` adds it.
   Required change: add one sentence and one test (`test_rng_installer_upgrade_adds_ring_and_says_so`) so the behaviour is deliberate, not accidental.

F. **[MINOR] Stale or contradictory text and API gaps remain.**
   - §6 route table (line 353) still says `GET /api/ring` returns "the current output kind and name"; §6.3 and the owner amendment say enum only.
   - §8.6 still carries "**[OWNER]** whether `scripts/install_remote.sh` / `setup.sh` writes `ring = true`"; §17 Q6 still says "not in this spec".
   - §14 lists `sw.js` under Modify and also under Not modified; the `sw.js` header comment (lines 10-11) and `remote_passkey_visibility_contract.rs:143-146` text should be listed if the comment is edited.
   - `ManualClock` is shown as a unit struct with no constructor or `advance` signature, and `Command` is used in the public `Clock` trait without a definition. A tester needs `ManualClock::new()`, `advance(Duration)` and whether `Command` is public.
   - T4 lists the end triggers but omits `SessionGone` and `PlaybackFailed` handling in the same row.
   Required change: fix each line.

## 4. Pillar summary
- Architecture and threat model: the passkey-purpose gate, separate challenge purposes, Funnel session rules, push on Funnel start and stop-on-unlock behave as specified; no new attack surface found beyond finding D (shared Funnel pool).
- PAM, daemon: untouched, pinned by RNG-S7.
- Panic safety and fail-closed: `catch_unwind` plus `RestoreGuard`, three restore nets, `finish_ring` on `Err`; the only hole is finding B (a stale abort flag fails closed, but wrongly refuses a legitimate start).
- Dependencies: unchanged (four light crates already in the lock file).
- Confidentiality: restore record carries sink name and level only; no device name leaves the process.
- Test integrity: the revision adds tests and does not weaken any, but it leaves the migration of existing tests unlisted (finding A).

## 5. Verdict

All 12 earlier findings are resolved in substance, and R1/R9 physical evidence is now an explicit PR 1 merge condition. Two defects remain that stop a tester from writing the contract without guessing: finding A (existing tests that will break are unlisted and one claim about them is false) and finding B (abort-flag lifecycle and the `Aborted` cooldown rule). Both are short edits. C to F are non-blocking notes.

VALIDATION_VERDICT: REVISION_REQUIRED
