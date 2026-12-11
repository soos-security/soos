# Candid Review Report

- **Date**: 2026-12-11
- **Target Branch**: `feat/intruder-alarm`
- **Base (merge-base)**: `def56b0c5`
- **Reviewed-Diff-Fingerprint**: `ef74ff642fd8302f7f1e331954f62e8abd04572c78541304f1b78ca1d2d3da42`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_intruder_alarm.md`,
  `AI/auditor_constraints_intruder_alarm_1a.md`, `AI/walkthroughs/315_intruder_alarm_journal_nixos.md`,
  `Docs/NIXOS.md`, `Docs/REMOTE_COMPANION.md`, `crates/remote/src/alerts.rs`,
  `crates/remote/src/journal.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/server.rs`,
  `crates/remote/tests/journal_process_tests.rs`, `crates/remote/tests/journal_resolver_tests.rs`,
  `crates/remote/tests/lock_screen_reresolve_tests.rs`,
  `crates/remote/tests/lock_screen_typo_fixture_tests.rs`, `nix/module.nix`,
  `tests/invariants/src/intruder_alarm_contract.rs`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/remote_alerts_contract.rs`

## 1. Executive Summary

Part 1a of GitHub #743 only (parts 1b/1c are specification text, no code). Three production
changes in `soos-remote`, all user-level (no PAM, no daemon, no IPC change):

1. `journalctl` is resolved at every spawn from two compile-time candidates
   (`/usr/bin/journalctl`, `/run/current-system/sw/bin/journalctl`): regular file after symlinks,
   owned by uid 0, no group/other write bit, an execute bit. No `PATH` lookup, no configured path.
   Failure maps to the existing `JournalError::NotFound` (fail-closed: alerts `Unavailable`).
2. Lock-screen programs are re-resolved at every follower start and every 10 s inside a run
   (before the line that crosses the interval is classified), with a bounded per-entry history of
   3 canonical targets (trusted list at most 16) that survives follower restarts; coverage comes
   from current targets only.
3. NixOS option `services.soos.remote.lockScreenPrograms` exposing root-owned symlinks
   `/etc/soos/lock-screen/<name>`, merged with `soos/daemon.toml` in one `environment.etc`, name
   assertion `[a-z0-9][a-z0-9-]{0,31}`.

The two existing-test migrations (M1, M2) match the spec text and the owner authorization exactly
and are strengthenings. No CRITICAL or MAJOR finding.

## 2. Test Changes (mechanical listing from step 3)

- Removed/changed `assert`/`#[test]` lines (grep): **none** matched. Manual read of the patch
  shows one replaced needle inside an `assert!` argument:
  - `tests/invariants/src/remote_alerts_contract.rs::test_rmc_s24_journal_reader_is_spawned_safely`
    (M1): `journal.contains("Command::new(JOURNALCTL_PATH)")` replaced by two assertions
    (`resolve_journalctl(&JOURNALCTL_CANDIDATES, 0)` and `Command::new(program)`), plus a new exact
    `JOURNALCTL_CANDIDATES` declaration check and three negative needles (`var_os("PATH")`,
    `var("PATH")`, `"which"`). The `JOURNALCTL_PATH` constant check, the single `Command::new(`
    count and every other needle are kept. Matches spec §1a.5 M1 word for word; owner-authorized
    (Q4). Justified, stricter.
  - `crates/remote/tests/journal_process_tests.rs::test_rmc_alerts_journalctl_source_kills_child_on_drop`
    (M2): skip condition `!Path::new(JOURNALCTL_PATH).exists()` replaced by
    `resolve_journalctl(&JOURNALCTL_CANDIDATES, 0).is_none()`; test body unchanged. The test now
    runs on NixOS instead of skipping. Owner-authorized. Justified, stricter.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): **none** in code (only a matrix row
  stating the C16 no-`#[ignore]` rule).
- Inline `mod tests` changes: **none**.
- New test files: `journal_resolver_tests.rs` (7), `lock_screen_reresolve_tests.rs` (9),
  `lock_screen_typo_fixture_tests.rs` (4), `tests/invariants/src/intruder_alarm_contract.rs` (2).
  `journal_tests.rs:103` (`JOURNALCTL_PATH == "/usr/bin/journalctl"`) untouched.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Coverage equivalence: old coverage = any entry of the resolved list equal to its canonical
  form; new = any configured entry whose `canonical_program` is `Some`. Because the old list always
  contained that canonical form, both are equal at start; the new one ignores history targets (R3)
  as specified. PASS.
- Re-pointed symlink A→B→A: dedup keeps `[link, A, B]`, no repetition; 4th target evicts the
  oldest (truncate after current + previous). PASS (tests ITA2 deterministic, checked by reading).
