# Auditor Constraints: Daemon Admission Limits (Security Review 2026-11-10, Batch 12)

Spec: `AI/architect_spec_daemon_admission_limits.md`. Tests: `subordinate_ids_tests`,
`admission_limits_tests`, `event_gate_tests`, `log_throttle_tests`, `session_scope_tests`
(`soos-daemon`), `cap_headroom_tests` (`soos-evidence-store`),
`request_before_conversation_tests` (`soos-pam`). Red phase: DAL6 fails on its assertion; the
other suites fail on the specified, not yet existing API only.

## Constraints

1. **C-1 Panic freedom.** No `unwrap`, `expect`, `panic!`, unchecked indexing or unchecked
   arithmetic in the new production code (`subordinate_ids.rs`, `event_gate.rs`,
   `log_throttle.rs`, the limiter, the session reader, the PAM reorder). Poisoned mutexes are
   recovered with `PoisonError::into_inner` (plain counters only).
2. **C-2 Bounded I/O.** `/etc/subuid` is read with a `take(MAX_SUBUID_FILE_BYTES)` bound and
   refused when it reaches the bound; the user record with `MAX_USER_RECORD_SIZE`; session records
   keep `MAX_SESSION_RECORD_SIZE`. At most `MAX_SCANNED_SESSIONS` listed IDs and
   `MAX_SUBORDINATE_RANGES` ranges are accepted; more is an error, never a truncation.
3. **C-3 Bounded tables.** The event gate holds at most `MAX_EVENT_SERVICES` per-service
   limiters plus one overflow limiter, each bounded by `EVENT_RATE_MAX_TRACKED_UIDS`; the limiter
   map keys are bounded by the global capacity as before (the subordinate bucket is one key).
4. **C-4 Fail closed.** Every new error path denies: an unreadable or oversized user record is
   `LogindUnavailable`; an event the gate cannot place is dropped; the evidence headroom refuses
   with the existing cap errors and consumes nothing. No path yields `Allow` or a capture that the
   previous code refused.
5. **C-5 Subordinate source failure mode.** A missing `/etc/subuid` is the empty set; an
   invalid or oversized file keeps the last good set and logs one value-free `warn` per file
   change (never per connection). The source never blocks on anything but one `stat` and, on a
   change, one bounded read.
6. **C-6 Logging.** No log line contains a frame, an embedding, a password or the raw event
   service; the daemon log-audit test (`logging_audit_test`) must stay green, so no
   `info!`/`warn!`/`debug!` line may contain the words it forbids. Throttled lines carry only
   counts, UIDs and error kinds. Security outcome lines are never routed through the throttle.
7. **C-7 PAM.** No new blocking call; the write stays bounded by the same `ExchangeDeadline`;
   `on_connected` runs only after a successful connect and write; no change to the `PAM_IGNORE`
   mapping of any error.
8. **C-8 Evidence reason.** The service part is reduced to `[A-Za-z0-9._-]`, at most 64 bytes,
   `unknown` when empty; it is stored only inside the encrypted record.
9. **C-9 Unsafe.** No `unsafe` anywhere in this change (`soos-daemon` `lib.rs` denies undocumented
   unsafe; `soos-evidence-store` forbids it).
10. **C-10 Compatibility.** `PeerConnectionLimiter::try_acquire` / `try_acquire_auth_reserve`,
    `EvidenceStore::store_frame_snapshot` and `LogindSource` implementors keep compiling and
    behaving as before (new trait method has a default). No existing test is modified.

Clearance: CLEARED
