# Walkthrough 370 — Deterministic web-session lifetimes in the passkey harness

- **Date**: 2026-12-12
- **Issue**: GitHub #769 "flaky `test_rmc_funnel_sessions_expire_and_logout` under load" — **Branch**:
  `test/remote-funnel-session-flake`
- **Owner decisions**: no section for #769 in the decisions of 2026-12-10; decided under the owner's standing
  instruction (the fix the issue recommends, smallest change, no production behaviour change).
- **ADR**: 2026-12-12 "Injectable Web-Session Clock for Deterministic Lifetime Tests"
- **Matrix criteria**: WSCK1–WSCK3

## 1. Symptom

`crates/remote/tests/auth_server_tests.rs::test_rmc_funnel_sessions_expire_and_logout` failed at its first
boundary check ("15 min - 1 ms": `403` instead of `200`) about 8 times in 60 runs of the test binary, on
`main` and on branches that did not touch the test or its harness.

## 2. Root cause

The harness freezes the tokio clock and injects the Unix clock, but the server read web-session time from
`websession::suspend_aware_now()` (GitHub #610): the tokio `Instant` plus `CLOCK_BOOTTIME - CLOCK_MONOTONIC`,
kept in a process-wide maximum that never decreases. The two kernel clocks are read one after the other and
truncated to milliseconds, so on a machine that has suspended at least once the difference reads `S` or `S + 1`
(measured on the owner's laptop: 1302 and 1303 ms over 200,000 samples). When the reading at the session's
creation is `S` and a later one is `S + 1`, the maximum moves and every session ages 1 ms that the test never
advanced: the exact "15 min - 1 ms" boundary becomes "15 min". Load does not cause the race; it only changes
how often consecutive readings straddle a millisecond. A CI runner that never suspended reads a constant 0, which
is why the flake was seen locally.

## 3. Change

- `crates/remote/src/server.rs`: `SessionClock` type and `ServerState::with_session_clock` test hook (field
  `session_clock: Option<SessionClock>`, `None` in `ServerState::new`). The two session validations and the
  session creation read `session_time(crate::websession::suspend_aware_now())`, which returns the production
  suspend-aware reading unless a hook is set. Production behaviour is unchanged.
- `crates/remote/tests/common/harness.rs` (setup only): `Harness::start_with` pins the session clock to
  `TestClock::session_now` (the paused tokio clock plus `TestClock::session_shift_ms`), and
  `Harness::shift_session_clock_ms` moves the session clock alone. The shift lives in `TestClock` so the test
  files that build `Harness` literally with their own `ServerState` compile unchanged.
- No existing assertion changed. `websession_suspend_tests::test_runl04_server_uses_the_suspend_aware_clock`
  still finds the suspend-aware clock at every site.

## 4. Tests (written first, red before the hook existed: `with_session_clock` did not compile)

- `auth_server_tests::test_wsck_session_lifetimes_follow_the_injected_session_clock` (WSCK1).
- `auth_server_tests::test_wsck_idle_boundary_is_stable_across_many_checks` (WSCK2).
- `soos-invariants::remote_passkey_contract::test_wsck3_session_clock_hook_is_test_only_and_wired_in_the_harness`
  (WSCK3).

Evidence on the owner's laptop (same build, test binary run directly):

| Harness | `test_rmc_funnel_sessions_expire_and_logout` | WSCK2 | whole `auth_server_tests` binary |
|---|---|---|---|
| without the hook | 8 failures in 60 | 5 failures in 40 | – |
| with the hook | 0 in 100 | – | 0 in 100 |

## 5. Combination with #749 (grouped branch `fix/remote-sessions-batch`)

`sessions revoke-all` (#749) counted the live sessions with its own `suspend_aware_now()` reading, which
bypassed the hook and broke WSCK3 once both changes met. `take_owner_revocation` now takes the instant of
the validation it precedes: `validate_session` and `session_still_valid` read the session clock once and
use it for both the revocation count and the validation. At start-up the store is still empty (no
connection accepted yet), so the instant there cannot change the zero count and the session clock is not
read. WSCK3 holds unchanged: three wrapped readings, none bypassing the hook.

## 6. Not done

- Hysteresis on the suspend offset in `suspend_aware_now`: it would under-count short suspends in production
  (fail-open) and still tie tests to the host's kernel clocks.
- Other harnesses that build their own `ServerState` only check expiry after a full idle period, which the
  offset cannot break (it only makes sessions older); they keep the production clock.
- `test_rlc_view_end_conditions` (load-only flake) is unrelated: it opens no web session.
