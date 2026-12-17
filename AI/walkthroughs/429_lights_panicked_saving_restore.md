# Walkthrough 429 — soos-lights: a panicked saving restore counts as spent

- **Date**: 2026-12-17
- **Issue**: GitHub #836 (auditor finding P-3 of `AI/auditor_constraints_intruder_alarm_6.md`,
  follow-up of #743 Part 6 / #835) — **Branch**: `fix/lights-panicked-saving-restore`
- **Matrix criterion**: ITA62b (new row next to ITA62)
- **Number**: 428 is left to the parallel documentation branch of GitHub #818; 429 is free.

## 1. The gap

`restore_all` (`crates/lights/src/lifecycle.rs`) runs one scoped thread per record device and
joined each one with `h.join().unwrap_or(Restore::Failed)`. Part 6 bounds the idle retries of a
**saving** entry through `SavingGuard`, which `feed_guard` updates only from a
`SavingUnverified` result. A saving restore thread that panicked after its first `UPDATEMODE`
was handed over therefore came back as `Failed`, spent nothing, and the 5 s idle retry could
write the device flash again: the case Part 6 exists to prevent. Not reachable today
(`restore_device` has no `unwrap`, `expect` or indexing); this is defence in depth.

## 2. Compressed TDD cycle

- **Architect**: keep `restore_device` panic-free; split `restore_all` into the production
  wrapper and `run_restores`, the thread and join half with the per-device restore as a
  parameter. A panicked thread is classified by the new pure `panicked_verdict(saving)`:
  `SavingUnverified` (spent) for a saving entry, else `Failed` (today's retry). "Saving" is the
  stored mode's auto-save flag (`entry_saves`) **or** a per-thread `AtomicBool` that
  `restore_device` sets as soon as it knows the entry is saving (the device's mode as read),
  which is always before any write. A thread that could not be spawned stays `Failed`.
- **Tester**: five `test_ita62b_*` tests in `crates/lights/tests/lifecycle_tests.rs`: the pure
  classification; a panicking Legion (saving) restore is spent, then three idle replays are
  `Held` with zero `UPDATEMODE`/`UPDATELEDS` and the record kept; a panicking G502 (non-saving)
  restore spends nothing and the next replay writes and restores; a panic after the restore
  marked a non-saving-stored entry as saving is spent; the seam keeps the normal verdicts.
  The panic is injected through the doc-hidden `restore_pass_for_test`, which runs the
  production `run_restores` and `feed_guard` with a test closure in place of `restore_device`.
  No existing test changed.
- **Auditor**: no new `unwrap`/`expect`/indexing (`get` everywhere); no new allocation beyond
  one `AtomicBool` and one hint per record entry (bounded by the record); no new log content
  (the existing fixed WARN `light saving restore not repeated`, followed by the index hint when
  known); the panic payload is dropped, never logged; the guard is still updated outside the
  threads (Part 6 constraint 5); activations still always write and `RESTORE_MAX_AGE_S` is
  untouched. The seam is `#[doc(hidden)]` and never called by the service.
- **Developer**: `panicked_verdict`, `entry_saves`, `run_restores`, `restore_pass_for_test`;
  `restore_device` gains the `saving_seen` argument; `recover_base_copy` passes a local flag
  (it calls `restore_device` on its own thread, where a panic still reaches the service loop's
  `catch_unwind`).

## 3. Docs

`Docs/LIGHTS_CRATE.md` §7 gains the "Panicked restore (GitHub #836)" bullet;
`AI/VERIFICATION_MATRIX.md` gains row ITA62b.

## 4. Verification

`cargo test -p soos-lights --all-features --test lifecycle_tests` (48 tests, 5 new) green;
`cargo clippy -p soos-lights --all-targets --all-features -- -D warnings` clean; the full
workspace gate before the commit.
