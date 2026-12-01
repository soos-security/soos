# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `fix/remote-passkey-reach`
- **Base (merge-base)**: `a018b15`
- **Reviewed-Diff-Fingerprint**: `3cd934ed400bb754ee99aefc4fb12936d1b2e8991b62e7348034e92c50ec1154`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_remote_passkey_reach.md`, `AI/auditor_constraints_remote_passkey_reach.md`, `AI/tester_contract_remote_passkey_reach.md`, `AI/walkthroughs/260_remote_passkey_reach.md`, `Docs/DISTRIBUTION_DEPLOYMENT.md`, `Docs/REMOTE_COMPANION.md`, `README.md`, `crates/gui/src/onboarding.rs`, `crates/remote/assets/app.js`, `crates/remote/src/audit.rs`, `crates/remote/src/auth.rs`, `crates/remote/src/camera.rs`, `crates/remote/src/challenge.rs`, `crates/remote/src/config.rs`, `crates/remote/src/lib.rs`, `crates/remote/src/main.rs`, `crates/remote/src/server.rs`, `crates/remote/tests/common/camera.rs`, `crates/remote/tests/common/harness.rs`, `crates/remote/tests/remote_reach_tests.rs`, `crates/remote/tests/tailnet_caller_tests.rs`, `scripts/setup.sh`, `tests/invariants/src/lib.rs`, `tests/invariants/src/remote_reach_contract.rs`, `tests/physical/screensaver_test.md`

## 1. Executive Summary

Round 5 (rebind after a register-only rebase). Round 4 approved the batch on merge-base
`5cdd9c8` (tip `5c83604`). The branch was rebased onto `a018b15`, which adds only #658
(batch 7: install lifecycle in packaging, scripts and docs; no `crates/remote` change).
Conflicts were limited to the registers (`AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
the `mod` lines of `tests/invariants/src/lib.rs`) and the two report files. Mechanical
proof: `git diff 5cdd9c8 5c83604` and `git diff a018b15 HEAD`, with both reports excluded
and context, hunk, index, header and blank-only lines filtered, are byte-identical
(1642 change lines each); per-file numstat is identical except `AI/DECISIONS.md`, which
also drops main's single trailing empty line. Every register line the branch adds appears
exactly once in its file (only generic table separators and `#[cfg]` attributes repeat, as
before), and `tests/invariants/src/lib.rs` gains only `mod remote_reach_contract;`.
`cargo fmt --all --check` passes. All findings and verdicts below carry over unchanged.

Previous round summary:

Round 4 (second post-rebase) review of security batch 4 (GitHub #481: findings #517, #591, #595,
#607, #613, #637; caveat #539). Round 3 approved the batch on merge-base `0cd12be` (tip
`d94c008`). The branch was rebased onto `5cdd9c8`, which brings batch 2 (#651: per-login
`LimitKey::Tailnet(TailnetCaller)`, caller-bound tailnet challenge pools) and batch 1 (#656:
`fail_unlock(key, class)`, `audit::lock_requested(path)`). Real code conflicts were resolved
in `crates/remote/src/{auth.rs,challenge.rs,server.rs,audit.rs}`,
`crates/remote/tests/common/harness.rs`, `crates/remote/tests/tailnet_caller_tests.rs` and
`Docs/REMOTE_COMPANION.md`; glue commit `69c1a86`. The full raw diff against the new
merge-base was re-read, and the sorted change lines of `git diff 0cd12be d94c008` and
`git diff 5cdd9c8 HEAD` were compared: every difference is either the excluded plan-evaluator
report, the merge with the batch 1/2 shapes listed below, or reworded doc comments.

## 2. Test Changes

Mechanical listing (step 3) on the frozen patch:

