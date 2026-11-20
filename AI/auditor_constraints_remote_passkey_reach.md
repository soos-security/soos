# Auditor Constraints — Remote Passkey Reach (GitHub #481)

Clearance: CLEARED (with the constraints below)

1. No `unwrap`/`expect`/indexing/arithmetic overflow in the new production code (`soos-remote`
   keeps its workspace lints); no `unsafe`.
2. The kill-switch check uses `std::fs::symlink_metadata` only (no open, no follow, no read);
   `NotFound` is the only "not engaged" answer; every other error engages it. It never logs
   the path or the error text at more than `debug`.
3. The kill-switch check runs before any body byte is read on unlock and camera start, and
   again after the logind snapshot right before `UnlockSession`; a refusal records no unlock
   interval and no `remote unlock requested` line.
4. The camera lock check runs before the body read (the challenge stays pending, nothing is
   consumed) and after the slot pre-check; a snapshot error refuses (`503`), never allows.
5. Every new map or list is bounded: lock gates `MAX_WEB_SESSIONS + 1`, session limiter keys
   `MAX_WEB_SESSIONS` per limiter, `(Funnel, Unlock)` pool `MAX_PENDING_CHALLENGES ×
   MAX_WEB_SESSIONS`.
6. Session hashes in `LimitKey` and `LockCaller` never reach a log (`Debug` redacted).
7. The new audit line `remote lock requested` is fixed text without a field.
8. The page changes are text only (new refusal reasons through `textContent`); CSP unchanged.
9. `ServerState::new` keeps the permissive gates for embedders; `main` must wire
   `with_gates(gates)` and `with_kill_switch_path(PathBuf::from(KILL_SWITCH_PATH))` (invariant).
10. Documentation recipes: never `exec` the locker in the wrapper; traps use `exit` so the
    `EXIT` trap runs; no `trap '' USR1` (an ignored disposition would be inherited by the locker).
11. Nothing machine-specific in any document (public repository).