- Remembered target replaced by a non-regular file / renamed: dropped because
  `canonical_program(target) != Some(target)`. PASS.
- Entries beyond `MAX_LOCK_SCREEN_PROGRAMS`: `take(4)` in both the list and the history; list
  truncated to `MAX_TRUSTED_LOCK_SCREEN_EXES` (16 = 4 x 4, exact upper bound). PASS.
- Interval check uses `tokio::time::Instant` (import at `alerts.rs:28`) and
  `saturating_duration_since`; no `Instant + Duration` panic. Re-resolution runs on Line, Overlong
  and idle tick, before `process_line`. PASS.
- History and `last` live outside the restart loop (`LockScreenRefresh::new` before `loop`). PASS.
- `server.rs` passes `settings.lock_screen_programs` (the validated config list), not the resolved
  list, so raw entries are not double-resolved. PASS.
- Trust-widening scenario: a user-writable configured symlink re-pointed by same-user malware to
  another binary makes that `_EXE` "lock screen" for up to 3 generations. Same capability already
  existed at start-up resolution, and the same user can edit `remote.toml`; impact is only the
  source classification of an alert, never an unlock. No new privilege. PASS.
- Nix: one `environment.etc` via `lib.mkMerge` avoids a duplicate attribute; `assertions` is defined
  once inside `config = lib.mkIf cfg.enable`; the regex prevents `..`, `/` and empty names; the
  kill switch is never managed. PASS.

### PAM Concurrency & Deadlines
- No file under `crates/pam` or `crates/daemon` touched; no PAM path changed. N/A, PASS.
- Companion runtime is `new_current_thread` (`main.rs:540`): re-resolution is inline (at most 4
  `canonicalize` + 12 history checks per 10 s). See MINOR-1 (documented residual, auditor C4).

### Panic Safety & Fail-Closed
- No `unwrap`/`expect`/indexing/arithmetic panic added in `src/` (`.get(index)`, `take`,
  `truncate`, `saturating_*`). `resolve_journalctl` refuses on every `metadata` error; `None` maps to
  `JournalError::NotFound` → alerts `Unavailable` with backoff, never a widened read. PASS.
- `MAX_TRUSTED_LOCK_SCREEN_EXES` is a const product of small consts (no overflow). PASS.

### Test Integrity & Anti-Weakening
- M1/M2 reviewed above: stricter, authorized, spec-exact.
- Could a wrong implementation pass? Re-resolving on every line would still pass test 3's
  positive half but fail its first half ("untrusted before the interval"); computing coverage from
  the history-inclusive list fails `test_ita2_coverage_follows_current_target_not_history`;
  resetting history at restart fails `test_ita2_history_survives_follower_restart`; dropping the
  uid check fails `test_ita1_candidate_of_another_uid_is_refused`. PASS.
- Executed: `cargo test --locked -p soos-remote --all-features` (all suites 0 failed);
  `cargo test -p soos-invariants -- ia1a rmc_s24` (3 passed); `cargo clippy -p soos-remote
  -p soos-invariants --all-targets --all-features -D warnings` clean; `cargo fmt --all --check`
  clean. All via `nix develop`.

### Memory, Bounds & Secrets
- All new vectors pre-sized and bounded (16 trusted, 3 x 4 history). No new log, audit,
  `tracing` or `eprintln!` in `src/` carries a path; `LockScreenHistory` derives no `Debug`
  (paths may name the account). The only new `eprintln!` is in a test skip note with a fixed text.
  PASS.
- No file created; no permission change. PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. `nix/module.nix` adds an
  option only; no new fetch or input. PASS.

### English-Only Policy
- All added code, comments, docs and walkthrough text are English; non-ASCII limited to
  typographic symbols (`§`, `→`, `≤`, `µ`, `✅`). PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/alerts.rs` (`LockScreenRefresh::run`, `reresolve_with_coverage`)
  — `canonicalize`/`metadata` run inline on the current-thread runtime every 10 s; a configured
  entry on a hung network/FUSE file system would stall the whole companion (HTTP, lock, ring) for
  the duration of the `stat`, now periodically instead of once at start. Accepted residual (auditor
  C4, the path is the owner's own configuration, `spawn_blocking` would break the paused-time
  tests) and documented in `Docs/REMOTE_COMPANION.md`. No change required; consider a bounded
  `spawn_blocking` with a timeout if a future test harness allows it.
- **[SUGGESTION]** `AI/VERIFICATION_MATRIX.md` ITA4 — marked `✅ Verified` while host evidence E1/E3
  is owed after deployment; the row states it, but the status could read "Verified (CI), host
  evidence pending" to avoid over-claiming.

## 5. Final Verdict

**VERDICT: APPROVED**
