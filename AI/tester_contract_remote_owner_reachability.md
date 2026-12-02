# Tester Contract — GitHub #482 (security review 2026-11-10 batch 5)

Tests written before the implementation (TDD Red). The new API existed only as stubs with wrong
behaviour (`enter_anonymous_from` ignored the hint, `session_windows` returned 0,
`WebSessionStore::contains` returned false, `check_read_fetch_metadata` accepted everything,
`LimitKey::FunnelSession([0; 32])` kept one shared key), so every test compiled and failed on
an assertion.

| Test (path::name) | Finding / matrix row | Red evidence (failure message) |
|---|---|---|
| `owner_reachability_tests::test_ror1_anonymous_connections_are_capped_per_hint` | #600, ROR1 | "a third connection of one hint is refused" |
| `owner_reachability_tests::test_ror2_anonymous_served_responses_release_permits_before_the_linger` | #600, ROR2 | "anonymous request 4 served": left 503, right 200 |
| `owner_reachability_tests::test_ror3_funnel_limiter_is_per_session_and_bounded` | #614, ROR3 | `session_windows()` left 0, right 2 |
| `owner_reachability_tests::test_ror4_funnel_unlock_pool_is_per_session` | #614, ROR4 | "session 2 keeps its own room": `Err(PoolFull)` |
| `owner_reachability_tests::test_ror5_one_funnel_session_cannot_lock_another` | #614, ROR5 | "A's pending challenges never fill B's room": left 429 |
| `owner_reachability_tests::test_ror6_read_routes_refuse_cross_site_fetch_metadata` | #615, ROR6 | "/api/status: same-site": `Ok(())` instead of `Err(CrossSite)` |
| `owner_reachability_tests::test_ror7_cross_site_reads_are_refused_on_both_paths` | #615, ROR7 | expected 403 forbidden, got 200 |
| `owner_reachability_tests::test_ror8_tailnet_and_funnel_stream_caps_are_separate` | #615, ROR8 | "a Funnel stream while every tailnet slot is taken": 503 |
| `owner_reachability_tests::test_ror9_full_table_evicts_only_an_idle_session_of_the_same_passkey` | #641, ROR9 | "takes over the idle session: TooMany" |
| `owner_reachability_tests::test_ror10_relogin_of_the_same_passkey_takes_over_an_orphaned_session` | #641, ROR10 | expected 200 logged_in, got 429 too_many_sessions |
| `soos-invariants::remote_owner_reachability_contract::test_ror11_closed_event_stream_falls_back_to_polling` | #615, ROR11 | "source.onerror needs EventSource.CLOSED" |
| `soos-invariants::remote_owner_reachability_contract::test_ror12_too_many_sessions_texts_say_to_wait` | #641, ROR12 | the web app line still says "sign out elsewhere first" |
| `soos-invariants::remote_owner_reachability_contract::test_ror13_documentation_adr_and_walkthrough` | ROR13 | `Docs/REMOTE_COMPANION.md` needs `MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT` |

### Migrated existing tests

None. Every existing test stays valid unchanged:

- `auth_store_tests::test_rmc_challenge_pools_are_bounded_without_eviction` fills the Funnel
  unlock pool from one session: still `PoolFull` at 4.
- `auth_store_tests` (web sessions, "Cap: never evicts") and `auth_server_tests` ("Cap" and
  "Rotation") fill the table with sessions used at the same frozen instant: none is idle for
  `WEB_SESSION_EVICT_IDLE_MS`, so the refusal stands.
- `auth_capacity_tests::test_rmc_capacity_permits_are_bounded` keeps calling the unchanged
  global `Capacity::enter_anonymous()`.
- `camera_challenge_tests::test_rlc_camera_view_challenge_pool` pins a shared `(Funnel,
  CameraView)` pool; it is left unchanged and the camera part of #614 is an owner question.

### Flakiness check

The server tests run on the frozen paused clock of `tests/common/harness.rs` (no wall-clock
assertion); `owner_reachability_tests` was run 10 times in a row, all green.
