# Auditor Constraints — Security Review 2026-11-10 Batch 13 (GitHub #490)

Scope: `crates/remote/src/{journal,alerts,lib}.rs`, `crates/remote/assets/app.js`, `scripts/setup.sh`.
Clearance: **CLEARED** with the constraints below.

1. No `unwrap`, `expect`, indexing or unchecked arithmetic in the new production code (workspace
   lints); every time arithmetic saturates.
2. `scoped_follow_args` renders `owner_uid` with `{}` of a `u32` (digits only) and emits each term
   as its own argv element; no shell, no new option; `follow_args` output is unchanged.
3. The foreign-UID clause of the `classify_entry` gate compares `exe_for_comparison(_EXE)` byte for
   byte with `FOREIGN_UID_AUTH_PROGRAMS`; the account name still never leaves `classify_entry`; a
   foreign entry yields only `Failure`/`LockedOut` of the `Owner` or `Root` class.
4. No new `tracing` call in `journal.rs`/`alerts.rs`; the only event added to a path is the existing
   fixed-text `alerts_ack_not_persisted` for an invalid (future) marker; no path, uid, name or time is
   logged.
5. `resolve_lock_screen_programs` reads at most `MAX_LOCK_SCREEN_PROGRAMS` entries, returns at most
   twice that many, accepts a canonical form only when it is a regular file, valid UTF-8, without a
   control byte and without the ` (deleted)` suffix; it runs once at set-up (not per line).
   `lock_screen_coverage` performs at most two `stat`-class calls per entry per follower start.
6. The live floor only decreases; `is_pushable` never admits `at_us < floor`; `caught_up` is set
   only on a transition to `Active`; `is_live` is unchanged.
7. The persisted marker and the acknowledged high water are `<= now_us`; a loaded marker
   `> started_us` is replaced by 0 (more alerts, never fewer).
8. The lag rule changes only the state (`Active` → `Starting`, back at `lag <= JOURNAL_LAG_MAX_MS/2`
   or an idle tick); the batch size and pause stay (CPU bound unchanged).
9. `#![forbid(unsafe_code)]` stays; no new dependency (`nix::unistd::getuid` is already used).
