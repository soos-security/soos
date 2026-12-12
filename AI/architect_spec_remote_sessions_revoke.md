# Architect Spec: `soos-remote sessions revoke-all` (GitHub #749)

Follow-up of #614 (review finding RWAN-01, tracking #477), split out by owner decision #614 Q3
of 2026-12-10. Branch `feat/remote-sessions-revoke-all`, walkthrough 368, matrix rows RSR1-RSR7,
ADR 2026-12-12 "Local Revocation of Every `soos-remote` Web Session".

## 1. Problem

A stolen `__Host-soos_session` cookie still reads the status and locks the PC over Funnel until its
session expires (15 min idle, 8 h absolute). The only remedies were removing the passkey that
opened it (which forces a new registration), turning Funnel off, or restarting the service.

## 2. Surface

- New local subcommand `soos-remote sessions revoke-all` (clap `Command::Sessions { action:
  SessionsAction::RevokeAll }`). No HTTP route, no web-app change.
- New constant `SESSIONS_REVOKE_FILE_NAME = "sessions-revoke"` (in the `0700` socket directory,
  next to `enroll-code`).
- New module `soos_remote::sessions_revoke`:
  - `request_revoke_all(socket_dir: &Path, random: &RandomSource) -> Result<(), RevokeRequestError>`:
    writes `soos-remote-sessions-revoke-v1\n` to `<socket_dir>/sessions-revoke` through
    `credentials::write_atomic` (temp file + rename, `0600`, never through a symlink; a previous
    request or a symlink is replaced). `RevokeRequestError::Write` on any failure (fixed text).
  - `take_revoke_request(socket_dir: &Path) -> RevokeRequest`: one `unlink` of the request path.
    `Ok` → `Taken`; `NotFound` → `None`; any other error (a directory at that name, I/O) →
    `Stuck`. The file content is never read: only the owner's uid can create an entry in the
    `0700` directory, and the only effect is to end sessions (fail closed).
- `WebSessionStore::revoke_all(&mut self, now: Instant) -> usize`: drops every record, returns
  the number of records that were live at `now`.
- Audit line `WARN web sessions revoked ended=<n>` (`audit::web_sessions_revoked(ended: u64)`),
  fixed message, one count field, never a token, hash, credential, address or path.

## 3. Service behaviour

Under the auth mutex, before the existing passkey-removal revocation, at:

1. every Funnel request (`Shared::validate_session`, dispatch step 7) — before routing, so a
   login request first ends the old sessions and then creates its own;
2. every SSE keep-alive re-validation (`Shared::session_still_valid`);
3. service start (the first observation, next to the passkey-set observation).

`Taken` → `revoke_all`, one audit line (also with `ended=0`). `Stuck` → `revoke_all`, an audit
line only when at least one session ended (a stuck entry ends every session at every request
until the owner removes it: fail closed, no log flood from anonymous requests). `None` → nothing.

The registered passkeys, the push subscriptions and the tailnet path are untouched.

## 4. Invariants

- No new network surface; the CLI never contacts the service; the service never reads the
  request file's content.
- Bounded: one `unlink` per Funnel request or keep-alive (the same order of cost as the
  existing store stamp check and the kill-switch `lstat`).
- No panic path, no `unwrap`/`expect` in production code; `#![forbid(unsafe_code)]` unchanged.
- Nothing secret is printed or logged.

## 5. Out of scope (deferred)

`soos-remote sessions list` (count, age, last use) is optional in the issue and is not part of
this slice: it needs a read channel from the running service, which the control-file design
avoids. Recorded as a follow-up in `Docs/REMOTE_COMPANION.md` section 8.
