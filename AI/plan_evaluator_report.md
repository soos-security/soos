# Plan Evaluation Report
- **Date**: 2026-12-02 (re-evaluation after revision 2)
- **Issue**: Security review 2026-11-10, batch 13: journal follower filtering and completeness of failed-password alerts (GitHub #490; findings #588 RALR-02, #564 PLOC-01, #587 RALR-01, #589 RALR-03, #590 RALR-04; no `AI/BACKLOG.md` id)
- **Branch**: `fix/remote-journal-alerts`
- **Base commit**: `ee96b13`
- **Spec evaluated**: `AI/architect_spec_remote_journal_alerts.md` (revised for findings F-1 to F-7 of the first evaluation)

## 1. Coverage Matrix

| Acceptance line / verifier caveat | Spec element | Status |
|---|---|---|
| #490: UID match in the journal query | §2.1 `scoped_follow_args` | Covered |
| #490: classify setuid `su`/`sudo` by executable before the UID gate | §3 (su only; the exclusion of sudo is justified) | Covered |
| #490: replay attempts made while the companion was down | §6, documentation only (both #587 verifiers) | Covered as an accepted residual |
| #490: bound clock steps | §4.1–4.4 | Covered |
| #490: canonicalise `lock_screen_programs` | §5 | Covered |
| #588 verifier (a) UID match terms, client gate kept | §2.1 | Covered |
| #588 verifier (c) liveness from reader lag, not wall-clock age | §2.3 `is_pushable` | Covered (previous F-1) |
| #588 verifier (d) "reader lagging" state | §2.2 with hysteresis | Covered (previous F-3) |
| #588 verifier (b) do not count dropped lines | not taken; made unnecessary by (c), because the lag delays a push but no longer suppresses it | Acceptable |
| #564 verifier: Owner/Root only, forgery in the ADR, pinned sudo loop untouched | §3 | Covered |
| #564 verifier (audit): separate bucket | §3, rejected with reasons; the up-to-one-hour delay consequence is stated | Covered (previous F-4) |
| #587 verifier: Docs §2c/§2d/§4 step 2 and the setup hint | §6 | Covered |
| #589 verifier: future marker, clamp at acknowledgement, flush bound, no wall-clock start comparison | §4 | Covered; proof reworded (previous F-6) |
| #590 verifier: canonical set, honest coverage, restart needed to follow a re-pointed symlink | §5 | Covered; tempdir note (previous F-5) |
| Uid sources | §2.1 note | Covered (previous F-7) |
| Test boundaries | RJA4/5/6 extended, RJA12 added | Covered (previous F-2) |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `follow_args` pinned exactly | `journal.rs:118-137`; `journal_tests.rs:102-160` | unchanged by an appending function | Yes |
| `JournalctlSource` unit struct | `journal_process_tests.rs:189` | yes | Yes |
| Follower uid equals `TrustContext::owner_uid` | `main.rs:157` → `server.rs:1015-1020` | same `getuid` value | Yes |
| "Any other UID" loop uses sudo only | `journal_tests.rs:844-854` | `SUDO_EXE` | Yes |
| `is_live` pinned, pure | `alerts.rs:800-803`; `push_tests.rs:304-315` | kept unchanged; `is_pushable` is a new function | Yes |
| `set_state` has the `RuntimeState` (and so the book) in hand | `alerts.rs:952` `fn set_state(&self, inner: &mut RuntimeState, …)`; returns early when unchanged | `mark_caught_up` can run on the transition | Yes |
| The transition to `Active` precedes classify/record of the same line | `alerts.rs:1219-1226` | yes | Yes (the catching-up line is already pushable) |
| The push scheduler has no age check of its own | `grep PUSH_MAX_ATTEMPT_AGE_MS src/` → only `is_live` | yes | Yes: `is_pushable` is the only gate |
| A push payload carries the journal times | `push.rs:595-614, 701-703` `first_unix_ms`/`last_unix_ms` from `at_us` | yes | A late push shows its real time (the verifier's "mark it delayed" is met by the timestamps) |
| `JOURNAL_IDLE_TICK_MS` / `PUSH_MAX_ATTEMPT_AGE_MS` | `lib.rs:424`, `lib.rs:463` | 2000 / 300 000 | Yes (30 000 and 60 000 fit between them) |
| No invariant pins the "300 s" wording | `grep "300 s\|recorded live" tests/invariants/src` | no hit | The ADR amendment is free |
| `starting` page text not pinned | `assets/app.js:820`; `tests/invariants/src/remote_alerts_contract.rs:340-356` | not in the needle list | Yes |

## 3. Pillar Analysis

### Pillar 1: Architecture & threat model
- **Scenario A: the 24 h replay pushed by `is_pushable`.** The first follower replays with `Since(now − 24 h)`. Every replayed entry has `at_us < started_us = live_floor_us` (no backward step), so `at_us >= floor` fails and the entry is never pushable. This holds whether `caught_up` is true or false.
  - The dangerous case is an idle tick firing in the middle of the replay: a slow `journalctl` scan of a large journal pauses for more than 2 s. That tick sets `caught_up` early. The floor still excludes the remaining replay lines, so they are recorded but not pushed.
  - A pending replay check that the correlator resolves later keeps its own pre-start `at_us`, which the floor also excludes. PASS.
- **Scenario B: the owner's pre-start login typos.** Typos at the greeter or tty happen before the user manager starts the service, so `at_us < started_us`, and the floor excludes them. This satisfies the #587 verifier caveat ("must exclude the owner's own failed logins from the login that started the service"). PASS.
- **Scenario C: follower restarts after catch-up** (`caught_up` is never reset).
  - With `AfterCursor`, the new run reads only entries newer than the last one read. When the previous run caught up, those are post-start entries, so pushing them late is correct (an outage gap).
  - With the `Since(last seen)` fallback, `skip_through_us` drops everything already seen. PASS.
- **Scenario D: a backward clock step lowers the floor while `caught_up` is set.** Only entries at or after `Z − 300 s` become pushable, whatever their age. Older replay entries have already been read and are never re-read in this run, and a restart resumes after the cursor or skips through the last seen time. PASS.
- **Scenario E: an attacker forges a flood through the `_EXE=su` group.** Real attempts read late are now still pushed, with their true journal time. Forged lines spend the push budget, which delays genuine pushes by up to about an hour; §3 states this. The view shows `starting` while lagging. PASS.

### Pillar 2: PAM deadline & concurrency
- `crates/pam` is untouched. The new code is one clock read and one bool per line under the existing mutex, with no await under the lock. PASS.

### Pillar 3: Panic safety & fail-closed
- **Hysteresis.** Leaving lag requires `lag ≤ 30 s` and an entry at or after the run start (or an idle tick). Entering lag requires `lag > 60 s`. A reader hovering around 60 s toggles at most once per excursion. RJA4 pins this with alternating entries 59.9 s and 60.1 s old.
- **Fail direction.** Every change errs towards more alerts or pushes, or towards an honest `starting`.
- **Hysteresis and existing tests.** Every existing `Starting → Active` transition triggered by a line uses an entry about 0 s old (test 28, block 1, the restart/cursor test, push and android setups), or happens through an idle tick. PASS.

### Pillar 4: Dependencies
- No new crate. `forbid(unsafe_code)` is unchanged. PASS.

### Pillar 5: Data confidentiality
- Nothing new is logged. Canonical paths stay in memory. Late pushes carry only the existing payload fields. PASS.

### Pillar 6: Test integrity
- **Existing push tests that expect an old attempt after `active` not to be pushed.** The only one is `push_server_tests` test 28 (`test_rwp_live_attempt_sends_one_coalesced_notification`, lines 1079-1086). After `setup` has reached `active`, it pushes `lock_screen_failure(start_us − 1 h)` and `sudo_failure(start_us − 61 min)`. Here `start_us` is "now" after `setup`, which is later than the book's `started_us`, so both lines are earlier than the floor and `is_pushable` stays false. `t.count() == 0` therefore still holds, and the later count of 2 calls (one per subscription for the three live failures) is unchanged.
- **Other push tests.** `android_push_tests.rs:488`, `offline_server_tests.rs:1000` and `push_server_tests::sudo_burst` (line 414) push only fresh entries. `push_tests` checks only the pure `is_live` rule (kept). No test asserts that an attempt after the start that is more than 300 s late is *not* pushed.
- **Alerts server tests.** None has a live sink that observes pushes. The lag and hysteresis analysis of the first evaluation still holds: old entries arrive while the view is `starting`, or the test waits through an idle tick.
- **Test power.** RJA12 fails against "push whenever caught up, ignoring the floor" (a replayed pre-start line read after `active` must not be pushed). It also fails against "reset `caught_up` when lagging" (a late line while lagging must be pushed). RJA6's `is_pushable` truth table covers `caught_up = false` together with an old attempt. RJA4 and RJA5 pin the `>` boundaries. PASS.

## 4. Findings

- **[MINOR] N-1: documentation drift in §2d and the alerts ADR wording.** `Docs/REMOTE_COMPANION.md` §2d says "Only attempts recorded live (not the 24 h replay at start)". The spec's §9 names only the ADR amendment and §2c. Also update §2d so that it says a push can arrive late, with its real time, once the view has caught up, and that the 300 s bound applies only before the first catch-up. The traceability agent can do this; no plan change is needed.
- **[MINOR] N-2: RJA12 should name the "idle tick during replay" case.** A scripted replay pauses for more than `JOURNAL_IDLE_TICK_MS`, so the view becomes `active` and `caught_up` is set. More pre-start lines then arrive. They must be recorded but not pushed. This pins the floor as the only replay guard after an early catch-up. This is a test-contract addition, not a plan change.
- **[OBSERVATION, pre-existing, out of scope]** After a backward clock step, a follower restart that falls back to `Since(last seen)` sets `skip_through_us` to the pre-step maximum. Post-step entries at or below it would be skipped (`alerts.rs:1201-1205`). This only happens when the cursor is refused right after a step. It predates this batch. Note it in the ADR as a residual or file a follow-up; it does not block this plan.

Previous findings F-1 (MAJOR) and F-2 to F-7 (MINOR) are all resolved by revision 2.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
