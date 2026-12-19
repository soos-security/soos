# Walkthrough 451 — Physical security key: the key modes refuse the companion's remote unlock

- **Date**: 2026-12-19
- **Issue**: GitHub #817 (follow-up, owner decision of 2026-12-19) — **Branch**:
  `fix/hwkey-remote-unlock`
- **ADR**: 2026-12-18 "Physical Security Key Sandbox Drop-ins and Review Follow-ups", amendment of
  2026-12-19 "Remote unlock in a key mode"
- **Matrix criteria**: HWK41–HWK45

## 1. Context

Since #817 PR 3 the modes `key_only` and `key_and_face` gate the PAM `Auth` path, and since PR #865
they also stop presence auto-unlock. The review of PR #865 left one open question: the companion's
opt-in, passkey-authenticated remote unlock (`soos-remote`, `POST /api/unlock`) still unlocked the
PC whatever the key mode. The owner answered on #817: "key required" means required everywhere,
so both modes refuse it too.

`soos-remote` runs as the owner, cannot read `/etc/soos/daemon.toml`, and calls logind
`UnlockSession` for its own session; the daemon is not on that path. The daemon owns
`[hwkey] mode`, so it decides and the companion obeys, failing closed. The check is cooperative: it covers the phone path through the companion, not the owner's account; code running as the owner (a compromised `soos-remote` included) can still call logind `UnlockSession` directly, as it always could.

## 2. Change

- **Pure decision** (`crates/hwkey/src/mode.rs`): `KeyMode::allows_remote_unlock`, the same rule
  as `allows_presence_unlock`: `off` and `fallback` allow (the key is optional), `key_only` and
  `key_and_face` refuse; an exhaustive match.
- **Wire** (`crates/protocol/src/types.rs`): `RequestKind::RemoteUnlockPermit = 5`, a read-only
  request. An older daemon rejects index 5 as malformed.
- **Daemon** (`crates/daemon/src/dispatcher.rs`, `main.rs`): a `key_mode` field set by the new
  `with_key_mode` (wired by `main.rs` from `[hwkey] mode` for every mode) and by
  `with_hwkey_unlock`. Step 6d'' answers `RemoteUnlockPermit` right after the lost-mode step,
  after wire validation and the `SO_PEERCRED` check: `Allow`/`PolicyRefused` when the mode
  permits it, `Deny`/`PolicyRefused` when it requires the key. No attempt, no camera wake, no
  inference; a refusal is logged at `debug` only. The dispatcher change is two small insertions
  and one handler, so it rebases easily over the parallel presence work.
- **Companion** (`crates/remote/src/unlock_permit.rs`, `server.rs`, `main.rs`): the
  `UnlockPermitSource` seam and the production `DaemonUnlockPermitClient` (daemon peer must be
  root, reply bound and fresh, connect 250 ms, exchange 500 ms). `unlock_flow` asks last, after
  the passkey assertion, the session checks and the kill switch, right before `UnlockSession`:
  `KeyRequired` → `403 key_required`, no answer → `503 unavailable`; neither reaches logind or
  consumes the unlock interval. The bounded exchange of the lost-mode client moved unchanged into
  the shared crate-private `daemon_request` module, which both clients use.
- **Text**: the web app shows "Remote unlock is disabled while a security key is required on the
  PC"; the tour of the web app and of `soos` (kept equal by PTR-S5) and the setup warning of a key
  mode say remote unlock is refused in those modes; `Docs/DAEMON.md` (§3 table, §8b, §8c),
  `Docs/IPC_PROTOCOL.md` (wire index, new §17), `Docs/REMOTE_COMPANION.md` (section 2a, the route
  table, troubleshooting), `Docs/HWKEY_CRATE.md` and `AI/ARCHITECTURE.md` record the rule.

## 3. Decisions

- `fallback` allows the remote unlock: the key is optional there, as for presence.
- The options route (`POST /api/auth/unlock/options`) is not gated: it runs before any
  authentication, and asking the daemon there would tell an anonymous caller the mode.
- Any local UID can learn whether the mode requires the key by asking for itself; accepted as a
  one-bit, low-sensitivity disclosure (`daemon.toml` is usually world-readable), recorded in the
  ADR amendment.
- No new audit line: the refusal sits where the kill-switch refusal already answers without one.
- The GUI `Key Unlock:` labels (pinned by HWG3) are unchanged; the setup warning and the docs carry
  the new rule.

## 4. Tests

- HWK41 `crates/hwkey/tests/it/mode_tests.rs`: the pure decision for the four modes.
- HWK42 `crates/protocol/tests/remote_unlock_permit_tests.rs` (wire index 5, tagged decoding)
  and `crates/daemon/tests/it/remote_unlock_permit_tests.rs` (refused in `key_only` and
  `key_and_face`, permitted in `off`, `fallback` and without `[hwkey]`, through both wirings;
  another UID is `ProtocolError`/`UidMismatch`).
- HWK43 `crates/remote/tests/it/unlock_permit_ipc_tests.rs`: the client against a fake daemon.
- HWK44 `crates/remote/tests/it/unlock_permit_server_tests.rs`: the unlock flow end to end.
- HWK45 `tests/invariants/src/hwkey_setup_contract.rs`: the static path from the mode to the one
  `UnlockSession` of the companion.

No existing assertion changed; the remote test harness gained an `unlock_permit` option (setup
only).
