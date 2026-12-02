# Walkthrough 267 — Journal Follower Scope and Completeness of Failed-Password Alerts

- **Date**: 2026-12-02 (base `ee96b13`)
- **Issue**: GitHub #490 (security review 2026-11-10, batch 13; tracking #477), findings #588
  `RALR-02`, #564 `PLOC-01`, #587 `RALR-01`, #589 `RALR-03`, #590 `RALR-04`; no backlog id —
  **Branch**: `fix/remote-journal-alerts`
- **Matrix criteria**: RJA1–RJA12
- **ADR**: 2026-12-02 "Journal Follower Scope, Lag Status, Bounded Clock Comparisons and
  Canonical Lock-Screen Paths in `soos-remote`"
- **Spec / plan gate**: `AI/architect_spec_remote_journal_alerts.md`,
  `AI/plan_evaluator_report.md` (APPROVED in round 2)
- **Tester contract**: `AI/tester_contract_remote_journal_alerts.md`
- **Auditor constraints**: `AI/auditor_constraints_remote_journal_alerts.md` (CLEARED)

## 1. Context & Objectives

Attack chains CH-REMOTE-03 and CH-LOCAL-07 end with "unalerted `su` guessing". Five findings
weakened the failed-password alerts of `soos-remote`:

- **#588**: the follower read every authpriv line of the system and filtered by uid afterwards,
  at a bounded rate; another account's `logger` flood made it lag past the 300 s push window.
- **#564**: the uid gate dropped another account's setuid `su` lines (its real uid) before the
  `_EXE` trust rule, so `su <owner>` and `su -` guessing by a second account never alerted.
- **#587**: nothing runs while the owner is logged out without linger (greeter after a reboot);
  an accepted residual whose documentation said "nothing else changes".
- **#589**: an acknowledgement marker written while the clock ran ahead hid later replays, and a
  backward clock step after the start suppressed pushes.
- **#590**: a symlinked or aliased `lock_screen_programs` path was reported "monitored" but could
  never equal journald's resolved `_EXE`.

## 2. Architect Design

`scoped_follow_args` appends `_UID=0 + SYSLOG_FACILITY=10 _UID=<owner> + SYSLOG_FACILITY=10
_EXE=/usr/bin/su` to the unchanged `follow_args`; the production source uses it with
`getuid()`. `FOREIGN_UID_AUTH_PROGRAMS = ["/usr/bin/su"]` lets a foreign `su` failure or
lock-out naming the owner or root through the gate (not `sudo`, which authenticates the
invoker). `JOURNAL_LAG_MAX_MS` = 60 s turns a lagging `active` view into `starting` with a
30 s hysteresis. `is_pushable` pushes a late attempt once the follower caught up once.
`AlertBook` gains a live floor, `observe_clock`, `bound_acknowledged_to` and a caught-up flag; a
loaded marker after the start is invalid. `resolve_lock_screen_programs` and
`lock_screen_coverage` work on canonical paths. #587 is documented and closed as a residual.

## 3. Plan Evaluation

Round 1 was REVISION_REQUIRED. The major finding (F-1): the new `_EXE=/usr/bin/su` group
admits lines forged through journald's `_EXE` race, so any account could still make the reader
lag. Revision: verifier fix (c), the `is_pushable` rule, so a lag delays a push but cannot
suppress it. The minor findings were folded in: boundary tests, hysteresis, the push-budget
consequence, the temporary-directory note, the floor proof wording and the owner-uid note.
Round 2 was APPROVED. Its notes N-1 (§2d wording) and N-2 (pre-start lines read after
`active`) are covered.

## 4. Tester Contract

Only new tests (`journal_scope_tests.rs`, new tests at the end of `alerts_server_tests.rs` and
`push_server_tests.rs`, invariant module `remote_journal_alerts_contract`). They were committed
red first (`4f45c32`). The pinned argv test, the "Any other UID → no signal" sudo loop, the
view key set and the `is_live` rule are unchanged and still pass. One setup-only adjustment to a
new test before it went green: RJA7 starts its service two hours after the harness base. The
harness base equals `MIN_PLAUSIBLE_UNIX_S`, so a clock stepped back an hour made VAPID token
creation fail, which has nothing to do with the rule under test. The assertions are unchanged.
The other edits to the new tests were formatting and lint fixes: `rustfmt`, an import, `clippy`
`std::slice::from_ref` and `assertions_on_constants`.

## 5. Auditor Constraints

Nine constraints (CLEARED):

- no panics or unchecked arithmetic;
- digits-only uid argv terms;
- byte-exact `_EXE` comparison;
- no new logging, except the existing fixed audit event;
- bounded path resolution, run once per start;
- a floor that only decreases;
- markers no later than now;
- the CPU bound unchanged;
- no new dependency.

## 6. Implementation

- `crates/remote/src/journal.rs`: `FOREIGN_UID_AUTH_PROGRAMS`, `scoped_follow_args`,
  `classify_foreign`, the gate clause, `JournalctlSource::follow` with `getuid()`.
- `crates/remote/src/alerts.rs`: book fields and methods, `is_pushable`, the marker checks in
  `setup`, `acknowledge` and `flush`, the lag transitions in `process_line`, `mark_caught_up` in
  `set_state`, and `resolve_lock_screen_programs` and `lock_screen_coverage` (replacing
  `coverage_of`).
- `crates/remote/src/lib.rs`: `JOURNAL_LAG_MAX_MS` with compile-time relations.
- `crates/remote/assets/app.js`: the `starting` text.
- `scripts/setup.sh`: the linger hint.
- `Docs/REMOTE_COMPANION.md`: §2c, §2d, §4 step 2 and §8.

## 7. Candid Review

Not run in this phase. The orchestrator runs the fingerprint-bound review before any push.

## 8. Verification Results

Scoped gates, all green:

| Gate | Result |
|---|---|
| `cargo test -p soos-remote --all-features` | 538 passed, 0 failed |
| `cargo clippy -p soos-remote --all-targets --all-features -- -D warnings` | clean |
| `cargo test -p soos-invariants` | 1007 passed, 0 failed (RJA11 ×3 included) |
| `cargo fmt --all --check` | clean |

Red evidence: the contract commit `4f45c32` does not compile against the base API, because
`scoped_follow_args`, `is_pushable`, the book methods, `resolve_lock_screen_programs`,
`lock_screen_coverage` and `JOURNAL_LAG_MAX_MS` are absent. The behavioural tests fail on the old
rules (RJA7 was observed red on the old floor rule while it was diagnosed).

## 9. Known Limitations / Follow-ups

- Forged `su` lines (`_EXE` race) by any local account produce false alerts and pushes, which
  share the push budget. They can still make the reader lag, but a lag only delays pushes.
- A `su` replaced while running (` (deleted)`) is not matched for another account's uid.
- Another account's `sudo` prompts under `rootpw`/`targetpw` are not reported.
- #587 stays an accepted residual: nothing is monitored or pushed while the owner is logged out
  without linger.
- Pre-existing: after a backward clock step, a follower restart that falls back to
  `Since(last seen)` skips post-step entries dated at or below the old maximum.
