# Candid Review Report

- **Date**: 2026-11-20
- **Target Branch**: `fix/remote-passkey-reach`
- **Base (merge-base)**: `0cce947`
- **Reviewed-Diff-Fingerprint**: `b1183aa4b4e6b5536914d5c0baacd1e4178c5e3bcad3bd26abeafb1e91a32345`
- **Review round**: 2 (security review 2026-11-10, batch 4, GitHub #481; round 1 was
  CHANGES_REQUESTED on the kill switch not reaching a running camera view)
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

The branch limits what a remote passkey or web session reaches in `soos-remote`: the camera view
needs a locked owner session unless `camera_view_unlocked = true` (#595), `/etc/soos/disabled`
stops remote unlock and every camera route including stream redemption and running views
(#637), remote lock gets `allow_lock` / `allow_lock_funnel`, a per-caller interval gate and an
audit line (#607), the Funnel unlock limiter and unlock challenge pool are per web session
(#607), and the documented wlroots recipe uses `pkill -x` with a single-instance wrapper that
clears `LockedHint` from an `EXIT` trap (#517, caveat #539). #563, #591, #613 and the
account-guard part of #637 are closed with written rationales or owner questions in the
walkthrough and the ADR.

The round 1 MAJOR is fixed: `camera_stream` refuses with `403 camera_disabled` before
`runtime.begin`, and the periodic check is built whenever a kill-switch path is set and ends the
view with `ViewEnd::KillSwitch`. The new test RPR7b covers both cases; I mutated the stream
refusal out locally and RPR7b failed, then restored the file (fingerprint unchanged). No
CRITICAL or MAJOR finding remains; four MINOR items are listed in section 4.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:

- Test files touched: `crates/remote/tests/common/camera.rs` and
  `crates/remote/tests/common/harness.rs` (support code: two optional `Options` fields applied
  only when `Some`), `crates/remote/tests/remote_reach_tests.rs` (new, 9 tests),
  `tests/invariants/src/lib.rs` (module registration only),
  `tests/invariants/src/remote_reach_contract.rs` (new), `tests/physical/screensaver_test.md`
  (manual procedure gains a hint check and a double-lock case; nothing removed but the old hook
  text).
- Removed or changed lines matching `assert|#[test]|#[tokio::test|proptest!|#[should_panic]`:
  two hits, both API table rows of `Docs/REMOTE_COMPANION.md` that contain
  `passkey_required` (documentation, not test code).
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.
- No existing assertion is modified, weakened or deleted. The batch-3 default-migration exception
  is not used. Existing tests leave the new `Options` fields `None` and therefore keep the
  `ServerState::new` behaviour.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Kill switch: `symlink_metadata`, only `NotFound` is "off", any other error engages (fail
  closed). Checked on unlock options, unlock route (before the body), `unlock_flow` right before
  `UnlockSession`, camera options, camera start, camera stream (before `begin`) and the periodic
  view check. `unlock_flow` is the only `UnlockSession` caller in the crate. Tried: flag between
  options and verify, between snapshot and `UnlockSession` (RPR7), during a running view and
  between start and stream (RPR7b), dangling symlink, parent-is-a-file. PASS.
- Camera lock gate: fresh snapshot after the slot pre-check and before the body; snapshot error
  `503`, no session `409 no_session`, unlocked `409 session_unlocked`; the periodic check ends
  the view (a snapshot error there also ends it: fail closed). Tried: tailnet view with the gate
  on (check now built without a web session), unlock during a view (RPR6). PASS, with the
  timing residual of MINOR 2.
- Tried: remote lock (no passkey, ADR 2026-10-05) followed by a camera view to defeat the
  "only while locked" rule against an owner at the desk. The lock is visible on screen and the
  owner's unlock ends the view within one 5 s check, so this is a residual, but
  `Docs/REMOTE_COMPANION.md` overclaims → MINOR 1.
- Remote lock: `allow_lock` → `allow_lock_funnel` (Funnel) → `lock_flow` with a per-caller
  `LockGates` (entries older than 2 s dropped, at most `MAX_WEB_SESSIONS + 1`). Tried: A twice
  (429), A then B (both 202), tailnet independent (RPR2), disabled paths do not read logind
  (RPR1). PASS.
- Fix-design caveat #539 (`G302-04`): the `409 already_locked` guard is kept, so a `/api/lock`
  caller cannot clear `LockedHint` on a locked wlroots session; the wrapper is also
  single-instance (`flock -n` before any trap or hint call). Caveat respected. #613 closed
  docs-only with rationale and an owner question (dropping the guard changes the pinned
  assertion of `test_rmc_lock_flow_and_rate_limit`). Acceptable under the batch rules.
- Wrapper recipe: with `pkill -x` only the locker gets `USR1`; caught traps reset to default in
  the child so the locker still exits on `USR1`; `EXIT` trap clears the hint on normal end and
  on `HUP/INT/TERM/USR1` to the wrapper. PASS (MINOR 4 on `XDG_RUNTIME_DIR`).
- Per-session limiter: `make_room_for_session_key` drops ended windows, then the oldest start
  when `MAX_WEB_SESSIONS` keys remain; a stolen cookie cannot mint new session keys without a
  passkey login, so it cannot evict the owner's window or reset its own. Per-session unlock
  pool: 4 per session, 16 in all (RPR3/RPR4). PASS.
- Config: three optional booleans, defaults `true/true/false`, wrong types refused (RPR8);
  `main.rs` always applies `with_gates` and `with_kill_switch_path(KILL_SWITCH_PATH)` (pinned by
  `test_service_wires_kill_switch_and_gates`). PASS.
- Scope: limited to batch 4 findings; nothing from batches 8, 9 or 16. The on-screen sign
  (#591), the daemon-side lock-state mirror (#595) and "acknowledge hides" (#563) are deferred
  with written rationales; #563 would change the pinned RMC75 assertion, so an owner question is
  the correct outcome.

### PAM Concurrency & Deadlines

No change to `crates/pam`. The new logind reads go through `fresh_read`
(`SNAPSHOT_DEADLINE_MS`). The `lstat` of the flag is a single synchronous metadata call. PASS.

### Panic Safety & Fail-Closed

No new `unwrap`/`expect`/`panic!`/indexing in production code (the `unwrap_or_else(Instant::now)`
pattern is pre-existing). No path turns an error into an unlock, a camera view or
`PAM_SUCCESS`; kill-switch and snapshot errors refuse. PASS.

### Test Integrity & Anti-Weakening

Section 2 listing reviewed; no existing assertion changed. New tests use API absent on the base
(`with_gates`, `with_kill_switch_path`, `RemoteGates`, `LimitKey::FunnelSession([u8; 32])`) and
the invariants assert document and `main.rs` content absent on the base. Mutation check: with
the `camera_stream` kill-switch refusal disabled, RPR7b fails (`open_view(...).refused()`
panics). Executed with the batch build environment (`CARGO_TARGET_DIR` per worktree,
`CARGO_INCREMENTAL=0`, debug off, `CARGO_BUILD_JOBS=3`, `--test-threads=4`):

- `cargo test --locked -p soos-remote --all-targets --all-features`: 44 result lines, all ok;
  `remote_reach_tests` 9/9.
- `cargo test --locked -p soos-invariants --all-features`: 927 passed.
- `cargo test --locked -p soos-gui --all-targets --all-features`: all ok.
- `cargo clippy --locked -p soos-remote -p soos-gui -p soos-invariants --all-targets
  --all-features -- -D warnings`: clean. `cargo fmt --all -- --check`: clean.

PASS.

### Memory, Bounds & Secrets

All new tables are bounded (`LockGates`, per-session limiter keys, per-session pool with a
global cap). Session hashes are redacted in `Debug` (`LimitKey`, `LockCaller`). The audit line
`remote lock requested` carries no identity, session id or address; the kill-switch debug line
logs only the error kind. New `app.js` reason strings go through `setText`. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/` or hook change. `scripts/setup.sh` changes one status
string, not pinned by any test (checked with `git grep`). PASS.

### English-Only Policy

All added code, comments, documents and the commit messages are English. Grep of the added
lines and of the AI phase records for host paths, the owner's login, host versions or private
review material found nothing; findings are referenced only by public issue numbers and IDs.
PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `Docs/REMOTE_COMPANION.md:673` — "A passkey holder therefore cannot watch the
  owner working at the unlocked PC" overclaims: remote lock needs no passkey, so a passkey
  holder can `POST /api/lock`, then start a view of the now locked session and watch until the
  owner unlocks (the view ends at the next 5 s check). The screen lock is a visible sign, so this
  is a residual, not a bypass of intent. Add one sentence to §2f and §8 naming it, and mention
  `allow_lock_funnel = false` as the mitigation.
- **[MINOR]** `crates/remote/src/server.rs` (`camera_stream`) and `crates/remote/src/camera.rs:507`
  — the lock state is checked at start and then first at start-of-stream + 5 s; a session that
  unlocks between start and stream redemption (token TTL 10 s) can be viewed for up to about
  5 s. Consider running the lock gate also before `runtime.begin`, as the kill switch now is.
- **[MINOR]** `crates/remote/src/server.rs:554` — the inserted code split a doc comment: the
  rustdoc of `kill_switch_engaged` now starts with "One fresh view (D8)." and `fresh_view` lost
  its doc line. Move the line back above `fresh_view`.
- **[MINOR]** `Docs/DISTRIBUTION_DEPLOYMENT.md` wrapper — `${XDG_RUNTIME_DIR:?}` makes the
  wrapper exit without starting the locker when the variable is unset (the screen would not
  lock). It is set in every logind session, but a fallback (for example
  `/run/user/$(id -u)`) or a sentence saying so would be safer.
- **[SUGGESTION]** File the deferred items (on-screen sign #591, daemon-side lock-state mirror
  #595, per-session camera challenge pool, permissive `ServerState::new` default) as follow-up
  issues and link them from #481 before closing it.

## 5. Final Verdict

No CRITICAL or MAJOR finding. The round 1 MAJOR is fixed and covered by a new test that fails
without the fix; no existing test is weakened; the fix-design caveat is respected.

**VERDICT: APPROVED**
