# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `fix/remote-passkey-reach`
- **Base (merge-base)**: `0cd12be`
- **Reviewed-Diff-Fingerprint**: `a8d628a0d23079832c5fd37dc281b6e369176f305cdbbcc2277dc6b7291e6cbd`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_remote_passkey_reach.md`, `AI/auditor_constraints_remote_passkey_reach.md`, `AI/tester_contract_remote_passkey_reach.md`, `AI/walkthroughs/260_remote_passkey_reach.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/REMOTE_COMPANION.md`, `README.md`, `crates/gui/src/onboarding.rs`, `crates/remote/assets/app.js`, `crates/remote/src/audit.rs`, `crates/remote/src/auth.rs`, `crates/remote/src/camera.rs`, `crates/remote/src/challenge.rs`, `crates/remote/src/config.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`, `crates/remote/src/server.rs`, `crates/remote/tests/common/camera.rs`, `crates/remote/tests/common/harness.rs`, `crates/remote/tests/remote_reach_tests.rs`, `scripts/setup.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/remote_reach_contract.rs`, `tests/physical/screensaver_test.md`

## 1. Executive Summary

Round 3 (post-rebase) review of security batch 4 (GitHub #481: findings #517, #591, #595, #607,
#613, #637; caveat #539). Rounds 1 and 2 ran against merge-base `0cce947`; the branch was then
rebased onto `0cd12be`, which adds #652 (`p256 0.14` migration in `crates/remote`, Arch matrix
`pacman -Syu`) and #654 (`url 2.5.9`). The full raw diff against the new merge-base was re-read.

Rebase integrity: the change lines of `git diff 0cce947 70e32e6` (pre-rebase branch tip, round 2)
and `git diff 0cd12be HEAD` (both excluding the review reports) are identical; only hunk
context and blob ids differ. The rebase therefore neither lost nor added batch code or docs.

## 2. Test Changes

Mechanical listing (step 3) on the frozen patch:

- Test files touched: `crates/remote/tests/common/camera.rs`, `crates/remote/tests/common/harness.rs`
  (two optional `Options` fields, `gates` and `kill_switch`, applied only when `Some`; every
  existing caller uses `..Options::default()`/`::passkeys()`/`::funnel()`, so no existing test
  changes behaviour), new `crates/remote/tests/remote_reach_tests.rs` (RPR1-RPR8, RPR7b), new
  `tests/invariants/src/remote_reach_contract.rs` (RPR9) and its `mod` line in
  `tests/invariants/src/lib.rs`.
- Removed/changed assertions: none. The two `^-` hits are documentation table rows of
  `Docs/REMOTE_COMPANION.md` (`POST /api/unlock`, `POST /api/camera/start`) rewritten to list
  the new answers, not tests.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none. No inline `mod tests` change.
- The new tests do not call any `p256` API directly; they use `common/passkey.rs`, which #652
  already migrated to `to_sec1_point` on main.

## 3. Deep Reasoning Audit

### Logic & Architecture
- ADR/matrix after the rebase: `AI/DECISIONS.md` gains exactly one line, the batch 4 ADR,
  appended after the #652 `p256 0.14` ADR (`grep -c 'Remote Passkey Reach'` = 1; the duplicate
  left by the conflict resolution is gone after 396f51a). `AI/VERIFICATION_MATRIX.md` gains one
  component section with RPR1-RPR10 plus RPR7b (11 rows, no duplicate id), after main's SDP30
  row from #652. The diff has no removed line in either file, so no main entry was lost. No
  conflict marker anywhere in the tree.
- Walkthrough `AI/walkthroughs/260_remote_passkey_reach.md` is unique (main has 256 and 271).
- `p256 0.14` fit: the batch touches no `p256`/`ecdsa`/`signature` API and no `Cargo.*`
  file; `webpush.rs` and the test helpers migrated by #652 are outside the diff. `LoadedConfig`
  gains `gates` and is built in one place only (`config.rs:1057`); `LimitKey::FunnelSession`
  becomes a tuple variant and no unit-variant use remains; `SessionCheck` changes return type
  and its only producer is `camera_stream`.
- Scenarios re-checked from round 2: per-caller lock gate (one session cannot rate-limit another
  or the tailnet; table bounded by `MAX_WEB_SESSIONS + 1`); per-session unlock limiter and
  challenge pool with the global cap `MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS` → PASS.
### PAM Concurrency & Deadlines
- No change under `crates/pam`. Lock flow keeps `LOCK_FLOW_DEADLINE_MS`; the camera lock gate
  reuses `fresh_read` (bounded logind calls) → PASS.
### Panic Safety & Fail-Closed
- `kill_switch_engaged` treats any `lstat` error other than NotFound as engaged; a lock-state
  read failure during a view ends it (`SessionUnlocked`); kill switch re-checked right before
  `UnlockSession` and before a stream token is redeemed. No new `unwrap`/`expect`/indexing in
  production code → PASS.
### Test Integrity & Anti-Weakening
- See section 2; RPR7b fails against the round 1 implementation (no stream-time or periodic
  kill-switch check) → PASS.
### Memory, Bounds & Secrets
- Session hashes are redacted in `Debug` of `LimitKey` and `LockCaller`; the `remote lock
  requested` audit line carries no identity; all new maps/vectors are bounded → PASS.
### Supply Chain & Automation
- No dependency, `deny.toml` or workflow change. `scripts/setup.sh` changes one message string.
  `cargo fmt --all --check` passes (build/clippy/test left to CI per owner instruction) → PASS.
### English-Only Policy
- All added text is English → PASS.

## 4. Detailed Findings & Action Items

The round 2 MINOR findings stand unchanged (the code is identical):

- **[MINOR]** `Docs/REMOTE_COMPANION.md:673` — "cannot watch the owner working at the unlocked
  PC" overclaims: a passkey holder can lock remotely, then view the locked session until the
  owner unlocks (ends at the next 5 s check). Name this residual and `allow_lock_funnel = false`.
- **[MINOR]** `crates/remote/src/server.rs` (`camera_stream`) / `crates/remote/src/camera.rs` — the
  lock state is checked at start and then at stream start + 5 s; a session unlocking between
  start and redemption can be viewed for about 5 s. Consider the lock gate before `runtime.begin`.
- **[MINOR]** `crates/remote/src/server.rs:554` — "One fresh view (D8)." now heads the rustdoc of
  `kill_switch_engaged`; `fresh_view` lost its doc line.
- **[MINOR]** `Docs/DISTRIBUTION_DEPLOYMENT.md` wrapper — `${XDG_RUNTIME_DIR:?}` exits without
  starting the locker when unset; add a fallback or a sentence.
- **[SUGGESTION]** File the deferred items (#591 on-screen sign, daemon-side lock-state mirror
  #595, per-session camera challenge pool, permissive `ServerState::new` default) as follow-ups.

No new finding from the rebase.

## 5. Final Verdict

No CRITICAL or MAJOR finding. The rebase kept the batch diff byte-identical in its change lines,
left exactly one batch ADR and one RPR matrix section, lost no main entry, and the batch code does
not touch the `p256 0.14` API surface.

**VERDICT: APPROVED**
