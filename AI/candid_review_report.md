# Candid Review Report

- **Date**: 2026-12-19
- **Target Branch**: `fix/hwkey-remote-unlock`
- **Base (merge-base)**: `4402347a` (rebased from `e0a52290` onto #874 sonar; commits `b5ba0367` fix, `9a68f6e1` review follow-up)
- **Reviewed-Diff-Fingerprint**: `8f2e26d4b4e211da4ec1edc1181659ce30a26883772361fae3ed875f4621a729`
- **Audited Files**: AI/ARCHITECTURE.md, AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md,
  AI/walkthroughs/451_hwkey_remote_unlock_refused.md, Docs/DAEMON.md, Docs/HWKEY_CRATE.md,
  Docs/IPC_PROTOCOL.md, Docs/REMOTE_COMPANION.md, crates/daemon/src/dispatcher.rs,
  crates/daemon/src/main.rs, crates/daemon/tests/it/main.rs,
  crates/daemon/tests/it/remote_unlock_permit_tests.rs, crates/gui/src/onboarding.rs,
  crates/hwkey/src/mode.rs, crates/hwkey/tests/it/mode_tests.rs, crates/protocol/src/types.rs,
  crates/protocol/tests/remote_unlock_permit_tests.rs, crates/remote/assets/app.js,
  crates/remote/src/daemon_request.rs, crates/remote/src/lib.rs, crates/remote/src/lost_mode.rs,
  crates/remote/src/main.rs, crates/remote/src/server.rs, crates/remote/src/unlock_permit.rs,
  crates/remote/tests/common/harness.rs, crates/remote/tests/it/main.rs,
  crates/remote/tests/it/unlock_permit_ipc_tests.rs,
  crates/remote/tests/it/unlock_permit_server_tests.rs, scripts/setup.sh,
  tests/invariants/src/hwkey_setup_contract.rs, crates/protocol/tests/wire_exclusivity_tests.rs

## 1. Executive Summary

GitHub #817 follow-up (owner decision of 2026-12-19): in `key_only` and `key_and_face` the
companion's remote unlock is refused. The daemon answers a new read-only
`RequestKind::RemoteUnlockPermit = 5` from `KeyMode::allows_remote_unlock` after wire validation
and the `SO_PEERCRED` check; `soos-remote` asks last in `unlock_flow`, right before its single
`UnlockSession`, and only a fresh, request-bound `Allow`/`PolicyRefused` permits. Every other
outcome is `403 key_required` or `503 unavailable`. No fail-open path was found.

Second pass after the rebase onto `4402347a` (#874 sonar) and the follow-up commit `9a68f6e1`:
- `git range-diff` of `7d748bdd` against `b5ba0367` shows only the conflict resolutions. In
  `crates/daemon/src/main.rs`, `with_sonar_board` is kept and then `with_key_mode` is applied
  unconditionally, still before `with_hwkey_unlock`. In `Docs/IPC_PROTOCOL.md`, the permit
  section is renumbered from §16 to §17 after the sonar section, with the walkthrough reference
  updated.
- Sonar reports travel as their own tagged message (`MESSAGE_TAG_SONAR_REPORT`), not as a
  `RequestKind`, so kind 5 does not collide with them, and the sonar dispatcher state does not
  touch the permit step.
- The follow-up resolves all three findings of the first pass: see section 4.

## 2. Test Changes

- Mechanical listing: no removed or changed `assert`/`#[test]` lines (the only `^-` matches are
  doc table rows in `Docs/REMOTE_COMPANION.md`, rewritten with the new `403 key_required` entry);
  no new `#[ignore]`, `should_panic`, tolerance or `cfg(any())`; no inline `mod tests` touched.
- Test files touched: new `crates/daemon/tests/it/remote_unlock_permit_tests.rs`,
  `crates/protocol/tests/remote_unlock_permit_tests.rs`,
  `crates/remote/tests/it/unlock_permit_{ipc,server}_tests.rs`; appended HWK41 to
  `crates/hwkey/tests/it/mode_tests.rs` and HWK45 to `tests/invariants/src/hwkey_setup_contract.rs`;
  module lines in two `tests/it/main.rs`; harness gained an optional `unlock_permit` (default
  `None`, setup only, no existing assertion changed).

## 3. Deep Reasoning Audit

### Logic & Architecture
- Other unlock paths: `grep` finds one `unlock_session(` call in `crates/remote/src`
  (`server.rs` `unlock_flow`), reached only from the passkey-verified unlock handler; the permit
  is checked inside the same `unlock_flow`, under the unlock gate, after the kill switch and
  immediately before the call. HWK45 pins exactly one call and the check before it. PASS.
- Cached or retried permits: none; each unlock attempt makes one fresh daemon exchange; no retry
  loop. The mode is static daemon config, so the window between the permit and `UnlockSession`
  carries no meaningful TOCTOU. PASS.
- `unlock_permit: None` skips the check: a test seam only; the binary always wires
  `DaemonUnlockPermitClient` (pinned by HWK45). Acceptable.
- `main.rs` wiring: `with_key_mode(config.hwkey.mode)` runs unconditionally before the optional
  `with_hwkey_unlock`, which sets the same mode. A key unlock that cannot be built still refuses
  (HWK42 covers both wirings). PASS.
- Exhaustiveness: `allows_remote_unlock` is a match with no wildcard. The daemon dispatches by
  `==` steps; no `RequestKind` wildcard match elsewhere misroutes kind 5 (it returns before the
  local-session, preview and Auth steps). The auth-reserved connection still admits only `Auth`.
  PASS.
- Lost-mode move: compared old and new line by line. Same request fields, same constants, same
  peer-uid check, same `MAX_MESSAGE_SIZE` bound, same freshness and binding, same verdict mapping
  and error mapping. Unchanged. The `presence_defaults_contract` check (`lost_mode.rs` names
  `RequestKind::LostMode` and not `Auth`) still holds. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` is untouched. The PAM `Auth` client never sends kind 5, and a permit `Allow` cannot
  reach a PAM client: the reply is bound to a per-request random 32-byte id. Companion bounds:
  250 ms connect plus 500 ms exchange, statically asserted under half of the 2 s flow deadline,
  and the whole flow stays inside `UNLOCK_FLOW_DEADLINE_MS`. PASS.

### Panic Safety & Fail-Closed
- Decode failure, foreign nonce, stale stamp, oversize or zero length, non-root peer, timeout,
  missing socket, CSPRNG failure, older daemon (`ProtocolError`/`MalformedRequest`), or any
  verdict/reason pair other than the two expected ones all give `Err`, so `503`. Only
  `(Allow, PolicyRefused)` permits; `(Allow, other)` is rejected. No `unwrap`/`expect`/indexing
  in the new production code (`get_mut` slicing). PASS.
- Daemon admission: the handler runs after step 6 (`verify_peer_credentials`). An unprivileged
  peer asking for another UID gets `ProtocolError`/`UidMismatch` (HWK42). The companion requires
  peer uid 0 before writing a byte (HWK43, fake non-root daemon receives nothing). PASS.

### Test Integrity & Anti-Weakening
- The new tests would fail against plausible wrong implementations: an inverted mode table
  (HWK41/42), a missing `with_hwkey_unlock` mode propagation (HWK42 third test), a client
  accepting any `Allow` or a foreign nonce (HWK43), a check placed after `UnlockSession` or one
  that consumes the interval (HWK44, `unlock_ids().is_empty()` plus the immediate follow-up
  unlock). Targeted runs, shared target, sources touched first: `soos-hwkey --test it` 58 ok;
  `soos-protocol --test remote_unlock_permit_tests` 2 ok; `soos-daemon --test it --
  remote_unlock_permit` 4 ok; `soos-remote --test it -- unlock_permit lost_mode` 19 ok;
  `soos-invariants --lib -- hwk` 23 ok.

### Memory, Bounds & Secrets
- The reply length is bounded by `MAX_MESSAGE_SIZE` before allocation. No credentials, passkey
  data or identity are logged: the daemon logs at `debug` with uids and the mode enum only, and
  the companion logs fixed texts. Information disclosure: the web route reveals `key_required`
  only after a valid owner passkey assertion. Locally, any UID can now learn the system-wide
  `[hwkey] mode` by asking for itself, while `hwkey-status` is `0640`. Low sensitivity, but
  undocumented (MINOR 2).

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml` or workflow changes. The `scripts/setup.sh` change only extends a
  warning string. PASS.

### English-Only Policy
- No non-ASCII French characters in the patch; all text is English. Matrix IDs HWK41–HWK45 are
  unique; walkthrough 451 is the only one with that number. `soos-remote` `src/` is about 19,320
  lines (below the 20,000 split threshold, margin about 680). PASS.

## 4. Detailed Findings & Action Items

First-pass findings, all RESOLVED by `9a68f6e1`:

- **[MINOR, RESOLVED]** `AI/DECISIONS.md:311` (amendment item (c), titled "Enforced by the daemon") and
  `Docs/REMOTE_COMPANION.md:268`: the permit is a cooperative check made by the owner's own
  companion process. The daemon decides but cannot enforce it, because code running as the owner
  (including a compromised `soos-remote`) can call logind `UnlockSession` directly. The text says
  the daemon "cannot stand between the companion and logind", but no sentence states the limit
  explicitly, and the "Enforced" label overclaims. Add one sentence: the check binds the phone
  path, not the owner's uid. Wording also suggested in place of "Enforced by the daemon":
  "Decided by the daemon".
- **[MINOR, RESOLVED]** `crates/daemon/src/dispatcher.rs:2430` (`handle_remote_unlock_permit`): any local
  UID can learn the global `[hwkey] mode` by asking for itself, which was not readable before
  (`hwkey-status` is `0640`). Low sensitivity. Record it as an accepted disclosure in the ADR
  amendment, next to "an anonymous caller never learns the mode", which covers the web route
  only.
- **[SUGGESTION, RESOLVED]** `crates/protocol/tests/wire_exclusivity_tests.rs:38`: `arb_request` lists
  neither `RemoteUnlockPermit` nor the earlier `LockState`. Adding both would extend the
  request/event exclusivity property to every kind. This follows the existing pattern and does
  not block.

How each was resolved:
- Item (c) of the ADR amendment is renamed "Decided by the daemon". The ADR, `Docs/REMOTE_COMPANION.md`,
  `Docs/DAEMON.md`, `Docs/HWKEY_CRATE.md` and walkthrough 451 now say that the check is
  cooperative and covers the phone path, not the owner's account.
- The ADR records the local disclosure of the mode as accepted, in new item (e'). Its claim that
  setup writes `daemon.toml` as `0644` was checked against `scripts/setup.sh:4106`.
- `arb_request` now also generates `LockState` and `RemoteUnlockPermit`. This extends the
  property; no existing assertion changed.

New findings in the second pass: none.

Second-pass targeted runs, on the shared target with sources touched first:
- `soos-protocol --test remote_unlock_permit_tests --test wire_exclusivity_tests`: 2 and 7 passed.
- `soos-daemon --test it -- remote_unlock_permit sonar`: 22 passed.
- `cargo check -p soos-daemon --bin soos-daemon`: clean.
- `soos-invariants --lib -- hwk`: 23 passed.

## 5. Final Verdict

**VERDICT: APPROVED**