- Test files touched: `crates/remote/tests/common/camera.rs`, `crates/remote/tests/common/harness.rs`
  (two optional `Options` fields, `gates` and `kill_switch`, applied only when `Some`,
  next to batch 2's `extra_logins`; no existing caller changes behaviour), new
  `crates/remote/tests/remote_reach_tests.rs` (RPR1-RPR8, RPR7b), new
  `tests/invariants/src/remote_reach_contract.rs` (RPR9) and its `mod` line, and
  `crates/remote/tests/tailnet_caller_tests.rs` (batch 2 test).
- Removed/changed assertions: one, `tailnet_caller_tests.rs:256`
  (`test_rti2_auth_limiter_keys_are_per_tailnet_caller`):
  `assert!(!auth.locked_out(LimitKey::FunnelSession, t0))` →
  `assert!(!auth.locked_out(LimitKey::FunnelSession([0; 32]), t0))`. Setup-only: the variant
  became a tuple variant in this batch (GitHub #607), the predicate and expected value are
  identical, and an untouched session bucket is still asserted not locked out while tailnet
  caller `a` is. Not a weakening. The other two `^-` hits are documentation table rows of
  `Docs/REMOTE_COMPANION.md`.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none. No inline `mod tests` change.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Limiter keys: `LimitKey::Tailnet(TailnetCaller)` (batch 2) and `LimitKey::FunnelSession([u8; 32])`
  (this batch) coexist; `window()` handles each arm separately. Tailnet keys go straight to the
  map (bounded by the allowed logins); session keys go through `make_room_for_session_key`,
  which drops ended windows, then evicts the oldest session key once `MAX_WEB_SESSIONS`
  remain, and a read with `create = false` never inserts. Both maps are therefore bounded by
  `|allowed_logins| + MAX_WEB_SESSIONS`. `unlock_key()` returns the per-login tailnet key and
  the per-session Funnel key; it is used by unlock options, unlock, register and camera, and
  every `fail_unlock(key, class)` call passes that key. PASS.
- Challenge pools: `(Funnel, Unlock, WebSession(h))` is moved out of `Pool::Authenticated`
  into `Pool::PerSession(h)` (per session `MAX_PENDING_CHALLENGES`, whole pool
  `MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS`, refuse instead of evict), next to batch 2's
  `Pool::Caller`. The session match uses `ct_eq`. The struct doc bound
  `4 × MPC + 2 × MPTC + MPC × MWS + MPALC` matches the pools. PASS.
- Lock gate: `LockGates` keeps one entry per caller (`Tailnet`, or one Funnel session),
  prunes by `MIN_LOCK_INTERVAL_MS`, bounded to `MAX_WEB_SESSIONS + 1`. `lock_route` applies
  `allow_lock` and `allow_lock_funnel` before `lock_flow(shared, class, caller)`, which keeps
  batch 1's single `audit::lock_requested(class)` call; the batch no longer adds its own lock
  audit line (`grep` finds exactly one call site and one `LOCK_META`). PASS.
- Kill switch: `kill_switch_engaged` (lstat, fail closed) is checked in unlock options, unlock
  route, right before `UnlockSession`, camera options, camera start, before a stream token is
  redeemed, and in the periodic view check. Service wires `KILL_SWITCH_PATH` and the
  configured gates (`main.rs:622-623`). PASS.
- Registers: `AI/DECISIONS.md` holds the batch 4 ADR once; no conflict marker in the tree.
### PAM Concurrency & Deadlines
- No change under `crates/pam`. Lock flow keeps `LOCK_FLOW_DEADLINE_MS`; the camera lock gate
  reuses `fresh_read` (bounded logind calls) → PASS.
### Panic Safety & Fail-Closed
- No new `unwrap`/`expect`/indexing in production code; lock-state read failure ends a view
  (`SessionUnlocked`) or refuses a start (`503`); kill-switch `lstat` errors are engaged → PASS.
### Test Integrity & Anti-Weakening
- See section 2: the single changed assertion keeps its predicate and expectation → PASS.
### Memory, Bounds & Secrets
- Session hashes redacted in `Debug` of `LimitKey` and `LockCaller`; the lock audit line
  carries the path class only; the unlock audit line is batch 1's (credential hash, no secret);
  all new maps/vectors bounded → PASS.
### Supply Chain & Automation
- No dependency, `deny.toml` or workflow change. `scripts/setup.sh` changes one message string → PASS.
### English-Only Policy
- All added text is English → PASS.

## 4. Detailed Findings & Action Items

Carried over from rounds 2 and 3 (code unchanged):

- **[MINOR]** `Docs/REMOTE_COMPANION.md` (camera lock rule) — "cannot watch the owner working at
  the unlocked PC" overclaims: a passkey holder can lock remotely, then view the locked session
  until the owner unlocks (ends at the next 5 s check). Name this residual and
  `allow_lock_funnel = false`.
- **[MINOR]** `crates/remote/src/server.rs` (`camera_stream`) — the lock state is checked at
  start and then at stream start + 5 s; a session unlocking between start and redemption can be
  viewed for about 5 s. Consider the lock gate before `runtime.begin`.
- **[MINOR]** `crates/remote/src/server.rs:572` — "One fresh view (D8)." now heads the rustdoc of
  `kill_switch_engaged`; `fresh_view` lost its doc line.
- **[MINOR]** `Docs/DISTRIBUTION_DEPLOYMENT.md` wrapper — `${XDG_RUNTIME_DIR:?}` exits without
  starting the locker when unset; add a fallback or a sentence.
- **[SUGGESTION]** File the deferred items (#591 on-screen sign, daemon-side lock-state mirror
  #595, per-session camera challenge pool, permissive `ServerState::new` default) as follow-ups.

New in this round:

- **[SUGGESTION]** `crates/remote/src/server.rs` (`LockCaller::Tailnet`) — the lock gate keeps
  one bucket for every tailnet login, while batch 2 keys the passkey limiters per login. Harmless
  (2 s interval, lock only), but a per-login `LockCaller::Tailnet(TailnetCaller)` would be
  consistent.

## 5. Final Verdict

No CRITICAL or MAJOR finding. The conflict resolution keeps batch 2's per-login tailnet keys and
caller pools, batch 1's `fail_unlock(key, class)` and single lock audit line, and the batch 4
per-session keys, pools, gates and kill-switch checks; all maps stay bounded and no assertion
was weakened.

**VERDICT: APPROVED**
