# Tester Contract — GitHub #489 (security review 2026-11-10 batch 12: account-keyed admission limits, first-frame deadline for root peers)

- **Branch**: `fix/daemon-admission-limits` (written on base `3f7fbf5`, rebased onto `origin/main` `488bcf1`)
- **Spec**: `AI/architect_spec_daemon_admission_limits.md` (`AI/plan_evaluator_report.md`: APPROVED)
- **Auditor**: `AI/auditor_constraints_daemon_admission_limits.md` (C-1 to C-10, CLEARED)
- **Matrix**: new component `daemon-admission-limits`, rows DAL1–DAL16
- **Findings**: #514 `DIPCC-01`, #558 `PAM-01`, #511 `DIPC-03`, #521 `DRUN-03`, #529 `EVID-02`, #640 `XDOS-01`
- **Tests added**: 42 in 9 new files; no existing test or fixture changed (DAL16 added after the candid review of 2026-12-02)
- **Red state**: DAL6 and DAL15 compile against the pre-fix code and fail on their assertion; every other suite fails to compile on the base on exactly the specified, not yet existing API (listed per file)

Run (CI command form):
`cargo test --locked -p soos-daemon --all-features --test subordinate_ids_tests --test admission_limits_tests --test event_gate_tests --test log_throttle_tests --test session_scope_tests --test event_camera_order_tests --test log_flood_tests`,
`cargo test --locked -p soos-evidence-store --all-features --test cap_headroom_tests`,
`cargo test --locked -p soos-pam --all-features --test request_before_conversation_tests`.

## Contract

### `crates/daemon/tests/subordinate_ids_tests.rs` (base: no module `soos_daemon::subordinate_ids`)

| Test | Matrix | What kills a wrong implementation |
|---|---|---|
| `test_dal1_parse_and_membership` | DAL1 | half-open ranges, skipped comment, blank, malformed and `count == 0` lines |
| `test_dal1_root_is_never_subordinate_and_no_overflow` | DAL1 | a range covering 0 never makes root subordinate; `start + count` past `u32::MAX` does not wrap |
| `test_dal1_too_many_ranges_is_an_error` | DAL1 | more than `MAX_SUBORDINATE_RANGES` is an error, never a truncation |
| `test_dal2_source_missing_file_is_empty_and_changes_are_reloaded` | DAL2 | missing file = empty set; a rewritten file is re-read |
| `test_dal2_source_keeps_last_good_set_on_invalid_or_oversized_file` | DAL2 | an invalid or oversized (`MAX_SUBUID_FILE_BYTES`) file keeps the last good set |
| `test_dal2_disabled_source_is_always_empty` | DAL2 | `SubordinateIdSource::disabled()` |

### `crates/daemon/tests/admission_limits_tests.rs` (base: no `PeerAccount`, `first_request_timeout`, `try_acquire_account`)

| Test | Matrix | What kills a wrong implementation |
|---|---|---|
| `test_dal3_classification` | DAL3 | `Root` for 0, `Subordinate` inside a range and for `u32::MAX`, `Account(uid)` otherwise; quota keys |
| `test_dal3_subordinate_uids_share_one_permit` | DAL3 | six subordinate UIDs get one permit together, no reserve, and a real UID is still admitted |
| `test_dal3_uid_entry_points_keep_their_behaviour` | DAL3 | `try_acquire(uid)` / `try_acquire_auth_reserve(uid)` unchanged (C-10) |
| `test_dal5_first_request_window_applies_to_root_and_reserve_only` | DAL5 | 200 ms for root and the reserve, `None` for a regular unprivileged connection |

### `crates/daemon/tests/event_gate_tests.rs` (base: no module `soos_daemon::event_gate`)

| Test | Matrix | What kills a wrong implementation |
|---|---|---|
| `test_dal4_subordinate_uids_share_one_event_quota` | DAL4 | per-UID keys for subordinate UIDs |
| `test_dal7_unprivileged_self_report_needs_a_local_seat_session` | DAL7 | a capture without consulting the seat predicate |
| `test_dal7_unprivileged_peer_cannot_report_for_another_uid` | DAL7 | the ADR 2026-09-30 trust rule dropped |
| `test_dal8_root_flood_for_one_target_does_not_starve_another` | DAL8 | a root quota keyed on the peer UID or shared across services |
| `test_dal8_root_peer_needs_no_seat_session` | DAL8 | the seat predicate applied to root peers (greeter, `login`) |
| `test_dal8_service_table_is_bounded` | DAL8 | unbounded per-service limiters (`MAX_EVENT_SERVICES` + overflow) |
| `test_dal9_remote_login_services_never_capture` | DAL9 | `sshd` captures or consumes quota |
| `test_dal10_reason_records_the_sanitized_service` | DAL10 | raw, unbounded or empty service in the reason |

### `crates/daemon/tests/log_throttle_tests.rs` (base: no module `soos_daemon::log_throttle`)

