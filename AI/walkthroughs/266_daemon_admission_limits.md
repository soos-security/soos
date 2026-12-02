# Walkthrough 266 — Account-Keyed Admission Limits and a First-Frame Deadline for Root Peers

- **Date**: 2026-12-02 (work started 2026-11-20 on base `3f7fbf5`, rebased onto `488bcf1`)
- **Issue**: GitHub #489 (security review 2026-11-10, batch 12; tracking #477), findings #514
  `DIPCC-01`, #558 `PAM-01`, #511 `DIPC-03`, #521 `DRUN-03`, #529 `EVID-02`, #640 `XDOS-01`; no
  backlog id — **Branch**: `fix/daemon-admission-limits`
- **Matrix criteria**: DAL1–DAL16
- **ADR**: 2026-11-20 "Account-Keyed Admission Limits, a First-Frame Deadline for Root Peers and
  Bounded Rejection Logging"
- **Spec / plan gate**: `AI/architect_spec_daemon_admission_limits.md`,
  `AI/plan_evaluator_report.md` (APPROVED)
- **Tester contract**: `AI/tester_contract_daemon_admission_limits.md`
- **Auditor constraints**: `AI/auditor_constraints_daemon_admission_limits.md` (CLEARED)

## 1. Context & Objectives

Attack chain CH-LOCAL-08: a second `soos`-group account blinds the daemon. Six findings:

- **#514**: a member with an `/etc/subuid` range runs processes under many kernel UIDs that keep
  group `soos`; each was a fresh "account" for the per-UID connection cap and the event quota,
  so one member could hold every unprivileged permit and fill the evidence store.
- **#558**: PAM called the application conversation ("Looking for face...") between `connect`
  and the request write; a setuid host whose terminal the invoker controls could keep admitted,
  empty root connections open for `connection_timeout` and pin the root permits.
- **#511 / #529**: unprivileged self-reports captured evidence without a session check; all
  root peers shared one quota; `sshd` failures photographed whoever sat at the PC; the evidence
  did not say which service failed.
- **#521**: two unthrottled `warn` lines per trivial connection let any `soos` process trigger
  journald's suppression of the daemon's security log.
- **#640**: the session scan cap (1024) was applied to the whole sessions directory, so another
  account holding about 1024 sessions switched off lock-screen face unlock, presence, terminal
  face sudo and the remote camera.

## 2. Architect Design

See the spec. Summary: `PeerAccount { Root, Account(uid), Subordinate }` classified once per
connection from a cached, bounded `/etc/subuid` reader; a subordinate bucket of one regular
permit; `first_request_timeout` (200 ms for root and the reserve); the PAM reorder;
`EventGate` (remote services, trust rule, per-account and per-service/target quotas, seat
check, sanitized reason); `CapHeadroom` in the evidence store; `LogThrottle`; and
`LogindSource::sessions_of_user` reading `/run/systemd/users/<uid>`.

The finding's own fix for #514 (permits only for UIDs owning a logind session) was not taken,
following the verifier caveat: user services with linger and `soos-admin` over SSH own no
session. The verifier's alternative (subordinate ranges as one bucket) was implemented.

## 3. Plan Evaluation

APPROVED with four minor findings, all handled: F1/F3 (an owner UID inside a range is
bucketed; NSS-only ranges are not read) are ADR residuals; F2 (root-only paths tested through
pure units) is kept by calling the units verbatim from the dispatcher; F4 (new evidence reason)
is documented in `Docs/DAEMON.md`, `Docs/IPC_PROTOCOL.md` and `Docs/EVIDENCE_STORE_CRATE.md`.

## 4. Tester Contract

42 tests in 9 new files (table in the contract file; DAL16 added after the first candid review). No existing test was modified. DAL6 is
assertion-red on the base; DAL15 is assertion-red against the dispatcher that consulted the gate
before the camera; the other suites fail on the specified, missing API only.

## 5. Auditor Constraints

C-1 to C-10: panic freedom (poisoned mutexes recovered), bounded reads (`/etc/subuid` 64 KiB,
user record 16 KiB, at most 1024 ranges and listed IDs, more is an error), bounded tables
(16 service limiters plus one overflow), fail closed on every new error path, a value-free
`warn` once per file change, no sensitive data in logs (the raw service is never logged), PAM
write bounded by the same `ExchangeDeadline` with no new blocking call, no `unsafe`, and the
old entry points (`try_acquire`, `try_acquire_auth_reserve`, `store_frame_snapshot`,
`LogindSource` implementors) unchanged.

## 6. Implementation

- `crates/daemon/src/subordinate_ids.rs` (new): parser and cached source.
- `crates/daemon/src/limits.rs`: `PeerAccount`, `SUBORDINATE_BUCKET_*`,
  `ROOT_FIRST_REQUEST_TIMEOUT_MS`, `first_request_timeout`, `try_acquire_account`,
  `try_acquire_auth_reserve_account`; the permit records its map key.
- `crates/daemon/src/event_gate.rs` (new) and `crates/daemon/src/log_throttle.rs` (new).
- `crates/daemon/src/dispatcher.rs`: classification before admission; first-frame window on the
  first request only; `handle_event` checks the camera (evidence enabled) before the gate, then
  the gate, then seals with headroom; every client-attributable rejection line through
  `log_rejection`; `serve_connection` is the accept loop's entry point (`shutdown.rs`);
  `read_client_frame` logs its rejection at `debug`.
