# Walkthrough 260 — What a Remote Passkey Reaches (Security Review 2026-11-10, Batch 4)

- **Date**: 2026-11-20
- **Issue**: GitHub #481 (batch 4 of the review tracked in #477), no backlog id — **Branch**:
  `fix/remote-passkey-reach`
- **Findings**: #517 `DPRSB-01`, #563 `PINT-02`, #591 `RCAM-01`, #595 `RCAMC-01`, #607
  `RUNL-01`, #613 `RUNLC-01`, #637 `XDOC-02`; fix-design caveat #539 `G302-04`
- **Matrix criteria**: RPR1–RPR9 and RPR7b (RPR10 is the owner's PAU21 hardware check)
- **ADR**: "[2026-11-20] Remote Passkey Reach: Camera While Locked, Kill Switch, Per-Caller Lock
  and Unlock Limits" (amends ADR 2026-10-05, ADR 2026-10-06 "Remote Unlock" and the Funnel and
  passkey ADR item (7), ADR 2026-10-07 items (4) and (8))
- **Spec and phase records**: `AI/architect_spec_remote_passkey_reach.md`,
  `AI/plan_evaluator_report.md`, `AI/tester_contract_remote_passkey_reach.md`,
  `AI/auditor_constraints_remote_passkey_reach.md`

## 1. Context & Objectives

The review found that a passkey of the phone companion reached more than the owner expected: the
camera view at any lock state, an unlock that ignored the soos kill switch, a remote lock without
an off switch and one global gate, unlock limits shared by every Funnel session, and a documented
wlroots recipe that left `LockedHint` stuck at `true` after every presence or remote unlock (the
phone then shows `Locked` for an open desktop and refuses the remote lock).

## 2. Design