| Test | Matrix | What kills a wrong implementation |
|---|---|---|
| `test_dal12_defaults` | DAL12 | window 10 s, burst 5 |
| `test_dal12_throttle_bounds_lines_and_reports_suppressed_count` | DAL12 | lines past the burst emitted, or the suppressed count lost |
| `test_dal12_zero_burst_never_emits_and_never_panics` | DAL12 | panic or emission with a zero burst |
| `test_dal12_malformed_connection_flood_gives_bounded_warn_lines` | DAL12 | per-connection `warn` lines of the dispatcher not routed through the throttle |

### `crates/daemon/tests/session_scope_tests.rs` (base: no `LogindSource::sessions_of_user`, `MAX_USER_RECORD_SIZE`, `select_seat_sessions`)

| Test | Matrix | What kills a wrong implementation |
|---|---|---|
| `test_dal13_foreign_session_flood_does_not_deny_the_screen_locker` | DAL13 | the whole-directory scan cap reached by 1100 foreign sessions (`LogindUnavailable`) |
| `test_dal13_foreign_session_flood_does_not_deny_the_desktop_terminal` | DAL13 | same on the user-manager path |
| `test_dal13_oversized_foreign_record_does_not_deny_the_target` | DAL13 | a foreign oversized record still read |
| `test_dal13_target_remote_session_still_refuses_the_user_manager_path` | DAL13 | the remote-session rule lost |
| `test_dal13_listed_record_without_uid_counts_as_possibly_remote` | DAL13 | a listed record without `UID=` treated as a local record of the target |
| `test_dal13_listed_foreign_record_never_grants` | DAL13 | a listed record of another UID granting |
| `test_dal13_vanished_listed_session_is_skipped` | DAL13 | a vanished listed record failing the whole read |
| `test_dal13_bad_user_records_fail_closed` | DAL13 | an oversized user record or too many IDs not failing closed |
| `test_dal13_missing_user_record_falls_back_to_the_full_scan` | DAL13 | a weakened policy on hosts without user records |
| `test_dal13_explicit_users_dir_override` | DAL13 | `with_users_dir` ignored |
| `test_dal14_presence_selects_seat_sessions_before_its_bound` | DAL14 | the bound applied to the whole `ListSessions` listing |
| `test_dal14_presence_seat_bound_still_applies` | DAL14 | `MAX_PRESENCE_SEAT_SESSIONS` dropped |

### `crates/daemon/tests/event_camera_order_tests.rs` (EVID-02 verifier fix note "check the camera before consuming quota"; added after the rebase)

| Test | Matrix | Red evidence |
|---|---|---|
| `test_dal15_events_without_a_camera_capture_consume_no_quota` | DAL15 | against the dispatcher that consults the gate before the camera: `left: 0, right: 2` — the four events sent while the camera was starved used the quota of 2 |

### `crates/daemon/tests/log_flood_tests.rs` (candid review of 2026-12-02, MAJOR finding on #521; added before the fix)

| Test | Matrix | Red evidence |
|---|---|---|
| `test_dal16_well_framed_invalid_request_flood_gives_bounded_lines` | DAL16 | against `af6edaf` (per-response `info` line, unthrottled stale-deadline, UID-mismatch and rate-limit `warn` lines): fails with hundreds of captured lines (one `Rendered authentication response` `INFO` plus one `WARN` per refused request) |

### `crates/evidence-store/tests/cap_headroom_tests.rs` (base: no `CapHeadroom`, `store_frame_snapshot_with_headroom`)

| Test | Matrix | What kills a wrong implementation |
|---|---|---|
| `test_dal11_fraction` | DAL11 | `cap / divisor`, zero divisor = `NONE` |
| `test_dal11_per_uid_headroom_is_kept_for_other_reasons` | DAL11 | the per-UID headroom not enforced, or a refusal consuming the quota |
| `test_dal11_global_headroom_is_kept_for_other_reasons` | DAL11 | the global headroom not enforced |
| `test_dal11_zero_headroom_matches_the_plain_write` | DAL11 | `store_frame_snapshot` behaviour changed (C-10) |

### `crates/pam/tests/request_before_conversation_tests.rs` (compiles on the base; assertion red)

| Test | Matrix | Red evidence |
|---|---|---|
| `test_dal6_request_reaches_the_daemon_before_the_conversation_callback` | DAL6 | against the base `ipc.rs` (callback before nonce and write): `the complete request must reach the daemon before the conversation returns` |
| `test_dal6_callback_is_not_called_when_the_daemon_is_absent` | DAL6 | passes on the base on purpose (GitHub #221 fail-quiet rule must survive the reorder) |

## Not Tested Locally

- The root first-frame window and the root event quota cannot be reached through a real socket by
  an unprivileged test run (plan evaluator F2): the dispatcher calls `first_request_timeout` and
  `EventGate::admit` verbatim, and DAL5 / DAL8 test those units with `peer_uid = 0`.
- The PAM Docker matrix (`./run_tests.sh`) is not run locally; CI runs it.