- `crates/daemon/src/session_policy.rs`: `sessions_of_user` (default: `sessions()`),
  `SystemLogind` reads the target's user record; the user-manager rule now treats any record
  without `UID=` as possibly remote (logind always writes it), as DAL13 requires.
- `crates/daemon/src/presence/logind.rs`: `select_seat_sessions`.
- `crates/evidence-store/src/store.rs`: `CapHeadroom`, `store_frame_snapshot_with_headroom`.
- `crates/pam/src/ipc.rs`: nonce, encode, write, then `on_connected`, then read.

Resumed after the rebase onto `488bcf1` (batches 1, 2, 3, 4, 6, 7, 10, 11, 15 merged): no code
conflict; batch 11's account binding and batch 15's unit sandboxing do not touch these paths
(`/etc/subuid` and `/run/systemd/users` stay readable under `ProtectSystem=strict` and the
unit's `InaccessiblePaths`). Changes after the rebase: the DAL13 user-manager rule, the
camera-before-quota order (verifier note of #529, with DAL15), the "no camera capture" line
moved under the throttle (it now runs before the quota), and two clippy fixes.
The existing contract `soos-invariants::remote_security_hardening_contract::test_rsh_s3_reserve_constants_and_dispatch`
pins the admission and reserve read shape, so the dispatcher keeps it: a subordinate peer goes
through `try_acquire_account(Subordinate)`, every other peer through the unchanged
`try_acquire(uid)` then, after `PerUidCap` only, `try_acquire_auth_reserve(uid)` (the same
accounting as `PeerAccount::of_uid`); the reserve's first frame is still read under
`timeout(Duration::from_millis(AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS), read_client_frame(..))`,
and the root window under `timeout(window, ..)` with `window` from `first_request_timeout`.

Fix-design caveats checked: #558 "session-policy denials of a foreign target must not count
towards the target's rate limit" holds (the session policy runs before the attempt reservation
in `handle_request`); #511 "rotating root targets" is bounded by the global evidence cap less
the headroom (ADR residual); #521 "never aggregate security lines" holds (only rejection and other
non-outcome lines use the throttle).

## 7. Candid Review

First review (2026-12-02): CHANGES_REQUESTED. MAJOR: #521 was not closed, since every rendered
response still logged an unthrottled `info` line and the stale-deadline, UID-mismatch and
per-UID rate-limit `warn` lines were unthrottled, so one-shot connections of well-framed invalid
requests could still reach journald's per-service limit. Two MINOR: `/etc/subuid` I/O on Tokio
workers and the sessions scan under the `event_gate` mutex; one MINOR residual (`SESSIONS=`
race); one suggestion (`Closes #558` in a commit message). The owner decided to fix it in code.

Follow-up (TDD): `log_flood_tests::test_dal16_*` was written first and failed against `af6edaf`
with hundreds of lines. Fix: every request-path line a peer can cause without a reserved attempt
of an enrolled account goes through `log_rejection` (UID mismatch, local-session refusal, stale
deadline, foreign or re-bound template, rate limit, "not enrolled", store error, missing
pipeline, request and lifetime caps, write timeout, preview refusals); "Rendered authentication
response" is `debug`; new never-throttled outcome lines for a reserved attempt that reached no
consensus or was aborted keep the verdict visible at `info`. A per-UID connection-rate bound was
considered and not taken (ADR). `SubordinateIdSource` publishes its last ranges and the
dispatcher examines `/etc/subuid` on the blocking pool at most once per second; the event seat
check runs on the blocking pool after the gate mutex is released. The `SESSIONS=` window is an
ADR residual. The commit message now says `Refs #558`. A fresh independent review rewrites
`AI/candid_review_report.md`.

## 8. Verification Results

Scoped gates (`CARGO_TARGET_DIR` dedicated to this branch):

- `cargo fmt --all --check`: clean.
- `cargo clippy -p soos-daemon -p soos-evidence-store -p soos-pam --all-targets --all-features -- -D warnings`: clean.
- `cargo test -p soos-daemon -p soos-evidence-store -p soos-pam --all-features`: green.
- `cargo test -p soos-invariants`: green.
- PAM Docker matrix: not run locally (CI).

## 9. Known Limitations / Follow-ups

- NSS-served subordinate ranges (`subid:`) are not read; an administrator range covering a
  regular account's own UID buckets that account.
- Three distinct `soos` accounts can still fill the unprivileged capacity (by design).
- PAM-01 deeper part: a per-real-UID or per-session cap on root peers is deferred.
- The rejection throttle is dispatcher-wide; a flood also hides other peers' rejection lines
  (counted in `suppressed`). Bound: at most 5 lines per 10 s (15 per 30 s journald window) from
  any flood; outcome lines are bounded by the attempt and event quotas.
- `log_level = debug` re-enables the per-response line (operator choice, outside the bound).
- The user-manager rule trusts `SESSIONS=`; the short window before logind lists a new session
  in the user record is documented, not fixed (a full scan would reintroduce #640).
