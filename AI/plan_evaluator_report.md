# Plan Evaluation Report
- **Date**: 2026-11-20
- **Issue**: GitHub #481 (security review 2026-11-10, batch 4; findings #517, #563, #591, #595,
  #607, #613, #637; caveat #539), spec `AI/architect_spec_remote_passkey_reach.md`
- **Branch**: `fix/remote-passkey-reach`
- **Base commit**: `0cce947`

Read: the spec, the seven finding issues with their verifier notes, the caveat issue, ADR
2026-10-05 (Status and Lock Only), 2026-10-06 (Remote Unlock; Funnel and passkeys item 7;
Failed-Password Alerts and its acknowledgement amendment), 2026-10-07 (Live Camera View items
4, 5, 8), `crates/remote/src/{server,auth,challenge,alerts,camera,config,routes,main}.rs`, the
test harness `crates/remote/tests/common/{harness,camera}.rs`, and the tests that pin the
touched behaviour.

## 1. Coverage Matrix

| Finding | Spec element | Status |
|---|---|---|
| #517 DPRSB-01 | §2 recipe, two invariants, PAU21 steps, troubleshooting row | Covered |
| #539 G302-04 (caveat) | §2 `flock -n` single-instance wrapper; the `already_locked` guard is kept | Covered |
| #613 RUNLC-01 | §3 docs; code change deferred (owner question) | Partly covered, deferral justified |
| #607 RUNL-01 | §4 `allow_lock`, `allow_lock_funnel`, per-caller lock gate, per-session limiter key and pool, audit line | Covered |
| #595 RCAMC-01 | §5 `camera_view_unlocked`, start refusal, view re-check; daemon mirror deferred | Covered in the companion; deferral justified |
| #637 XDOC-02 | §6 kill switch on unlock and camera, wording; account guard deferred | Covered; deferral justified |
| #563 PINT-02 | §7 (revision 1: deferred, documented residual; the first design contradicted the owner-pinned RMC75) | Deferred, owner question |
| #591 RCAM-01 | §8 docs and invariant; on-screen indicator deferred | Covered as accepted residual with a corrected text |

## 2. Facts Verified Against Code

- `lock_flow` returns `409 already_locked` before `lock_session` (`server.rs:2048`), pinned by
  `server_tests::test_rmc_lock_flow_and_rate_limit` ("already_locked: no lock call"). Changing it
  would change an existing assertion: the spec keeps it (and G302-04 asks to keep it).
- `RemoteConfig` is built by struct literal in nine test files and `CameraConfig` by full
  literal in two assertions (`camera_config_tests.rs:118`, `camera_server_tests.rs:198`): a new
  field on either would change existing tests. The spec puts the gates in `LoadedConfig` and
  `ServerState::with_gates` instead (no existing test touched).
- `test_rlc_camera_view_challenge_pool` pins the shared `(Funnel, CameraView)` bound: the spec
  changes only the `(Funnel, Unlock)` pool.
- `AlertsView` keys and the `AlertRecord` keys are pinned (`alerts_tests.rs:1291-1342`), and
  `remote_alerts_contract::test_rmc_s43_acknowledged_entries_are_not_kept` (RMC75, owner
  request 2026-10-06) forbids keeping acknowledged entries: missed in the first evaluation,
  found by the developer gate; spec revision 1 defers #563.
- `soos-remote` runs as the user: it can `lstat` `/etc/soos/disabled` (directory `0755`) but
  cannot read the faillock tally or `/etc/shadow` (account guard deferred, correct).

## 3. Findings

| Id | Severity | Finding | Resolution |
|---|---|---|---|
| E1 | MAJOR | `ServerState::new` must not silently restrict existing embedders and tests, yet production must get the safe default. | Spec §5/§6: `ServerState::new` keeps the permissive gates and no kill-switch path; `main` always calls `with_gates` and `with_kill_switch_path`, pinned by `remote_reach_contract::test_service_wires_kill_switch_and_gates`; the config default is the safe one. Recorded as an owner question (flip the builder default with a one-line harness change). |
| E2 | MINOR | Per-session limiter keys must stay bounded. | §4: windows that ended are dropped; at most `MAX_WEB_SESSIONS` session keys, oldest evicted. |
| E3 | MINOR | The camera lock check must not consume the challenge or read the body first. | §5: after the slot pre-check, before the body. |
| E4 | MINOR | The kill switch must also hold between the assertion and `UnlockSession`. | §6: second check after the snapshot (RPR7 holds the snapshot and creates the flag). |

VALIDATION_VERDICT: APPROVED
