# Walkthrough 473 — Lost mode survives a reboot, locks on arming and refuses the remote unlock

- **Date**: 2026-12-23
- **Issue**: GitHub #908 (PR 1 of 2) — **Branch**: `feat/lost-mode-persistent-lock`
- **Spec**: `AI/architect_spec_lost_mode_v2.md` (sections 0–5 and Revision 1) — **Plan gate**: `AI/plan_evaluator_report.md` (pass 2 APPROVED)
- **ADR**: 2026-12-23 "Lost Mode Survives a Reboot, Locks on Arming and Refuses the Remote Unlock"
- **Matrix criteria**: LMV1–LMV16

## 1. Problem

Lost mode was a silent latch in `/run/soos`: a reboot cleared it, arming left an unlocked session open, and the
phone could still unlock the session remotely. The owner decided on 2026-12-23: the latch survives a reboot and only
root clears it; arming locks the sessions at once; lost mode refuses the remote unlock too ("password only"); the
ring, the intruder alarm, locate, lock, alerts, push and status keep working.

## 2. Design

- **Persistent latch**: `/var/lib/soos/latch/lost-mode`, directory `0750`, root, group of `/run/soos`. It sits inside
  the daemon's existing `StateDirectory=`/`ReadWritePaths=`, so neither unit definition changes; LMV11 ties the code
  constant to both units. `LostMode` probes both locations fail closed; arming writes the persistent one and falls back
  to `/run/soos` when it cannot (`ArmedUntilReboot`, one warning). An upgrade keeps a `/run` latch: it keeps counting
  and is copied at the first start (`adopt_runtime_latch`).
- **Directory preparation** (`crates/daemon/src/lost_mode_guard.rs::prepare_state_dir`, mirrored in the CLI): create
  `0750`, then check and narrow mode and group through one `O_DIRECTORY | O_NOFOLLOW` descriptor; never fatal.
- **Lock on arming** (`spawn_lost_mode_lock`): one Tokio task polls every second, evaluates the dead-man rule, and on
  an observed arming calls the existing `SessionLocker::lock_seat_sessions` (logind `LockSession`, lock only) with a
  3 s bound and at most 3 attempts (`soos_presence_core::lost_mode::LostModeLockEdge`, pure). Watching the file makes
  the phone, the CLI (which writes the file as root) and the dead-man rule behave the same. Armed at start: no lock.
- **Remote unlock**: the dispatcher checks lost mode first in the handlers of kinds 5 and 8 and answers
  `Unavailable`/`PolicyRefused`; `soos-remote` maps it to `UnlockPermit::LostMode` and its existing `403
  unlock_disabled`.
- **Dead-man rule**: a latch it saw armed and then finds cleared was cleared by root, which restarts the countdown,
  so the 1 Hz evaluation does not undo `sudo soos-admin lost-mode clear`; evaluations are serialised; the failure
  warning is logged once per streak. Its stamp stays in `/run/soos`: the countdown still restarts at every boot.
- **CLI**: `--state-dir` (default `/var/lib/soos/latch`) on `status`, `arm`, `clear`; `clear` removes both latches.

## 3. Tests

New: `crates/presence-core/tests/it/lost_mode_persistence_tests.rs` (LMV1–LMV4),
`crates/daemon/tests/it/lost_mode_guard_tests.rs` (LMV5–LMV7), `crates/remote/tests/it/lost_mode_unlock_refusal_tests.rs`
(LMV8), `crates/remote/tests/it/lost_mode_other_routes_tests.rs` (LMV15),
`crates/admin-cli/tests/it/lost_mode_persistence_cli_tests.rs` (LMV9–LMV10),
`tests/invariants/src/lost_mode_persistence_contract.rs` (LMV11–LMV14, LMV16). Owner-authorized migration: the two
`lost_mode_cli_tests.rs` status tests gain `--state-dir <same temp dir>`, assertions unchanged. Helpers
`crates/remote/tests/common/{intruder,ring}.rs` only gain optional wiring.

## 4. What remains on #908

PR 2: the lock-screen sign (discreet by default; steady red frame and one line when on). Open owner questions, not
built: the dead-man rule on by default; persisting the dead-man countdown across reboots.
