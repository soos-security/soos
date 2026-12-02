# Architect Spec — Security Review 2026-11-10 Batch 13: Journal Follower Filtering and Completeness of Failed-Password Alerts

- **Issue**: GitHub #490 (tracking #477), findings #588 `RALR-02`, #564 `PLOC-01`, #587 `RALR-01`,
  #589 `RALR-03`, #590 `RALR-04`. No `AI/BACKLOG.md` id (GitHub-only review batch), so the branch
  `fix/remote-journal-alerts` is not registered in `scripts/sync_issue.py`.
- **Base**: `origin/main` `ee96b13`.
- **Criteria prefix**: `RJA` (remote journal alerts), walkthrough 267.
- **Owner decision**: none needed (issue #490). The fix of #564 is scoped so that no existing
  test changes (section 3).

## 1. Scope & Blast Radius

| Crate / file | Change |
|---|---|
| `crates/remote/src/journal.rs` | `FOREIGN_UID_AUTH_PROGRAMS`, `scoped_follow_args`, `JournalctlSource::follow` uses the scoped argv; `classify_entry` gate admits foreign-UID `su` lines naming the owner or root |
| `crates/remote/src/alerts.rs` | lag state, live floor on a backward clock step, marker bounds, lock-screen path resolution and coverage |
| `crates/remote/src/lib.rs` | `JOURNAL_LAG_MAX_MS` and its compile-time relations |
| `crates/remote/assets/app.js` | the `starting` summary reads "Password alerts catching up with the system journal" |
| `scripts/setup.sh` | the linger hint states that nothing is monitored or pushed while logged out (#587) |
| `Docs/REMOTE_COMPANION.md`, `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, walkthrough 267 | documentation |

Consumers: `follow_args` keeps its exact output (pinned by `journal_tests::test_rmc_alerts_probe_and_follow_args_are_exact`); it
becomes the base of `scoped_follow_args`. `JournalctlSource` stays a unit struct
(`journal_process_tests.rs` constructs it as `JournalctlSource`). `AlertsView` keeps its exact
key set (`VIEW_KEYS`, test 21). `is_live` keeps its pure signature and rule (`push_tests::test_rwp_is_live_rule`).
No other crate depends on `soos-remote`.

## 2. #588 (RALR-02) — UID match in the journal query, and a visible lag

### 2.1 Journal match

```rust
/// Setuid authenticators whose `pam_unix` / `pam_faillock` lines are accepted from any `_UID`:
/// `su` authenticates the *target* account while keeping the invoker's real uid.
pub const FOREIGN_UID_AUTH_PROGRAMS: [&str; 1] = ["/usr/bin/su"];

/// Pure. `follow_args(start)` followed by the disjunction terms
/// `_UID=0 + SYSLOG_FACILITY=10 _UID=<owner_uid> + SYSLOG_FACILITY=10 _EXE=/usr/bin/su`,
/// one argv element each (no shell, `owner_uid` rendered in decimal).
#[must_use]
pub fn scoped_follow_args(start: &FollowStart, owner_uid: u32) -> Vec<String>;
```

Resulting argv tail: `SYSLOG_FACILITY=10`, `_UID=0`, `+`, `SYSLOG_FACILITY=10`, `_UID=<owner>`, `+`,
`SYSLOG_FACILITY=10`, `_EXE=/usr/bin/su`. journalctl ANDs terms of different fields inside a group
and ORs the groups separated by `+`, so the reader receives only authpriv entries of root, of
the owner, and of `/usr/bin/su` (any invoker). Entries of every other account never reach the
pipe. `JournalctlSource::follow` spawns `scoped_follow_args(&start, nix::unistd::getuid().as_raw())`:
the follower runs inside the owner's service (the service refuses uid 0), so the process uid is the
`TrustContext::owner_uid` that `server.rs` passes (`state.uid`, from the same `getuid` in
`main.rs`): both values are equal by construction (documented on `JournalctlSource::follow`; the
`JournalSource::follow` signature is unchanged, plan evaluation F-7). The client
gate of `classify_entry` stays (defense in depth). An `_EXE` with the ` (deleted)` suffix (su
replaced while running) is not matched by journalctl: accepted residual (an upgrade window).

### 2.2 Lag exposure

```rust
/// A follower whose newest read entry is more than this far behind the wall clock is
/// lagging: an `active` view returns to `starting` until it catches up (ms).
pub const JOURNAL_LAG_MAX_MS: u64 = 60_000;
const _: () = assert!(JOURNAL_LAG_MAX_MS > JOURNAL_IDLE_TICK_MS);
const _: () = assert!(JOURNAL_LAG_MAX_MS < PUSH_MAX_ATTEMPT_AGE_MS);
```

In `process_line`, with `lag_us = now_us.saturating_sub(entry.realtime_us)`:

- `Active` and `lag_us > JOURNAL_LAG_MAX_MS * 1000` → `Starting` (version bump; no new audit
  event).
- `Starting` → `Active` when `entry.realtime_us >= follow.started_us` and
  `lag_us <= JOURNAL_LAG_MAX_MS * 1000 / 2` (hysteresis, plan evaluation F-3: a reader hovering
  around the threshold cannot flap once per line), or at an idle tick (unchanged: no line for
  `JOURNAL_IDLE_TICK_MS` means caught up). A fresh entry has a lag near 0, so the first catch-up
  is unchanged.

An entry dated in the future (clock stepped back) has `lag_us = 0` (never lagging). An entry exactly
`JOURNAL_LAG_MAX_MS` old is not lagging (strict `>`). The view key set and the `AlertsState`
spellings are unchanged; the page text of `starting` becomes "Password alerts catching up with the
system journal". The read rate, batch size and pause are unchanged (CPU bound).

### 2.3 Late attempts are still pushed once caught up (verifier fix (c), plan evaluation F-1)

The `_EXE=/usr/bin/su` group of 2.1 is reachable by forged lines (journald `_EXE` attribution race,
section 3), so any local account can still make the reader lag. Rather than relying on the cost of
the flood, a lag must no longer suppress a push:

```rust
/// Pure. `is_live(at_us, floor_us, now_us)`, or: the book has caught up with the journal at least
/// once since the service start (`caught_up`) and `at_us >= floor_us`, whatever the age.
#[must_use]
pub fn is_pushable(at_us: u64, floor_us: u64, now_us: u64, caught_up: bool) -> bool;
```

`AlertBook` gains `caught_up: bool` (false at creation), `pub fn mark_caught_up(&mut self)` and
`pub fn caught_up(&self) -> bool`. `AlertsRuntime::set_state` calls `mark_caught_up` on every
transition to `Active`. `AlertsRuntime::record` hands an attempt to the live sink iff
`is_pushable(at_us, book.live_floor_us(), now_us, book.caught_up())`. Before the first catch-up the
rule is exactly `is_live` (the 24 h replay is never pushed); after it, every attempt read has a
journal time after the start (the replay is over; a follower restart resumes after the cursor or
skips through the last seen time), and an attempt from before the start (a pending check of the
replay resolved later) is still excluded by the floor. A lagging reader therefore delays a push
(the summary arrives when the line is read, counts intact) but can no longer suppress it. `is_live`
and its pinned test stay unchanged. This amends the Web Push ADR rule "at most 300 s old when
recorded": the 300 s bound now only applies before the first catch-up.

## 3. #564 (PLOC-01) — `su` lines of other accounts

`classify_entry` common gate becomes: `_TRANSPORT=syslog`, facility 10, and
(`_UID` is 0 or the owner's uid, **or** `exe_for_comparison(_EXE)` ∈ `FOREIGN_UID_AUTH_PROGRAMS`).
For an entry admitted only by the last clause (a *foreign* entry):

- only the `pam_unix(` failure and `pam_faillock(` lock-out grammars apply; a
  `password check failed` line is no signal;
- the resulting signal is kept only when its account class is `Owner` or `Root` (noise limit named
  by the verifier: another account guessing its own or a third account's password is not the
  owner's concern);
- trust comes from `line_trust` unchanged (`_EXE` in `SETUID_AUTH_PROGRAMS` → trusted, root side).

`sudo` is deliberately **not** in `FOREIGN_UID_AUTH_PROGRAMS`: sudo authenticates the invoking
account (its `user=` is the invoker), so a foreign sudo failure names another account and is not
an attempt on the owner. This keeps `journal_tests::test_rmc_alerts_classify_trust_table` ("Any
other UID → no signal" for a setuid **sudo** line) true without any test change. Residual:
`Defaults rootpw`/`targetpw` sudo configurations, where a foreign sudo prompt asks for root's or the
target's password, stay unreported (documented). pkexec on Arch logs as uid 0 already (verifier).

Forgery: any local account can now race journald's `_EXE` attribution (send the datagram, exec
`su` in the same PID) to forge a `su` line naming the owner or root: false alerts and false
pushes, bounded by the push scheduler (one summary per 3 s burst, 30 s spacing, 20 per hour,
counts accumulated, never dropped). Consequence (plan evaluation F-4): any local account, not
only the owner's processes, can now spend the 20-per-hour budget, so the summary of a genuine
attempt can arrive up to an hour late (its count is kept). A separate bucket for foreign lines was considered and not
taken: a real `su <owner>` with a wrong password by the same account yields the identical signal,
so no bucket can tell forged from real, and the coalesced summary already carries every count.
Accepted risk in the ADR.

## 4. #589 (RALR-03) — Bounded wall-clock comparisons

1. **Loaded marker in the future**: in `AlertsRuntime::setup`, a marker read from the file that is
   `> started_us` is invalid: marker 0 and `audit::alerts_ack_not_persisted()` (the fixed event of an
   invalid file), so every replayed attempt is shown again (errs towards more alerts).
2. **High water bounded at acknowledgement**: new
   `pub fn AlertBook::bound_acknowledged_to(&mut self, now_us: u64)` sets
   `ack_high_water_us = min(ack_high_water_us, now_us)`; `AlertsRuntime::acknowledge` calls it under
   the same lock right after `acknowledge`.
3. **Persisted marker bounded**: `AlertsRuntime::flush` persists `min(book.marker(..), now_us)`.
4. **Live floor**: `AlertBook` gains `live_floor_us` (initially `started_us`) and
   `pub fn observe_clock(&mut self, now_us: u64)`: when `now_us < live_floor_us` (a backward step
   below the start), `live_floor_us = now_us.saturating_sub(PUSH_MAX_ATTEMPT_AGE_MS * 1000)`.
   `pub fn live_floor_us(&self) -> u64`. `started_us()` is unchanged (the original start).
   Rule R (discard) uses `live_floor_us` instead of `started_us`. `AlertsRuntime::record` calls
   `observe_clock(now_us)` once before recording and passes `book.live_floor_us()` to `is_live`.
   Proof sketch (plan evaluation F-6): the floor only moves when a record time `Z < started_us`
   is observed; then `floor = Z - 300 s`, and an attempt that passes the age bound at `Z` has
   `at_us >= Z - 300 s = floor`. A later record time `Z' >= Z` keeps every such attempt above the
   floor. While every observed record time is `>= started_us`, the floor is `started_us`, so the
   replay of the last 300 s before the start stays non-live as the Web Push ADR requires. A second
   backward step lowers the floor again; a forward step never raises it.

## 5. #590 (RALR-04) — Canonical lock-screen paths

```rust
/// The trusted lock-screen `_EXE` values: every configured entry (at most
/// `MAX_LOCK_SCREEN_PROGRAMS`) plus, when `std::fs::canonicalize` resolves it to a regular file
/// whose path is valid UTF-8 without a control byte and without the ` (deleted)` suffix, its
/// canonical path (not repeated when equal).
#[must_use]
pub fn resolve_lock_screen_programs(configured: &[String]) -> Vec<String>;

/// `Monitored` iff at least one entry is a regular file whose canonical path equals the entry
/// byte for byte (a symlink, an alias such as `/bin/x` on usr-merged systems, `//` or `/./`
/// never counts, since journald's `_EXE` is the kernel-resolved path); otherwise `NotConfigured`.
#[must_use]
pub fn lock_screen_coverage(programs: &[String]) -> LockScreenCoverage;
```

`AlertsRuntime::setup` builds `TrustContext::lock_screen_programs` with
`resolve_lock_screen_programs` (at most `2 * MAX_LOCK_SCREEN_PROGRAMS` entries); the follower
evaluates coverage with `lock_screen_coverage` over that list at every follower start (as today).
Keeping the raw entry is harmless (a non-canonical string can never equal `_EXE`) and keeps a path
that does not exist yet usable once it appears. A symlink re-pointed after start is followed only
at the next start (verifier: acceptable, safer than resolving at match time). No path is ever
logged or shown. Config validation is unchanged (no existing configuration is refused).

## 6. #587 (RALR-01) — Accepted residual, documented

No code change (verifiers: a start-time catch-up push would fire only when the owner has already
logged in, and must exclude the owner's own login typos; enabling linger widens the exposed
surface and needs explicit consent). Documentation: `Docs/REMOTE_COMPANION.md` §2c, §2d and §4
step 2, and the `scripts/setup.sh` linger hint state that without linger nothing is monitored or
pushed while the owner is logged out (greeter after a reboot included), that such attempts appear
in the page history at the next start, and that the Android heartbeat (#415) is the outside
observer. The ADR records the closure rationale.

## 7. Invariants Touched

- Remote alerts O-2 (no typed text, no account name, no path leaves `journal.rs`/`alerts.rs`): kept;
  the new code stores only paths from the owner's configuration and never logs.
- No `unwrap`/`expect`/panic in production; `#![forbid(unsafe_code)]` unchanged; no new dependency.
- Fail direction: every change errs towards more alerts (marker reset, floor lowered, more lines
  admitted) or towards an honest status (`starting` while lagging, `not_configured` for a path that
  cannot match).

## 8. Test Hooks for Tester (contract `AI/tester_contract_remote_journal_alerts.md`)

| ID | Test | Seam |
|---|---|---|
| RJA1 | `scoped_follow_args` = `follow_args` + the 7 scope terms, for `Since` and `AfterCursor`; owner uid rendered; `follow_args` untouched | pure |
| RJA2 | foreign `su` failure naming owner / root → trusted root-side failure; faillock su line → `LockedOut`; foreign su naming another account, foreign sudo, foreign line without `_EXE`, foreign chkpwd → `None`; deleted-suffix su accepted | `classify_entry` |
| RJA3 | server: a foreign `su` failure naming the owner is recorded (history `account: owner`, `source: other`) | `ScriptedJournal` |
| RJA4 | server: an `active` view turns `starting` while entries more than 60 s old are read and returns to `active` on a fresh entry; an entry exactly 60 s old and a future-dated entry keep `active`; entries alternating 59.9 s / 60.1 s old flip at most once | `ScriptedJournal` + test clock |
| RJA5 | server: an ack file whose marker is `started_us + 1` is ignored (a replayed attempt is shown); a marker equal to `started_us` is valid (discards) | ack file + `ScriptedJournal` |
| RJA6 | book: `observe_clock` lowers the live floor on a backward step, again on a second one, never on a forward step; rule R uses the floor; `bound_acknowledged_to` bounds the marker; `is_pushable` truth table | `AlertBook`, pure |
| RJA12 | server (push): after the view became `active`, an attempt read more than 300 s late (lagging reader) is still pushed; a replayed attempt from before the start is not | push harness |
| RJA7 | server (push): after the clock steps back 1 h below the start, a fresh attempt is pushed | push harness |
| RJA8 | server: an acknowledgement of a record dated in the future persists a marker at most `now` | ack file |
| RJA9 | `resolve_lock_screen_programs` / `lock_screen_coverage` with a symlink, `//`, `/./`, a missing path | temp dir |
| RJA10 | server: a symlinked `lock_screen_programs` entry and a lock-screen failure with `_EXE` = target → one attempt, `lock_screen: monitored` | `ScriptedJournal` |
| RJA11 | invariant: Docs and setup.sh state the logged-out gap; the follower uses `scoped_follow_args` | `soos-invariants` |

Note for the tester (plan evaluation F-5): existing "monitored" tests use `env.locker()` under the
temporary directory; canonical-equality coverage assumes that directory has no symlink component
(true on CI and Arch, `/tmp`). Those tests are not changed.

## 9. Documentation Drift / ADR

ADR "Journal Follower Scope, Lag Status, Bounded Clock Comparisons and Canonical Lock-Screen Paths
in `soos-remote`" appended to `AI/DECISIONS.md`. It amends ADR 2026-10-06 (alerts): the match is no
longer `SYSLOG_FACILITY=10` alone; the `_UID ∈ {0, owner}` rule gains the foreign `su` clause; the
`starting` state also means "catching up". It amends the Web Push ADR of 2026-10-06: after the first
catch-up an attempt after the live floor is pushed whatever its age. Docs §2c "How it works" names the new match.
