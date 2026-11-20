# Candid Review Report

- **Date**: 2026-11-20
- **Target Branch**: `fix/remote-passkey-reach`
- **Base (merge-base)**: `0cce947`
- **Reviewed-Diff-Fingerprint**: `383584d53f1a0f40fe6f0eb71c8154956ea3c835c4b2ee430dea7ed907b5661a`
- **Review round**: 1 (security review 2026-11-10, batch 4, GitHub #481)
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_remote_passkey_reach.md`, `AI/auditor_constraints_remote_passkey_reach.md`,
  `AI/tester_contract_remote_passkey_reach.md`, `AI/walkthroughs/260_remote_passkey_reach.md`,
  `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/REMOTE_COMPANION.md`, `README.md`,
  `crates/gui/src/onboarding.rs`, `crates/remote/assets/app.js`, `crates/remote/src/audit.rs`,
  `crates/remote/src/auth.rs`, `crates/remote/src/camera.rs`, `crates/remote/src/challenge.rs`,
  `crates/remote/src/config.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`,
  `crates/remote/src/server.rs`, `crates/remote/tests/common/camera.rs`,
  `crates/remote/tests/common/harness.rs`, `crates/remote/tests/remote_reach_tests.rs`,
  `scripts/setup.sh`, `tests/invariants/src/lib.rs`,
  `tests/invariants/src/remote_reach_contract.rs`, `tests/physical/screensaver_test.md`

## 1. Executive Summary

The branch adds a lock-state gate to the remote camera view (`camera_view_unlocked`, default
`false`), honours `/etc/soos/disabled` on the remote unlock and camera start paths, adds
`allow_lock` / `allow_lock_funnel` and a per-caller lock gate with an audit line, keys the Funnel
unlock limiter and unlock challenge pool per web session, and fixes the documented wlroots
recipe (`pkill -x`, single-instance wrapper with an `EXIT` trap). #563, #591, #613 and the
account-guard part of #637 are closed with documented rationales or turned into owner questions.

One MAJOR defect blocks approval: the kill switch does not stop a camera view that is already
running (or a view token issued just before it is engaged), although the README and
`Docs/REMOTE_COMPANION.md` written by this branch say it stops the camera view "at once". This is
exactly the incident moment #637 is about (owner engages the kill switch while a stolen phone is
watching). Everything else checked out; tests pass under the prescribed build environment.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `crates/remote/tests/common/camera.rs`, `crates/remote/tests/common/harness.rs`
  (support code), `crates/remote/tests/remote_reach_tests.rs` (new), `tests/invariants/src/lib.rs`
  (module registration only), `tests/invariants/src/remote_reach_contract.rs` (new),
  `tests/physical/screensaver_test.md` (manual procedure).
- Removed or changed lines matching `assert|#[test]|#[tokio::test|proptest!|#[should_panic]`: two
  hits, both in `Docs/REMOTE_COMPANION.md` (API table rows that contain `passkey_required`;
  documentation, not test code).
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.
- Support code: `Options` gains two optional fields (`gates`, `kill_switch`) applied only when
  `Some`; every existing test leaves them `None`, so existing tests still run against the
  `ServerState::new` defaults (`RemoteGates::permissive()`, no kill switch). No existing assertion
  is modified, weakened or deleted. The batch-3 default migration exception is not used.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Lock gates: `lock_route` checks `allow_lock`, then `allow_lock_funnel` on Funnel, then
  `lock_flow` with a per-caller `LockGates` (bounded at `MAX_WEB_SESSIONS + 1`, oldest evicted).
  Tried: two Funnel sessions locking within 2 s (both accepted, RPR2), the same session twice
  (429), table overflow (bounded). PASS.
- Fix-design caveat #539 (`G302-04`): the `409 already_locked` guard is kept and the wrapper is
  made single-instance (`flock -n`), so a `/api/lock` caller cannot start a second wrapper that
  clears `LockedHint`. Caveat respected. #613 is therefore closed docs-only with a written
  rationale and an owner question (dropping the guard would change the pinned assertion of
  `test_rmc_lock_flow_and_rate_limit`). Acceptable under the batch rules.
- Wrapper recipe: `trap 'exit 1' HUP INT TERM USR1` plus `trap 'hint false' EXIT`; with `pkill -x`
  only the locker gets `USR1`, the locker exits, the shell runs the `EXIT` trap. A caught trap is
  reset to the default action in the child, so `USR1` still unlocks the locker. PASS.
- Camera lock gate: `camera_lock_gate` after the slot pre-check and before the body; a snapshot
  error is `503`, no session `409 no_session`, unlocked `409 session_unlocked`; a running view
  re-checks every 5 s and ends with `ViewEnd::SessionUnlocked`, mapped to `409` on the first
  frame. Tried: tailnet view with the gate on (the check now runs without a web session), unlock
  between start and stream (ends within one check). PASS.
- Kill switch: `symlink_metadata`, `NotFound` is the only "off", any other error engages; checked
  on unlock options, unlock (before the body and right before `UnlockSession`), camera options
  and camera start. Tried: engage the flag while a view is running, and between `camera/start`
  and `GET /api/camera/stream/<token>` → **FINDING (MAJOR)**, see section 4.
- Per-session limiter and pool: `LimitKey::FunnelSession([u8; 32])` bounded to `MAX_WEB_SESSIONS`
  keys per map with ended windows dropped first; `Pool::PerSession` caps 4 per session and 16 in
  all. Tried: session A exhausting failures / challenges, session B unaffected (RPR3/RPR4). PASS.
  The camera challenge pool stays shared (MINOR, documented).
- Config: three keys parsed with defaults `true/true/false`; `main.rs` always applies
  `with_gates` and `with_kill_switch_path(KILL_SWITCH_PATH)` (pinned by an invariant). PASS.

### PAM Concurrency & Deadlines

No change to `crates/pam`. The new logind read in the camera path goes through `fresh_read`,
which is already bounded by the D-Bus call timeouts. PASS.

### Panic Safety & Fail-Closed

No new `unwrap`/`expect`/`panic!`/indexing in production code of the diff. Kill-switch errors fail
closed; snapshot errors in the camera gate refuse the view. No path converts an error into an
unlock or `PAM_SUCCESS`. `ServerState::new` keeps permissive gates for embedders (MINOR: a
permissive library default, mitigated by the invariant that the service wires the configured
gates).

### Test Integrity & Anti-Weakening

Step 3 listing above: no existing assertion changed. The new tests use the new API
(`with_gates`, `with_kill_switch_path`, `RemoteGates`, `LimitKey::FunnelSession([u8; 32])`) and
the invariants assert on document and `main.rs` content the base did not contain, so they fail
without the change. RPR7 does not cover a running view or an already issued stream token, which
is why the MAJOR defect below was not caught.

Executed (batch build environment, `--test-threads=4`):
`cargo test --locked -p soos-remote --all-targets --all-features` (all suites ok),
`cargo test --locked -p soos-invariants --all-features remote_reach` (4 ok),
`cargo clippy --locked -p soos-remote --all-targets --all-features -- -D warnings` (clean).

### Memory, Bounds & Secrets

All new tables are bounded (`LockGates`, limiter maps, per-session pool). Session hashes are
redacted in `Debug`. The audit line `remote lock requested` carries no identity or session id.
The kill-switch debug line logs only the error kind. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/` or hook change. `scripts/setup.sh` changes one status
string. PASS.

### English-Only Policy

All added code, comments and documents are in English. No host-specific material or private
review content found in the diff. PASS.

## 4. Detailed Findings & Action Items

- **[MAJOR]** `crates/remote/src/server.rs:2705-2724` (`camera_stream`, the `session_check`
  closure) and `crates/remote/src/server.rs:2683-2700` (stream token redemption) — the kill switch
  is only checked by `camera_options` (line 2502) and `camera_start` (line 2537). A view that is
  already running keeps streaming until `camera_max_view_s` after `/etc/soos/disabled` is created,
  and a token issued just before can still be redeemed for a full view within its 10 s TTL (the
  daemon does not honour the flag for previews either). `README.md` ("turns face unlock, presence
  auto-unlock and the phone companion's unlock and camera view off at once") and
  `Docs/REMOTE_COMPANION.md` §2a ("also stops remote unlock and the camera view at once") promise
  the opposite, in the exact incident scenario of #637 / CH-REMOTE-02. Required: check
  `kill_switch_engaged()` in `camera_stream` before `runtime.begin` (refuse `403 camera_disabled`)
  and in the periodic re-check (build the `SessionCheck` also when a kill-switch path is set, and
  end the view with a dedicated `ViewEnd`), then add a new test (do not modify RPR7) that engages
  the flag during a running view and between start and stream, and asserts that the view ends at
  the next check and that the stream is refused. Correcting both documents instead is the
  fallback, but the code fix is the expected outcome.
- **[MINOR]** `crates/remote/src/challenge.rs:157-162` — the Funnel camera challenge pool stays
  shared by all web sessions: a stolen session can hold the 4 camera challenges and block the
  owner's camera options. Documented in the walkthrough; consider `Pool::PerSession` for
  `(Funnel, CameraView)` in a follow-up.
- **[MINOR]** `crates/remote/src/server.rs:212-216` — `ServerState::new` defaults to
  `RemoteGates::permissive()` (camera at any lock state). Safe only because `main.rs` always calls
  `with_gates` (pinned by `test_service_wires_kill_switch_and_gates`); follow-up 3 of the
  walkthrough (flip the default) is recommended.
- **[MINOR]** `crates/remote/src/server.rs:2104-2160` — a stolen Funnel session or tailnet device
  can still re-lock every 2 s (no per-window cap); mitigated by `allow_lock_funnel`, the audit line
  and passkey removal, and documented in §8.
- **[SUGGESTION]** File the daemon-side mirror of the camera lock gate (#595) and the on-screen
  sign (#591) as follow-up issues so the batch issue can be closed with explicit links.

## 5. Final Verdict

**VERDICT: CHANGES_REQUESTED**