- **wlroots recipe (#517, #539)**: `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.5 and
  `Docs/REMOTE_COMPANION.md` §3 now use `pkill -x -USR1 swaylock` (`-x swaylock-plugin`,
  `-x hyprlock`). The `swaylock-presence` wrapper takes `flock -n` on
  `$XDG_RUNTIME_DIR/swaylock-presence.lock` (a second `Lock` signal starts a copy that leaves
  without touching the hint), clears the hint from an `EXIT` trap, traps `HUP INT TERM USR1` to
  `exit` (no `trap '' USR1`, which the locker would inherit) and never `exec`s the locker. PAU21
  gained the `LockedHint` check after a presence unlock and a double-lock case.
- **Camera only while locked (#595)**: `camera_view_unlocked` (default `false`).
  `camera_start` takes a fresh logind snapshot after the slot pre-check and before the body and
  answers `409 session_unlocked` / `409 no_session` / `503 unavailable`; the view loop's 5 s check
  (now run on the tailnet too when the gate is on) returns `ViewEnd::SessionUnlocked`.
- **Kill switch (#637)**: `KILL_SWITCH_PATH = "/etc/soos/disabled"`, checked with
  `symlink_metadata` (any entry engages, `NotFound` is the only "off", any other error engages)
  on unlock options, unlock (before the body and again right before `UnlockSession`), camera
  options and camera start. After the first candid review (round 1, CHANGES_REQUESTED) the flag
  also reaches the camera view itself: `camera_stream` refuses a token with `403
  camera_disabled` before `runtime.begin` (a token issued just before the flag is never
  redeemed), and the view loop's periodic check is built whenever a kill-switch path is set and
  returns the new `ViewEnd::KillSwitch` first, so a running view ends within 5 s. README, the
  soos-gui Face unlock "Off" sentence and the setup status
  line now name the phone unlock and camera view.
- **Remote lock gates (#607)**: `allow_lock` and `allow_lock_funnel` (default `true`);
  `LockGates` keeps the 2 s interval per caller (tailnet, each Funnel web session; at most
  `MAX_WEB_SESSIONS + 1` entries); `INFO remote lock requested` per accepted lock.
- **Per-session unlock limits (#607)**: `LimitKey::FunnelSession([u8; 32])` (bounded to
  `MAX_WEB_SESSIONS` keys per limiter, ended windows dropped first) and
  `Pool::PerSession` for `(Funnel, Unlock)` (4 per session, 16 in all). The camera pool keeps
  its shared bound (pinned by `test_rlc_camera_view_challenge_pool`).
- **Gates outside `RemoteConfig`**: the three keys are parsed into `LoadedConfig::gates` and
  applied with `ServerState::with_gates`, so no struct literal of an existing test changes.
  `ServerState::new` keeps `RemoteGates::permissive()`; `main.rs` always applies the configured
  gates and the kill-switch path (invariant `test_service_wires_kill_switch_and_gates`).

## 3. Findings closed without code, or deferred

| Finding | Outcome | Rationale |
|---|---|---|
| #613 `RUNLC-01` (INFO) | Docs only (§7 troubleshooting row, §8 residual) | Always calling `LockSession` would change the pinned assertion of `server_tests::test_rmc_lock_flow_and_rate_limit` (`409 already_locked`, no lock call) and the caveat #539 asks to keep the guard. Someone at the unlocked session can defeat a remote lock in other ways anyway (stop the hook, kill the locker). Owner question. |
| #563 `PINT-02` (LOW) | Docs only (§8 residual) | The first implementation (keep acknowledged entries in a separate list and route) contradicts the owner request of 2026-10-06 pinned by `remote_alerts_contract::test_rmc_s43_acknowledged_entries_are_not_kept` (RMC75) and was withdrawn before commit. A passkey for Funnel acknowledgements would change the Android flow. Needs a stolen session cookie; push notifications and the journal keep the attempts. Owner question. |
| #591 `RCAM-01` (LOW, accepted residual) | Docs corrected (§2f Awareness, known limits, ADR item (6)) | The LED does not reveal a view while presence keeps the camera on; with #595 a view runs only while locked by default. The on-screen sign needs a `LockState` protocol field, the daemon, `soos-lockstatus` and `soos-lock-widget` (L effort): follow-up. |
| #595 daemon mirror | Follow-up | Needs a D-Bus `LockedHint` read in the daemon dispatcher for `RemoteCompanion` previews. |
| #637 account guard | Residual documented | The companion runs unprivileged and cannot read the faillock tally or `/etc/shadow`; no document promises it for remote unlock; a daemon IPC request would be needed. |
| #607 lock assertion | Not done (by design) | Remote lock stays passkey-free (ADR 2026-10-05); the off switches, per-caller gate and audit line bound the abuse. |

## 4. Tests (written first)

`crates/remote/tests/remote_reach_tests.rs` (RPR1–RPR8) failed to compile on the specified API
before the implementation; `tests/invariants/src/remote_reach_contract.rs` (RPR9, four tests)
failed on their assertions against the base documents and `main.rs`. No existing assertion was
changed. The test support code (`crates/remote/tests/common/harness.rs`, `camera.rs`) gained two
optional `Options` fields (`gates`, `kill_switch`) applied only when `Some`; every existing test
leaves them `None`.

RPR7b (`test_rpr_kill_switch_ends_running_view_and_refuses_stream`) was added after the round 1
review as a new test (RPR7 unchanged); it failed on "the view ends at the next check once the
flag exists" before the fix.

## 5. Validation

```bash
cargo fmt --all -- --check
cargo clippy --locked -p soos-remote -p soos-gui -p soos-invariants --all-targets --all-features -- -D warnings
cargo test --locked -p soos-remote --all-targets --all-features -- --test-threads=4
cargo test --locked -p soos-gui --all-targets --all-features -- --test-threads=4
cargo test --locked -p soos-invariants --all-features -- --test-threads=4
./scripts/candid_review.sh
```

## 6. Follow-ups and owner questions

1. #563: keep acknowledged entries readable, require a passkey for a Funnel acknowledgement, or
   accept the documented residual.
2. #613: drop the `409 already_locked` guard now that the documented wrapper is single-instance
   (changes a pinned assertion).
3. Flip `ServerState::new` to the safe gates. Not done here: `camera_server_tests` relies on
   the permissive builder default, so the change touches existing test setup; `main.rs` always
   applies the configured gates (pinned by `test_service_wires_kill_switch_and_gates`).
4. On-screen sign during a remote view (#591) and the daemon-side lock-state check (#595).
5. PAU21 on hardware (RPR10).
6. The `(Funnel, CameraView)` challenge pool stays shared by every web session: a stolen session
   can hold the 4 camera challenges for their 10 s TTL and delay the owner's camera options.
   Moving it to `Pool::PerSession` changes the pinned assertion of
   `camera_challenge_tests` test 40 (a second session's 5th challenge is `PoolFull`). Owner
   question.
7. A stolen Funnel session or tailnet device can still re-lock every 2 s with no per-window cap;
   `allow_lock_funnel`, the audit line and passkey removal bound it (§8 residual).
