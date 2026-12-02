# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `fix/remote-journal-alerts`
- **Base (merge-base)**: `ee96b13`
- **Reviewed-Diff-Fingerprint**: `d08a13d1e64f96751dc4ff6e5a4f6c726450136448f3d888f9483e130c5058d9`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_remote_journal_alerts.md, AI/auditor_constraints_remote_journal_alerts.md, AI/tester_contract_remote_journal_alerts.md, AI/walkthroughs/267_remote_journal_alerts.md, Docs/REMOTE_COMPANION.md, crates/remote/assets/app.js, crates/remote/src/alerts.rs, crates/remote/src/journal.rs, crates/remote/src/lib.rs, crates/remote/tests/alerts_server_tests.rs, crates/remote/tests/journal_scope_tests.rs, crates/remote/tests/push_server_tests.rs, scripts/setup.sh, tests/invariants/src/lib.rs, tests/invariants/src/remote_journal_alerts_contract.rs

## 1. Executive Summary

Security batch 13 (GitHub #490: #588, #564, #589, #590, #587) scopes the `soos-remote`
journal follower to authpriv entries of root, the owner and the setuid `su`, admits foreign-uid
`su` failures / lock-outs naming the owner or root, adds a lag status with hysteresis and a
late-push rule after the first catch-up, bounds every clock comparison (marker, acknowledged
high water, live floor), and resolves lock-screen paths to their canonical form. #587 is closed
as a documented accepted residual. No CRITICAL or MAJOR defect found. The change touches no PAM,
daemon or FFI code.

## 2. Test Changes

Mechanical listing over the frozen patch (merge-base `ee96b13` to the working tree):

- Removed or changed assertion lines (`^-` with `assert`/`#[test]`/`proptest!`/`should_panic`): **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance/epsilon): **none**.
- Inline `mod tests` changes: **none**.
- Test files touched: `crates/remote/tests/{alerts_server_tests,journal_scope_tests,push_server_tests}.rs`,
  `tests/invariants/src/{lib,remote_journal_alerts_contract}.rs`: all additions (new RJA1-RJA12
  tests appended; `journal_scope_tests.rs` and the invariants module are new files). The pinned
  "Any other UID -> no signal" sudo test in `crates/remote/tests/journal_tests.rs` is untouched.

Edits to the new tests after the red commit `4f45c32` (checked with `git diff 4f45c32 b5a40f3`):

- rustfmt re-wrapping of long `assert!`/`assert_eq!` calls and `push(...)` arguments: no token
  of any assertion changed.
- `&[x.clone()]` -> `std::slice::from_ref(&x)` (clippy `cloned_ref_to_slice_refs`): same slice
  contents, same expectations.
- `clippy::assertions_on_constants` added to the suite's `expect` list; an explicit
  `use soos_remote::JOURNAL_LAG_MAX_MS;` import.
- **RJA7 setup-only edit** (`push_server_tests.rs`): `setup(&endpoints)` was inlined
  (identical steps: `Env::new`, `ScriptedJournal`, `FakeTransport`, `start_push(..enabled())`,
  `until_active`, `subscribe_all`) with one added `env.clock.shift_ms(2 h)` before the service
  starts, so that the later 1 h backward step stays above `MIN_PLAUSIBLE_UNIX_S` (VAPID). The
  step still lands one hour **below the service start**, which is the scenario under test; every
  assertion line is unchanged. Justified setup migration, not a weakening.

## 3. Deep Reasoning Audit

### Logic & Architecture

- `scoped_follow_args`: argv = `follow_args(start)` (ends with `SYSLOG_FACILITY=10`) + `_UID=0`,
  `+`, `SYSLOG_FACILITY=10`, `_UID=<u32>`, `+`, `SYSLOG_FACILITY=10`, `_EXE=/usr/bin/su`. Groups:
  (facility 10 AND uid 0) OR (facility 10 AND owner uid) OR (facility 10 AND exe su), the
  intended disjunction; the uid is a formatted `u32` and the exe a constant, passed as discrete
  argv elements to `Command` (no shell): no injection. Owner uid from `getuid()`; `main.rs`
  refuses uid/euid 0 and passes the same `getuid` value as `TrustContext::owner_uid`. PASS.
