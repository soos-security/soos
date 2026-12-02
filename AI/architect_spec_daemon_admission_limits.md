# Architect Spec: Account-Keyed Admission Limits and a First-Frame Deadline for Root Peers

Security review 2026-11-10, remediation batch 12 (GitHub #489, tracking #477), branch
`fix/daemon-admission-limits`. No backlog id: the branch is not registered in
`scripts/sync_issue.py`; the PR carries `Closes` lines for the finding issues.

Attack chain defused: CH-LOCAL-08 (a second `soos`-group account blinds the daemon: face DoS on
user-level lockers, log and evidence suppression).

## 1. Findings and Scope

| Finding | Issue | Severity | Decision |
|---|---|---|---|
| DIPCC-01 | #514 | MEDIUM | Fix: subordinate UIDs (`/etc/subuid` ranges) share one admission bucket of one permit and one event quota key. |
| PAM-01 | #558 | MEDIUM | Fix: PAM writes the whole request before the conversation; root peers get a 200 ms first-frame deadline. Per-real-UID cap of root peers deferred (§9). |
| DIPC-03 | #511 | LOW | Fix: unprivileged self-reports need a local seat session before any capture; root-peer quota keyed per PAM service and target UID. |
| DRUN-03 | #521 | LOW | Fix: client-attributable connection rejection warnings go through one bounded log throttle. |
| EVID-02 | #529 | LOW | Fix: remote-login services never capture; the service is recorded in the evidence reason; `PasswordFailed` leaves a headroom of both daily caps to other reasons. |
| XDOS-01 | #640 | LOW | Fix: the same-UID and user-manager session checks read only the target's sessions (`/run/systemd/users/<uid>`); presence filters seat sessions before its bound. |

No finding depends on the out-of-scope batches 8 (#485), 9 (#486) or 16 (#493).

## 2. Subordinate UIDs (DIPCC-01, #514)

New module `crates/daemon/src/subordinate_ids.rs`:

- `DEFAULT_SUBUID_PATH = "/etc/subuid"`, `MAX_SUBUID_FILE_BYTES = 65_536`,
  `MAX_SUBORDINATE_RANGES = 1024`.
- `SubordinateIdRanges::parse(&str) -> Result<Self, SubordinateIdError>`: lines
  `owner:start:count`; blank and `#` lines ignored; a malformed line or `count == 0` is skipped
  (shadow ignores them too); more than `MAX_SUBORDINATE_RANGES` ranges is an error.
  `contains(uid)` is `start <= uid < start + count` computed in `u64`; UID 0 is never subordinate.
- `SubordinateIdSource::new(path)`: `current() -> Arc<SubordinateIdRanges>`. One `stat` per call;
  the file is re-read only when `(dev, ino, len, mtime)` changed; a missing file is the empty
  set; an unreadable, oversized or invalid file keeps the last good set (empty at start) and logs
  one `warn` per file change. `SubordinateIdSource::disabled()` always returns the empty set.

`crates/daemon/src/limits.rs`:

- `PeerAccount { Root, Account(u32), Subordinate }`, `PeerAccount::classify(peer_uid, &ranges)`:
  `0` is `Root`; a UID inside a range, or `u32::MAX` (never a valid UID), is `Subordinate`;
  anything else `Account(uid)`. `quota_key()` is the UID, `SUBORDINATE_BUCKET_KEY = u32::MAX` for
  `Subordinate`, `0` for `Root`.
- `SUBORDINATE_BUCKET_CONNECTIONS = 1`: all subordinate UIDs together hold at most one
  connection (regular permit only; they never get the auth reserve). They still count against the
  unprivileged capacity.
- `PeerConnectionLimiter::try_acquire_account(PeerAccount)` and
  `try_acquire_auth_reserve_account(PeerAccount)`. The existing `try_acquire(uid)` /
  `try_acquire_auth_reserve(uid)` keep their exact behaviour (`Root` for 0, `Account(uid)`
  otherwise). The permit records its key for release.

Dispatcher: field `subordinate_ids: SubordinateIdSource` (default `DEFAULT_SUBUID_PATH`), builder
`with_subordinate_id_source`. `handle_connection` classifies the peer once, before admission,
and uses the same `PeerAccount` for the event quota.

Residual (documented): subordinate ranges served only through NSS (`subid:` in
`nsswitch.conf`) are not read; three distinct `soos` accounts can still fill the unprivileged
capacity by design (ADR 2026-09-30 "Per-Peer Connection Admission").

## 3. First-Frame Deadline for Root Peers (PAM-01, #558)

- `crates/pam/src/ipc.rs`: `authenticate_before_with_progress` generates the nonce, encodes and
  writes the complete `Auth` request, then calls `on_connected`, then reads the response. The
  callback still runs only after a successful connect (and now a successful write), so the #221
  fail-quiet rule holds; time spent in it is still deducted from the same deadline.
- `crates/daemon/src/limits.rs`: `ROOT_FIRST_REQUEST_TIMEOUT_MS = 200` and the pure
  `first_request_timeout(peer_uid, admission) -> Option<Duration>`: `Some(200 ms)` for root peers
  and for the auth-reserved permit (unchanged), `None` otherwise.
- `ConnectionDispatcher::handle_connection` applies that window to the **first** request of the
  connection only (nested in `connection_timeout`); later requests on a persistent root connection
  keep `connection_timeout`. Expiry closes the connection unanswered (same as the reserve).

## 4. Event Admission (DIPC-03 #511, EVID-02 #529)

New module `crates/daemon/src/event_gate.rs`, pure except for the injected seat predicate:

- `REMOTE_LOGIN_SERVICES = ["sshd", "dropbear", "cockpit", "xrdp-sesman", "remote"]`
  (exact, ASCII case-insensitive match).
- `MAX_EVENT_SERVICES = 16` per-service root limiters, plus one shared overflow limiter.
- `EventDrop { RemoteService, ForeignUid, QuotaExceeded, NoLocalSeatSession }`,
  `EventCapture { target_uid, reason }`.
- `EventGate::new(&PeerLimitsConfig)` and
  `EventGate::admit(peer: PeerAccount, peer_uid, &Event, now_ns, has_local_seat_session) ->
  Result<EventCapture, EventDrop>`, in order:
  1. remote-login service: drop, no quota consumed;
  2. unprivileged peer claiming another UID: drop (unchanged rule of ADR 2026-09-30);
  3. quota: root peer counted in the limiter of its service, keyed on the target UID;
     unprivileged peer counted in one limiter keyed on `PeerAccount::quota_key()`;
  4. unprivileged peer: `has_local_seat_session(peer_uid)` must hold;
  5. capture with `reason = password_failed_evidence_reason(service)` =
     `PasswordFailed:<service>` (service reduced to `[A-Za-z0-9._-]`, at most 64 bytes,
     `unknown` when empty).
- The dispatcher passes `SessionValidator::has_local_seat_session` as the predicate.

Evidence store (`crates/evidence-store/src/store.rs`): `CapHeadroom { per_uid, total }` and
`store_frame_snapshot_with_headroom(..)`: the write is refused (same `DailyCapExceeded` /
`GlobalDailyCapExceeded` errors) when it would use one of the last `headroom` slots of either cap.
`store_frame_snapshot` is unchanged (zero headroom). The daemon uses
`CapHeadroom::fraction(per_uid_cap, total_cap, EVIDENCE_HEADROOM_DIVISOR = 5)` for
`PasswordFailed` captures (defaults: the last 2 per-UID and the last 20 global slots stay for
`PadFailed`), and no headroom for `PadFailed`.

## 5. Log Throttle (DRUN-03, #521)

New module `crates/daemon/src/log_throttle.rs`: `LogThrottle::new(window, burst)`,
`permit_at(Instant) -> LogPermit { Emit { suppressed }, Suppress }`; `permit()` uses
`Instant::now()`. Defaults `REJECTION_LOG_WINDOW_MS = 10_000`, `REJECTION_LOG_BURST = 5`. The
dispatcher owns one throttle (builder `with_rejection_log_throttle`) for every client-attributable
connection rejection line: admission refusal, first-frame timeout, idle timeout before the first
request, malformed frame, non-`Auth` message on the reserve, wire validation failure, event drops,
and the accept loop's "Connection handler finished with error" (now
`ConnectionDispatcher::serve_connection`). An emitted line carries `suppressed` when earlier
lines were dropped. `read_client_frame` logs at `debug`. Security outcome lines (verdicts, spoof,
evidence, presence, session-policy refusals) are never throttled.

## 6. Session Scan Scope (XDOS-01, #640)

`crates/daemon/src/session_policy.rs`:

- `LogindSource::sessions_of_user(uid)` with default `self.sessions()` (mocks unchanged).
- `SystemLogind` derives `users_dir = <parent>/users` when `sessions_dir` ends in `sessions`
  (`with_users_dir` overrides). `sessions_of_user` reads `<users_dir>/<uid>` bounded by
  `MAX_USER_RECORD_SIZE = 16 KiB`, takes the `SESSIONS=` list (at most `MAX_SCANNED_SESSIONS`
  valid IDs, more fails closed) and reads only those records; a listed record that vanished is
  skipped, any other error fails closed. When the user record does not exist the full scan is used
  (previous behaviour, so a system without the record is not weakened).
- `authorize_same_uid_peer` and `check_user_manager_records` call `sessions_of_user(target)`.
  The "record without UID counts as possibly remote" rule is kept for the records read.

Presence (`crates/daemon/src/presence/logind.rs`): pure `select_seat_sessions(listing)` keeps
seat-attached entries with a valid ID first, then applies `MAX_PRESENCE_SEAT_SESSIONS`; the
pre-filter `MAX_SCANNED_SESSIONS` check on the whole listing is removed (the listing is already
decoded and logind bounds it by `SessionsMax`).

## 7. Acceptance Map (matrix rows DAL1-DAL16)

| Row | Acceptance | Test |
|---|---|---|
| DAL1 | `/etc/subuid` parsing, bounds and membership | `subordinate_ids_tests::test_dal1_*` |
| DAL2 | source caching, missing file, last-good on invalid file | `subordinate_ids_tests::test_dal2_*` |
| DAL3 | six subordinate UIDs never keep a real account's connection out; bucket of one | `peer_limits_tests` `admission_limits::test_dal3_*` |
| DAL4 | subordinate UIDs share one event quota key | `event_gate_tests::test_dal4_*` |
| DAL5 | root and reserve first-frame window, none for other peers | `admission_limits::test_dal5_*` |
| DAL6 | PAM request reaches the daemon before the conversation callback | `pam_soos request_before_conversation_tests::test_dal6_*` |
| DAL7 | unprivileged self-report without a local seat session captures nothing | `event_gate_tests::test_dal7_*` |
| DAL8 | root quota per service and target: one flood does not starve another target or service | `event_gate_tests::test_dal8_*` |
| DAL9 | remote-login services never capture and consume no quota | `event_gate_tests::test_dal9_*` |
| DAL10 | evidence reason carries a sanitized service | `event_gate_tests::test_dal10_*` |
| DAL11 | `PasswordFailed` headroom keeps the last slots of both caps for other reasons | `soos-evidence-store` `cap_headroom_tests::test_dal11_*` |
| DAL12 | log throttle bounds rejection warnings and reports the suppressed count | `log_throttle_tests::test_dal12_*` |
| DAL13 | 1100 foreign sessions (and an oversized foreign record) do not deny the target | `session_scope_tests::test_dal13_*` |
| DAL14 | presence keeps the owner's seat session among 1100 seatless sessions | `session_scope_tests::test_dal14_*` |
| DAL15 | with evidence enabled, events without a camera capture consume no quota (added after the rebase, #529 verifier note) | `event_camera_order_tests::test_dal15_*` |
| DAL16 | well-framed refused requests over one-shot connections give a bounded number of lines at every default level; outcome lines never throttled (added after the candid review of 2026-12-02) | `log_flood_tests::test_dal16_*` |

## 8. Invariants Touched

- Fail closed on every error path is kept (no new `Allow` path; events only add drop reasons).
- No `unwrap`/`expect`/`panic` in production code; all file reads bounded; all tables bounded
  (`MAX_SUBORDINATE_RANGES`, `MAX_EVENT_SERVICES` x `EVENT_RATE_MAX_TRACKED_UIDS`).
- No sensitive data logged; the evidence reason holds only a sanitized PAM service name.
- PAM: no new blocking operation; the write moves before the callback inside the same deadline.

## 9. Deferred, With Rationale

- PAM-01 deeper part: a per-real-UID (or per-originating-session) cap on root peers (reading
  `/proc/<pid>/status`). After the reorder a stalled root connection needs a `SIGSTOP` race
  between `connect` and `write` and is closed after 200 ms instead of 2.5 s, so pinning all eight
  permits requires winning that race about forty times per second; tracked as a residual in the
  ADR.
- DIPCC-01 deeper part: refusing peers outside `login.defs` `UID_MIN..UID_MAX` or without a
  passwd entry (NSS lookups in the admission path; LDAP/SSSD accounts would regress).
