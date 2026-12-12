# Walkthrough 368 — `soos-remote sessions revoke-all`

- **Date**: 2026-12-12
- **Issue**: GitHub #749 (follow-up of #614, review finding RWAN-01, tracking #477) — **Branch**:
  `feat/remote-sessions-revoke-all`
- **Owner decisions**: 2026-12-10, #614 Q3 a: the "defense in depth" remedy is its own issue. The
  rest was decided under the owner's standing instruction (safest option, smallest change).
- **ADR**: 2026-12-12 "Local Revocation of Every `soos-remote` Web Session"
- **Spec**: `AI/architect_spec_remote_sessions_revoke.md`
- **Matrix criteria**: RSR1–RSR7

## 1. Context

Since #662 and #614 a stolen `__Host-soos_session` cookie can no longer deny the owner's Funnel
unlock or camera view, but it still reads the status and locks the PC until its session expires
(15 min idle, refreshed by each request; 8 h absolute). The owner could end it only by removing
the passkey that opened it (and registering it again), by turning Funnel off, or by restarting
the service.

## 2. Change

- `soos-remote sessions revoke-all` (`crates/remote/src/main.rs`): prepares the `0700` socket
  directory, writes the request file and prints two fixed lines. No `rp_id` is needed.
- `crates/remote/src/sessions_revoke.rs` (new): `request_revoke_all` writes
  `<socket dir>/sessions-revoke` (`SESSIONS_REVOKE_FILE_NAME`) through the store's atomic writer
  (`0600`, temp file + rename, a symbolic link is replaced, never followed);
  `take_revoke_request` `unlink`s that name once and answers `Taken`, `None` or `Stuck`.
- `WebSessionStore::revoke_all(now)` drops every record and returns how many were live.
- `crates/remote/src/server.rs`: `Shared::take_owner_revocation` runs under the auth lock before
  the passkey-removal revocation in `validate_session` (every Funnel request, before routing),
  in `session_still_valid` (every SSE keep-alive) and at service start. `Taken` ends every session
  and writes one audit line; `Stuck` (an entry that cannot be removed, such as a directory) ends
  every session at every request and writes the audit line only when a session ended.
- `crates/remote/src/audit.rs`: `WARN web sessions revoked ended=<n>`, a count only.
- Documentation: `Docs/REMOTE_COMPANION.md` (section 2b bullet, audit table, the section 2l lever
  table and a "Session cookie copied, passkeys safe" procedure, and the section 8 stolen-cookie
  remedy), `README.md`, the ADR and matrix rows RSR1–RSR7.

## 3. Why a request file

The issue offered a control file in the socket directory or a signal. The file needs no process
lookup, cannot reach another process, works while the service is stopped (it is consumed at the
next start), and reuses the directory and writer of `enroll-code`. Its content is never read:
only the owner's uid can create an entry in the `0700` directory, and the only effect is ending
sessions, so every failure to remove it fails closed.

## 4. Tests

| Row | Test |
|---|---|
| RSR1 | `auth_store_tests::test_rsr_revoke_all_ends_every_live_session` |
| RSR2 | `auth_store_tests::test_rsr_revoke_request_file_lifecycle` |
| RSR3 | `auth_server_tests::test_rsr_revoke_all_ends_every_session_and_keeps_passkeys` |
| RSR4 | `auth_server_tests::test_rsr_stuck_revoke_request_fails_closed` |
| RSR5 | `phone_command_tests::test_rsr_sessions_revoke_all_writes_the_local_request` |
| RSR6, RSR7 | `soos-invariants::remote_sessions_revoke_contract` |

No existing test assertion changed.

## 5. Not done

The optional `soos-remote sessions list` (count, age, last use) is deferred: it needs a read
channel from the running service. The command cannot single out the stolen session, so it also
ends the owner's own sessions; this is recorded in `Docs/REMOTE_COMPANION.md` section 8.
