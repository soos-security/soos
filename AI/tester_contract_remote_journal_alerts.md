# Tester Contract — Security Review 2026-11-10 Batch 13 (GitHub #490)

Spec: `AI/architect_spec_remote_journal_alerts.md` (plan evaluation `AI/plan_evaluator_report.md`,
APPROVED in round 2). Findings #588, #564, #587, #589, #590. Every test below is **new**; no existing
test, helper or fixture is changed (test-integrity rule of `AGENTS.md`).

| ID | Test | File | Red reason before the implementation |
|---|---|---|---|
| RJA1 | `test_rja1_scoped_follow_args_restrict_the_match` | `crates/remote/tests/journal_scope_tests.rs` | `scoped_follow_args`, `FOREIGN_UID_AUTH_PROGRAMS` do not exist |
| RJA2 | `test_rja2_foreign_su_lines_naming_owner_or_root_are_signals` | same | the uid gate drops the foreign `su` lines (`None` instead of a trusted failure) |
| RJA3 | `test_rja3_foreign_su_failures_are_recorded` | `crates/remote/tests/alerts_server_tests.rs` | no attempt recorded |
| RJA4 | `test_rja4_lag_threshold_constant`, `test_rja4_lagging_reader_is_shown_as_catching_up` | `journal_scope_tests.rs`, `alerts_server_tests.rs` | `JOURNAL_LAG_MAX_MS` does not exist; the view stays `active` while lagging |
| RJA5 | `test_rja5_future_ack_marker_is_ignored` | `alerts_server_tests.rs` | a future marker discards the replayed attempt; no audit line |
| RJA6 | `test_rja6_live_floor_follows_backward_steps_only`, `test_rja6_rule_r_uses_the_live_floor`, `test_rja6_acknowledged_high_water_is_bounded_by_now`, `test_rja6_is_pushable_truth_table`, `test_rja6_caught_up_flag` | `journal_scope_tests.rs` | `observe_clock`, `live_floor_us`, `bound_acknowledged_to`, `is_pushable`, `mark_caught_up`, `caught_up` do not exist |
| RJA7 | `test_rja7_backward_clock_step_does_not_suppress_pushes` | `crates/remote/tests/push_server_tests.rs` | `at_us < started_us`: no push |
| RJA8 | `test_rja8_acknowledged_marker_never_exceeds_now` | `alerts_server_tests.rs` | the marker is the future journal time |
| RJA9 | `test_rja9_resolve_lock_screen_programs`, `test_rja9_lock_screen_coverage_needs_a_canonical_regular_file` | `journal_scope_tests.rs` | `resolve_lock_screen_programs`, `lock_screen_coverage` do not exist |
| RJA10 | `test_rja10_non_canonical_locker_path_matches_resolved_exe` | `alerts_server_tests.rs` | byte comparison of `_EXE` with the symlink / `//` path: no attempt |
| RJA11 | `remote_journal_alerts_contract::test_rja11_*` (3 tests) | `tests/invariants/src/remote_journal_alerts_contract.rs` | production argv, docs, setup hint, page text, ADR, walkthrough absent |
| RJA12 | `test_rja12_late_attempt_after_catch_up_is_still_pushed` | `push_server_tests.rs` | a late attempt (> 300 s) is never pushed |

Boundaries encoded (plan evaluation F-2, N-2): lag exactly `JOURNAL_LAG_MAX_MS` (not lagging), a
future-dated entry (not lagging), alternating 59.9 s / 60.1 s entries (no flapping, hysteresis at
half the threshold); marker `started_us` (valid) versus `started_us + 1` (invalid); a second backward
step, a forward step; pre-start lines read after the view became `active` (recorded, never pushed).

Environment note (plan evaluation F-5): the existing "monitored" tests use `env.locker()` under the
temporary directory, and canonical-equality coverage assumes that directory has no symlink
component (true on CI and Arch, `/tmp`). Those tests are not changed.