- #564: `classify_entry` admits a foreign uid only when `_EXE` (deleted-suffix stripped) is
  `/usr/bin/su`, and `classify_foreign` yields only a `pam_unix` failure or a trusted
  `pam_faillock` lock-out naming Owner/Root; `Check` lines and other accounts give `None`. `_EXE`
  is set by journald from `/proc/<pid>/exe`, not by the sender; the `user=` parsing keeps the
  existing double-` user=` ambiguity guard. Foreign sudo stays `None` (pinned test unchanged).
  Tried: foreign `su` naming a third account, foreign sudo naming owner, no `_EXE`,
  `/usr/local/bin/su`, `_TRANSPORT=journal`: all `None` per code and RJA2. PASS.
- `is_pushable` = `is_live(at, floor, now) || (caught_up && at >= floor)`: before the first
  catch-up identical to the old rule (24 h replay never pushed); `caught_up` set only on a real
  transition to `Active`. A forged foreign-`su` line (PID-reuse race) can create a false alert and
  consume the shared 20/hour push budget: documented accepted risk in the ADR; it cannot remove
  or rewrite an owner record (records are append/coalesce only, counts kept). Push volume stays
  bounded by `PUSH_MIN_INTERVAL_MS` / `PUSH_MAX_PER_HOUR`. PASS.
- Lag status: `Active -> Starting` when an entry is more than 60 s old; back at an entry newer
  than the spawn and at most 30 s old, or at an idle tick. Future-dated entries saturate to lag 0
  (stay active). `Starting` only affects the view; acknowledgements and pushes do not depend on
  it. PASS.
- #589: loaded marker after the start becomes 0 (fail-safe: more alerts shown, not fewer); flush
  marker `min(marker, now)`; acknowledged high water bounded by `now`; live floor initialised to
  the start, lowered to `now - 300 s` only when the wall clock is observed below it, never
  raised; rule R and the push rule use the floor. All arithmetic is saturating; a zero or failing
  clock only yields marker 0. PASS.
- #590: `resolve_lock_screen_programs` keeps every raw entry and appends the canonical regular
  file path once per start (at most `2 * MAX_LOCK_SCREEN_PROGRAMS`); `lock_screen_coverage`
  requires an entry equal to its own canonical regular file. TOCTOU: a re-pointed symlink is
  followed only at the next start (documented); trust granted by a lock-screen path only
  classifies owner-uid lines (another account cannot emit owner-uid lines), so a swapped path
  cannot let another account forge or suppress owner alerts. PASS.

### PAM Concurrency & Deadlines

Not touched (`crates/pam` absent from the diff). PASS.

### Panic Safety & Fail-Closed

No `unwrap`/`expect`/`panic!`/indexing in the new production code; `canonical_program` uses `?`
on every fallible step; all new clock arithmetic is `saturating_*` / `min`. Every degraded path
shows more alerts rather than fewer. PASS.

### Test Integrity & Anti-Weakening

See section 2. New tests discriminate plausible wrong implementations (RJA6 truth table rejects
`at < floor` and the pre-catch-up stale case; RJA2 rejects foreign sudo and third accounts; RJA11
pins the production `scoped_follow_args(&start, ...)` call with `getuid()`). PASS.

### Memory, Bounds & Secrets

Lock-screen list bounded at `2 * MAX_LOCK_SCREEN_PROGRAMS`; no new unbounded buffer; no new log
line carries a path, account name or message (the only new audit call is the existing
`alerts_ack_not_persisted`). The query now keeps other accounts' entries out of the process
entirely (#588). PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml` or `.github/` change; `scripts/setup.sh` changes one hint string. PASS.

### English-Only Policy

All added code, comments, docs and UI text are English. PASS.

## 4. Detailed Findings & Action Items

- **[SUGGESTION]** `crates/remote/src/alerts.rs` (`AlertBook::live_floor_us` doc, and ADR item 5)
  : wording says "a record time below it"; the code lowers the floor when the observed wall clock
  is below it. Behaviour is the specified one; the wording could say "the wall clock".
- **[SUGGESTION]** `crates/remote/src/alerts.rs` (start-up marker check): a future-dated loaded
  marker reuses the `alerts_ack_not_persisted` audit event; a dedicated event would be clearer
  (the RJA5 contract pins this line, so it stays for this batch).
- **[SUGGESTION]** `crates/remote/src/alerts.rs` (`run_follower`): `lock_screen_coverage` does
  blocking `canonicalize`/`metadata` on the async runtime at each follower (re)start; bounded to
  a handful of paths and pre-existing in kind, so acceptable.

## 5. Final Verdict

**VERDICT: APPROVED**
