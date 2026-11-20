# Tester Contract — Remote Passkey Reach (GitHub #481)

Spec: `AI/architect_spec_remote_passkey_reach.md`. All tests below were written before the
implementation and failed first: the Rust suite on the specified API (`RemoteGates`,
`with_gates`, `with_kill_switch_path`, `KILL_SWITCH_PATH`,
`LoadedConfig::gates`), the
invariants on their assertions (all four failed on the base documents and `main.rs`).

| Row | Test | Asserts |
|---|---|---|
| RPR1 | `remote_reach_tests::test_rpr_lock_disabled_and_tailnet_only` | `403 lock_disabled` without logind read; `403 lock_tailnet_only` over Funnel; tailnet still `202`; defaults |
| RPR2 | `remote_reach_tests::test_rpr_lock_gate_is_per_caller` | per-caller `429`; four audit lines for four accepted locks |
| RPR3 | `remote_reach_tests::test_rpr_unlock_limiter_is_per_session` | A locked out, B unlocks |
| RPR4 | `remote_reach_tests::test_rpr_unlock_pool_is_per_session` | per-binding pool, global cap 16 |
| RPR5 | `remote_reach_tests::test_rpr_camera_start_refused_while_unlocked` | `409 session_unlocked`, `409 no_session`, locked `200`, opt-in keeps `200` |
| RPR6 | `remote_reach_tests::test_rpr_camera_view_ends_when_session_unlocks` | view ends within one session check of the unlock |
| RPR7 | `remote_reach_tests::test_rpr_kill_switch_refuses_unlock_and_camera` | file, dangling symlink, `ENOTDIR` engage; lock unaffected; re-check before `UnlockSession` |
| RPR8 | `remote_reach_tests::test_rpr_config_gate_keys` | defaults, parsing, wrong types refused |
| RPR9 | `remote_reach_contract::*` (4 tests) | `pkill -x`, wrapper `flock -n` + traps, awareness text, `main` wiring |

The two alerts tests of the first contract (acknowledged route and book) were withdrawn with
the alerts design (spec §11): they encoded a behaviour that contradicts the owner-pinned RMC75.

Existing tests: no assertion changed. Test support code `tests/common/harness.rs` and
`tests/common/camera.rs` gained two optional `Options` fields (`gates`, `kill_switch`), applied
only when `Some`; every existing test leaves them `None` and runs unchanged.
