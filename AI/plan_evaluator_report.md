# Plan Evaluation Report
- **Date**: 2026-11-20
- **Issue**: Security review 2026-11-10, batch 12 — account-keyed admission limits and a first-frame deadline for root peers (GitHub #489; findings #514, #558, #511, #521, #529, #640; no `AI/BACKLOG.md` id)
- **Branch**: `fix/daemon-admission-limits`
- **Base commit**: `3f7fbf5`
- **Spec**: `AI/architect_spec_daemon_admission_limits.md`

## 1. Coverage Matrix

| Acceptance line (issue regression test or fix line) | Spec element | Status |
|---|---|---|
| #514: six session-less (subordinate) UIDs do not keep a real UID out | §2 bucket of one, DAL3 | Covered |
| #514: subordinate UIDs cannot fill the evidence store | §2 shared quota key (DAL4) + §4 seat gate (DAL7) + headroom (DAL11) | Covered |
| #558: request frame reaches the daemon before a slow conversation callback | §3 PAM reorder, DAL6 | Covered |
| #558: idle root connections closed within a short first-frame window | §3 `first_request_timeout`, DAL5 | Covered (pure function; see F2) |
| #511 (a): unprivileged self-report without a local seat session stores nothing | §4 step 4, DAL7 | Covered |
| #511 (b) / #529: a root flood for one target does not starve another target | §4 step 3, DAL8 | Covered |
| #529: `sshd` events never capture | §4 step 1, DAL9 | Covered |
| #529: evidence records the originating service | §4 reason `PasswordFailed:<service>`, DAL10 | Covered |
| Batch "evidence quotas per reason" | §4 `CapHeadroom`, DAL11 | Covered |
| #521: bounded `warn` lines for a malformed-connection flood | §5, DAL12 | Covered |
| #640: 1100 foreign sessions (+ `.ref`) and a 5000-byte foreign record do not deny the target | §6, DAL13 | Covered |
| #640: presence does not skip with `too_many_sessions` for 1100 foreign sessions | §6 `select_seat_sessions`, DAL14 | Covered |
| #558 deeper: per-real-UID root cap | §9 deferred with rationale | Deferred (accepted) |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Unprivileged permits = capacity - root reserve | `crates/daemon/src/limits.rs` `new` | `8 - 2 = 6` | Yes |
| Auth reserve first-frame window | `limits.rs` `AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS` | 200 ms | Yes |
| Root first read bounded only by `connection_timeout` | `dispatcher.rs` `read_and_process` | only `AuthReserve` gets the short window | Yes |
| Default connection timeout | `config.rs` `DEFAULT_CONNECTION_TIMEOUT_MS` | 2500 ms | Yes |
| PAM callback before nonce and write | `crates/pam/src/ipc.rs` `authenticate_before_with_progress` | connect, `on_connected()`, nonce, write | Yes |
| Event quota key | `dispatcher.rs` `event_within_quota(peer_uid)` | peer UID only | Yes |
| Event limiter eviction | `crates/policy/src/rate_limit.rs` `check_and_record` | LRU eviction at capacity | Yes |
| Evidence caps | `crates/evidence-store/src/config.rs` | 10 per UID, 100 total | Yes |
| Evidence reason consumers | `grep` over `crates/` | only tests compare `PadFailed`; no consumer parses `PasswordFailed` | Yes |
| Session scan cap before name filter | `session_policy.rs` `collect_session_records` | index checked before `is_valid_session_id` | Yes |
| Presence pre-filter cap | `presence/logind.rs` `seat_sessions` | `sessions.len() > MAX_SCANNED_SESSIONS` before the seat filter | Yes |
| Log macros must not name `password`/`frame`/`image` | `crates/daemon/tests/logging_audit_test.rs` | line-level keyword scan | Yes (constraint for the developer) |
| Existing `SystemLogind` tests use temp dirs without a users directory | `session_policy_tests.rs`, `session_followups_tests.rs` | expect the full-scan results | Yes: the spec falls back to the full scan when the user record is absent |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario considered: an administrator gives a regular account a subordinate range that
  covers its own UID; that account is then bucketed with subordinate UIDs (one connection) and
  loses face unlock while a preview client is open.
- Result: FINDING (minor, F1). Documented residual; shadow's defaults (`SUB_UID_MIN` 100000) never
  produce it.
- Failure scenario considered: subordinate ranges served by NSS (`subid: sss`) are invisible to
  the parser, so DIPCC-01 stays open on such hosts.
- Result: FINDING (minor, F3). Documented residual in the ADR.

### Pillar 2 — PAM deadline & concurrency
- Failure scenario considered: the reorder makes the callback run after a write that already
  consumed most of the budget; the read still uses the same `ExchangeDeadline`, so the total stays
  bounded by the clamped `timeout_ms`. A write failure now suppresses the "Looking for face"
  message, which matches #221 (announce only a lookup that can happen).
- Result: PASS.
- Failure scenario considered: a root client other than PAM connects and writes after more than
  200 ms (for example a GUI started as root that connects early). The GUI, `soos-admin` and the
  PAM event path all write right after `connect`; a slow client is closed and reconnects.
- Result: PASS.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario considered: the new user-record reader returns an empty list for an oversized
  or malformed record, turning an error into "no session" — that would still deny (fail closed),
  but the spec requires `LogindError` (denial `logind_unavailable`) for oversized records and
  more than `MAX_SCANNED_SESSIONS` IDs.
- Result: PASS.
- Failure scenario considered: the full-scan fallback when the user record is absent lets the
  attacker force the old path. The record is written by logind for every user that owns a session,
  so its absence means the target owns no session and is denied anyway.
- Result: PASS.

### Pillar 4 — Dependencies
- No new crate. Result: PASS.

### Pillar 5 — Data confidentiality
- Failure scenario considered: the service name embedded in the evidence reason carries
  attacker-chosen bytes. It comes from a root PAM process or from the reporting user itself, is
  reduced to `[A-Za-z0-9._-]`, bounded to 64 bytes and only stored inside the encrypted record.
- Result: PASS.

### Pillar 6 — Test integrity
- Failure scenario considered: tests run unprivileged, so the root first-frame window and the
  root event quota cannot be reached through a real socket.
- Result: FINDING (minor, F2). The spec routes both decisions through pure units
  (`first_request_timeout`, `EventGate`) that the dispatcher calls verbatim; DAL5 and DAL8 test
  those units with `peer_uid = 0`. No existing test is modified.

## 4. Findings
- **[MINOR] F1** Owner UID inside a subordinate range is bucketed — record as residual in the ADR.
- **[MINOR] F2** Root-only paths are tested through pure units, not sockets — keep the dispatcher
  wiring a one-line call into those units so the unit tests cover the decision.
- **[MINOR] F3** NSS-provided subordinate ranges are not read — record as residual.
- **[MINOR] F4** The `PasswordFailed` evidence reason becomes `PasswordFailed:<service>`; document
  it in `Docs/DAEMON.md` §1.4.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
