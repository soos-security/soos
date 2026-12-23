# Plan Evaluation Report (second pass)
- **Date**: 2026-12-23
- **Issue**: Lost mode v2: persistent latch, lock on arming, remote unlock refused, lock-screen sign (GitHub #908; GitHub-only, no backlog id)
- **Branch**: `feat/lost-mode-persistent-lock`
- **Base commit**: `c5a55a98` (includes PR #909, `RequestKind::RemoteUnlockGate`)
- **Spec evaluated**: `AI/architect_spec_lost_mode_v2.md` sections 0-5 and "## 7. Revision 1" with test plan §7.1 (LMV1-LMV16); section 6 (PR 2) out of scope
- **Evidence**: the working-tree implementation and tests (`git diff`, untracked files), read against the revised prose. Nothing was built or run.

## 0. Pass 1 summary
Pass 1 (same date, base `714253a3`) returned REVISION_REQUIRED with 4 MAJOR findings: (1) arming fails when the persistent directory is unusable; (2) a root clear of a dead-man latch was undone within 1 s and re-locked the session, and the arm-failure warning flooded the journal; (3) the existing CLI status tests became host-dependent; (4) the LMV test plan was not defined. It also had 8 MINOR findings: (5) pinned contracts PXY31, PXY21, #909 and HWK45; (6) ADR and docs amendments; (7) lock-edge start state; (8) fd-based directory preparation and CLI parity; (9) BL7 figures; (10) packaging lifecycle; (11) phone wording; (12) tests written before the gate.

## 1. Resolution of pass-1 findings (verified in code)

| # | Revision answer | Code evidence | Status |
|---|---|---|---|
| 1 MAJOR | §7 item 1: fallback to the runtime latch, `ArmedUntilReboot` / `ArmLocation::RuntimeOnly` | `presence-core/src/lost_mode.rs` `arm()`: when the state create fails with a state dir wired, it calls `create_latch(&self.dir)`. `AlreadyExists` in the state dir returns `AlreadyArmed` with no fallback. There is still a single `OpenOptions` block (`create_latch`). The CLI `arm_persistent_at` falls back the same way. Tests: `test_lmv2_arm_falls_back_to_the_runtime_latch`, `test_lmv9_symlinked_state_dir_is_refused` (symlink and regular-file cases; no location at all gives `Err`, never a silent "armed") | RESOLVED |
| 2 MAJOR | §7 item 2: `seen_engaged` and `arm_failure_logged` | `dead_man.rs::enforce`: a `swap` detects armed→cleared and calls `record_success` first. `seen_engaged` is set on `Armed`, `ArmedUntilReboot` and `AlreadyArmed`. The arm-failure `warn` is logged once per streak. Test `test_lmv6_root_clear_of_a_dead_man_latch_sticks` covers: no re-arm, no new lock, the countdown restarts, and the next expiry arms and locks again | RESOLVED (residual race N1) |
| 3 MAJOR | §7 item 3: owner-authorized migration | `lost_mode_cli_tests.rs` diff is +7 lines: `"--state-dir", <same temp dir>` plus comments in exactly the two named tests. No assertion was touched or removed, and no other test was edited. Helper edits in `remote/tests/common/{intruder,ring}.rs` are optional wiring whose `None` defaults change nothing (`harness::Options` already had both fields) | RESOLVED, migration compliant |
| 4 MAJOR | §7.1 LMV1-LMV16 | Every row maps to existing test functions with matching names (table in §2) | RESOLVED |
| 5 MINOR | Pins | PXY31: the first `LostMode::is_engaged` is at `dispatcher.rs:1818`, before `gate.check(GatePath::Face)` at 1850 (the new helper is at 2700). PXY21: `lost_mode_guard.rs` contains no "proximity" and imports `crate::{LockFailure, SessionLocker}`. #909: one code occurrence of `RequestKind::RemoteUnlockGate` (1758), and the kind-8 handler stays debug-only (the refusal is a helper). HWK45: `if self.key_mode.allows_remote_unlock() {` is kept in kind 5 | RESOLVED |
| 6 MINOR | §7 item 7 lists the ADR and docs amendments | Module docs of `lost_mode.rs` and `dead_man.rs` are amended, and the CLI `arm` string is updated. `AI/DECISIONS.md`, `Docs/DAEMON.md` and `Docs/REMOTE_COMPANION.md` are not edited yet (Phase 6) | RESOLVED in plan, delivery pending |
| 7 MINOR | §7 item 4 | `spawn_lost_mode_lock` reads `latch.is_engaged()` synchronously, without `enforce()`. It is spawned at `main.rs:248`, before `bind_socket` at 356. The CLI says "A running soos-daemon locks ... within about a second" | RESOLVED |
| 8 MINOR | §7 item 5 | Daemon and CLI open the directory with `O_DIRECTORY\|O_NOFOLLOW\|O_CLOEXEC`, check type and owner on the descriptor, then narrow the mode with `File::set_permissions` (fchmod) and the group with `fchown`. The mode is set explicitly after `mkdir`, which handles the umask. A failed re-group is a warning, never a wider mode. Tests `test_lmv5_*`, `test_lmv9_arm_persistent_then_clear_all` | RESOLVED |
| 9 MINOR | Not answered; §5 still says "about 150 lines" | Daemon `src/` is **19,301 lines** today, against the BL7 limit of 20,000: about 700 lines of margin are left for PR 2 | OPEN (carried as N5) |
| 10 MINOR | §7 item 7 (Debian purge vs remove) | Docs pending | RESOLVED in plan |
| 11 MINOR | §7 item 7 (§2m states the kill-switch text) | `app.js` text unchanged; LMV14 pins `unlock_disabled:` | RESOLVED in plan |
| 12 MINOR | Tests aligned with the revision | Test files encode the revised behaviour: fallback, armed-at-start, dead-man clear, other routes | RESOLVED |

## 2. Coverage Matrix (revision §7.1 → tests)

| Row | Tests found | Status |
|---|---|---|
| LMV1 persistent location, survives reboot and restart | `test_lmv1_state_dir_is_persistent_and_group_readable_only`, `_arm_writes_the_persistent_latch`, `_latch_survives_a_cleared_runtime_directory` | PASS |
| LMV2 either location, fail closed, fallback, no state dir unchanged, switch | `test_lmv2_*` (4) | PASS |
| LMV3 adoption, idempotent, never removed, failed adoption still armed | `test_lmv3_*` (3) | PASS |
| LMV4 lock edge | `test_lmv4_*` (2) + `prop_lmv4_bounded_locks_per_armed_period` | PASS: the property test catches an unbounded retry and a lock while not engaged |
| LMV5 directory creation, repair, symlink and file refused, target untouched | `test_lmv5_*` (3) | PASS |
| LMV6 lock on daemon arm, CLI file write and dead-man; armed-at-start does not lock; bounded failures; clear sticks | `test_lmv6_*` (6) | PASS |
| LMV7 kinds 5 and 8 refused in any key mode and either location (odd entry included), unchanged otherwise | `test_lmv7_*` (2) | PASS ("nothing recorded on the arbiter" is pinned only statically by the order check of LMV13; see N4) |
| LMV8 companion mapping, `403 unlock_disabled`, no interval consumed | `test_lmv8_*` (2) | PASS |
| LMV9 / LMV10 CLI | `test_lmv9_*` (5), `test_lmv10_*` | PASS |
| LMV11-LMV14, LMV16 invariants | `lost_mode_persistence_contract.rs`, registered in `tests/invariants/src/lib.rs`; every path it reads exists (`crates/remote/src/server/{ring,intruder,locate}_handlers.rs`, `ring.rs`) | PASS |
| LMV15 owner requirement: other routes unchanged; the lock neither stops a ring nor disarms the alarm | `test_lmv15_*` (3): twin harness comparison of status, alerts, push, locate and lock; ring kept through `set_locked`; alarm stays armed | PASS |

## 3. Facts Verified Against Code

| Fact | Location | Actual | Match |
|---|---|---|---|
| `LOST_MODE_STATE_DIR` / mode | `presence-core/src/lost_mode.rs` | `/var/lib/soos/latch`, `0o750` | Yes |
| CLI defaults equal the daemon constants | `admin-cli/src/lost_mode.rs` | `/var/lib/soos/latch`, `0o750` (pinned by LMV10) | Yes |
| `LOST_MODE_LOCK_ATTEMPTS`, poll, lock timeout | presence-core, `lost_mode_guard.rs` | 3, 1,000 ms, 3,000 ms | Yes |
| `ZbusLogind::new()` does no I/O; the lock call is bounded | `presence/logind.rs:243`, `proximity/locker.rs` | connect bounded by `DBUS_CONNECT_TIMEOUT_MS`, the whole call by `tokio::time::timeout(3 s)` | Yes |
| Companion always wires the permit (the `LostMode` arm is reachable) | `remote/src/main.rs:807` | `with_unlock_permit(... .with_tap_gate())` | Yes |
| Refusal placed after the passkey ceremony, before `*gate = Some(..)` and the audit | `server.rs:3172-3178` | yes: no interval, no `audit_unlock_refused` | Yes |
| Lock task stopped on shutdown | `main.rs:714` | `lost_mode_lock.stop()` | Yes |

## 4. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Scenario: a `soos` member arms lost mode (its own UID). The latch is machine-wide, so every unlocked seat session is locked once, including another local user's, and it now lasts until root clears it. This is the existing walk-away-lock action. The worst state is the password-only baseline; §5 says the ADR states it. PASS. The ADR should mention that other seat users are also locked once.
- Oracle: `(Unavailable, PolicyRefused)` on kinds 5 and 8 goes only to `SO_PEERCRED`-checked `soos` peers, who can already stat the latch. The phone sees it only after a full passkey ceremony, with the existing kill-switch reason. PASS.

### Pillar 2 — Deadline & concurrency
- The PAM module is untouched. The poll is two `lstat`s plus a clock read per second, and the lock call is bounded at 3 s. PASS.
- Scenario (N1): the 1 Hz task and a face `Auth` (step 6e) call `enforce()` at the moment root removes the file. The caller that read "armed" before the unlink can swap `seen_engaged` back. If it reads `last_success_ns` before the other caller's `record_success`, it re-arms the latch with the stale timestamp, and the next poll locks the session again. The window is microseconds, the result fails closed, and a second `clear` recovers. → MINOR.

### Pillar 3 — Panic safety & fail-closed
- No `unwrap`/`expect` in the new production code (LMV12 pins the guard file). `unwrap_or(Err(LockFailure::Timeout))` cannot panic. The mutex poison is handled (`into_inner`).
- Fail closed: either location armed counts, an `lstat` error counts as armed, and an `enforce()` arm failure still returns `true`. The lock edge never loops (3 attempts per armed period, property-tested).
- Scenario (N3): `/var/lib/soos/latch` becomes a non-directory (only root can do that). `is_engaged` stays true forever through `ENOTDIR` (correct), but `clear_all` then fails with `ENOTDIR` on the state path, so the owner cannot leave lost mode with the CLI. Recovery needs a manual `sudo rm`. → MINOR (doc and message).

### Pillar 4 — Dependencies
- `libc` and `nix` are already dependencies of both crates. No new crate. PASS.

### Pillar 5 — Data confidentiality / file safety
- Daemon logs carry error kinds and counts only, with no path. The CLI prints the state path, which is fine for an admin tool. Descriptor-based narrowing never follows a link (LMV5 checks the symlink target is untouched). PASS.

### Pillar 6 — Test integrity
- The migration is strictly additive and limited to the two authorized tests. The tests are able to fail: a wrong implementation (no fallback, start state read through `enforce()`, lock retried without bound, refusal after the key mode, ring stopped on lock) breaks at least one LMV test or pin. PASS.

## 5. Findings (all MINOR)

- **N1 [MINOR] Dead-man clear race** — `dead_man.rs::enforce`. Concurrent evaluations across the clear instant can re-arm the latch with a stale `last_success_ns`. *Fix (developer)*: hold the `last_success_ns` lock across the transition check and the expiry read, or re-read `is_engaged()` after the expiry check, before `arm()`.
- **N2 [MINOR] Dead-man `ArmedUntilReboot` log** — `dead_man.rs:197` logs the same warning for `Armed` and `ArmedUntilReboot`. §7 item 1 says the dead-man rule logs "a reboot clears it". Split the arm.
- **N3 [MINOR] Non-directory state path blocks `clear`** — `admin-cli/src/lost_mode.rs::clear_all`. Make the error message tell the owner to remove the stray `/var/lib/soos/latch` entry, and add that step to the recovery docs. Never auto-delete it.
- **N4 [MINOR] LMV7 "nothing recorded"** — §4 promises that nothing is recorded on the #909 arbiter in lost mode. Only LMV13's static order check covers it. Optional: a dynamic LMV7 case with an `UnlockArbiterBoard` (tap unlock on), armed latch, N permits, then disarm and check the first permit is `Allow`.
- **N5 [MINOR] BL7 budget (pass-1 finding 9, unanswered)** — daemon `src/` is 19,301 lines, about 700 under the limit. Correct the §5 figure. PR 2 must place the `LostModeSign` logic outside the daemon (presence-core or a new crate) or plan a split first.
- **N6 [MINOR] Docs still to deliver** — ADR 2026-12-23 amending ADR 2026-12-11 item (4) and every "reboot clears it" clause; `Docs/DAEMON.md` `[lost_mode]`; REMOTE_COMPANION §2m (kill-switch text, other routes unaffected, both devices lost, recovery). The recovery steps must also cover: clear while the daemon runs (a clear while it is stopped, followed by a restart without a reboot, re-arms and locks once at start if the dead-man window has expired); purge vs remove; N3. These are traceability items before the PR, not plan blockers.

## 6. Verdict

All four pass-1 MAJOR findings are resolved in the spec and in the code. Seven of the eight pass-1 MINOR findings are resolved or planned; finding 9 is carried as N5. The test migration is compliant. The owner requirement of 2026-12-23 is covered dynamically (LMV15) and statically (LMV16). The remaining findings are MINOR and go to the developer and traceability phases.

VALIDATION_VERDICT: APPROVED
