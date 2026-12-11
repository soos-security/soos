# Walkthrough 352 — Opt-in dead-man rule arms lost mode

- **Date**: 2026-12-11
- **Issue**: GitHub #486 (security review 2026-11-10, remediation batch 9, tracking #477), finding #570 `PPHY-02` — **Branch**: `fix/daemon-pam-service-scope`
- **Decisions**: owner batch 9 decisions of 2026-12-02 (lost mode wanted, per-feature choices kept with the owner); remaining open choices delegated to the agent (follow the issue's recommendation, safest option); ADR 2026-12-11 "Opt-In Dead-Man Rule Arms Lost Mode"
- **Matrix criteria**: DMR1–DMR17

## 1. Context

Six of the seven findings of batch 9 were closed by PRs #674, #689 and #703. #570 (`PPHY-02`, no lost mode for a
stolen, locked PC) was partly shipped: the daemon latch `/run/soos/lost-mode`, its two enforcement points (face `Auth`
and presence), `soos-admin lost-mode status|arm|clear` and the companion route `POST /api/lost-mode`. Two items were
left: the review's "deeper" fix, an **opt-in local dead-man rule** (face and presence off after a long period without
the owner), recorded as an open owner decision, and an Android lost-mode action.

The owner delegated the open choices of #486 to the agent with the rule "follow the issue's recommendation, pick the
safest option". This walkthrough delivers the dead-man rule exactly as the review recommends: opt-in, keyed on a
signal a thief cannot reset, never on network state.

## 2. Change

- `crates/daemon/src/dead_man.rs` (new): `DeadManRule` over a `LostMode` latch and a window. `enforce()` arms the
  latch when more than the window has passed on `CLOCK_BOOTTIME` since the last success and returns whether the latch
  is engaged; `record_success()` restarts the countdown. The last success is mirrored to
  `<runtime dir>/dead-man-stamp` (atomic temporary file plus rename, `0640`) so a daemon restart resumes the
  countdown. An unusable stamp counts from boot (fail closed); a future stamp is clamped to now; a clock failure arms
  and records nothing. `dead_man_expired` is the pure predicate (unit and property tests).
- `crates/daemon/src/config.rs`: new `[lost_mode]` table, `auto_arm_after_hours` (`0` = off, the default;
  `1..=8760`; anything else is a hard config error naming the key); registered in the known-key schema.
- `crates/daemon/src/dispatcher.rs`: `with_dead_man_rule`; step 6e evaluates the rule before the latch check, so the
  request that finds the window expired is refused (`Unavailable`/`PolicyRefused`); a face `Allow` and a root peer's
  `PasswordSucceeded` record a success (an unprivileged peer's event stays ignored, the #507 trust rule).
- `crates/daemon/src/presence/worker.rs`: `with_dead_man_rule`; both kill-switch checks of a tick also evaluate the
  rule (`stop_engaged`), and a presence unlock records a success.
- `crates/daemon/src/main.rs`: builds one rule when the table enables it and shares it with the dispatcher and the
  presence worker.
- `Docs/DAEMON.md`: the `[lost_mode]` table and the presence stop condition.

## 3. Tests (written first, red before the implementation)

- `crates/daemon/tests/dead_man_rule_tests.rs`: configuration (DMR1–DMR4) and the rule with an injected boot clock
  (DMR5–DMR12).
- `crates/daemon/tests/face_service_scope_tests.rs`: DMR13–DMR15 through the dispatcher (the shared fixture gained an
  optional rule parameter; the existing tests are unchanged).
- `crates/daemon/tests/dead_man_presence_tests.rs`: DMR16–DMR17 through the presence worker.

## 4. What remains

- #570: the native Android app has no lost-mode action (the web page and the HTTP API have one). That code lives in the
  companion and Android tree and is left for a separate change.
- With the rule enabled, a password typed at a screen locker that runs as the user does not reset the countdown (the
  daemon only trusts root PAM peers); this is the fail-closed direction and is documented.
