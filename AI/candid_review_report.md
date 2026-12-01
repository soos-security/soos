# Candid Review Report

- **Date**: 2026-12-02
- **Target Branch**: `fix/remote-owner-reachability`
- **Base (merge-base)**: `488bcf1`
- **Reviewed-Diff-Fingerprint**: `914af7dd4cddf5277fce36b07c6217c0fe62ed9b554f7a89f60043641fb395d5`
- **Audited Files**: `.agents/skills/dev-workflow/references/project-facts.md`, `AI/DECISIONS.md`,
  `AI/VERIFICATION_MATRIX.md`, `AI/architect_spec_remote_owner_reachability.md`,
  `AI/auditor_constraints_remote_owner_reachability.md`,
  `AI/tester_contract_remote_owner_reachability.md`,
  `AI/walkthroughs/261_remote_owner_reachability.md`, `Docs/REMOTE_COMPANION.md`,
  `android/app/src/main/java/org/soos/remote/ui/SoosApp.kt`, `crates/remote/assets/app.js`,
  `crates/remote/src/auth.rs`, `crates/remote/src/challenge.rs`, `crates/remote/src/lib.rs`,
  `crates/remote/src/routes.rs`, `crates/remote/src/server.rs`,
  `crates/remote/src/websession.rs`, `crates/remote/tests/owner_reachability_tests.rs`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/remote_owner_reachability_contract.rs`

## 1. Executive Summary

Batch 5 of the 2026-11-10 security review (GitHub #482: #600, #614 partly, #615, #641). The diff
adds a per-hint cap on anonymous Funnel connections and releases class permits after an
anonymous served response; keys Funnel limiter windows strictly to sessions present in the
store (`purge_session_windows` replaces the oldest-window eviction); falls back to the anonymous
bucket instead of an all-zero session key; extends the read fetch-metadata gate to
`/api/passkeys`; separates the Funnel SSE cap from the tailnet one; and lets a fresh login of the
same passkey take over that passkey's least recently used session idle for at least 60 s on a
full table. No CRITICAL or MAJOR defect found; two MINOR notes below.

## 2. Test Changes

Mechanical listing on the frozen patch:

- Test files touched: `crates/remote/tests/owner_reachability_tests.rs` (new),
  `tests/invariants/src/remote_owner_reachability_contract.rs` (new), `tests/invariants/src/lib.rs`
  (module registration only).
- Removed/changed assertion lines (`^-` with assert/#[test]): none in test code. The two grep hits
  are a documentation table row (`project-facts.md`) and a `use` line in `server.rs`.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance): none.
- Inline `mod tests` changes: none.
- Within the new file, between the red commit `c8a617d` and HEAD: ROR3 builds the tailnet key with
  `TailnetCaller::of` (the old `LimitKey::Tailnet` without a caller no longer compiles after
  batch 2; same `!locked_out` assertion); ROR8 moves the identical constant predicate into a
  `const { assert!(..) }` block (clippy `assertions_on_constants`); ROR6/ROR7 `READ_PATHS` gains
  `/api/passkeys` (stronger contract). No assertion weakened; no test of another batch touched.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Session takeover (`websession.rs` `create` / `idle_record_of`): tried to evict the owner's
  active session as an attacker. Takeover only happens inside `create`, which is only called
  after a verified UV assertion and counter persistence, and only targets a record whose
  `credential_hash` equals the verified passkey (constant-time compare over every record) and
  whose `last_used` is at least `WEB_SESSION_EVICT_IDLE_MS` old. An attacker without the passkey
  cannot reach `create`; an anonymous caller cannot fill the table. A session of another passkey
  is never evicted (ROR9, ROR10). The `index < len` guard keeps `Vec::remove` panic-free. PASS.
- `purge_session_windows`: windows exist only for hashes in the store; purge runs before any new
  session key is inserted, so `FunnelSession` keys stay <= `MAX_WEB_SESSIONS`. A session removed
  between validation and `record_failure` yields `None` (no-op) — the cookie is dead, so no
  lockout bypass results. `locked_out`/`options_exhausted` with a missing window return `false`,
  same as before for a fresh key. PASS.
- `unlock_key` fallback to `FunnelAnonymous(hint)` removes the shared all-zero bucket. PASS.
- `serve_stream`: Funnel streams always take a `FunnelStreamGuard` before entering (checked the
  `Route::Events` caller) and no longer consume a tailnet slot; compile-time relation
  `MAX_SSE_STREAMS + MAX_FUNNEL_SSE_STREAMS + MAX_CAMERA_VIEWS < MAX_CONNECTIONS` added. PASS.
- `answer` anonymous branch: same encoding as `respond_with`, bounded write, permits released,
  then 100 ms linger. PASS.
- `check_read_fetch_metadata` runs before session/anonymous classification on both paths;
  `Route::Passkeys` is GET/HEAD read-only; absent metadata (native Android) still passes. PASS.

### PAM Concurrency & Deadlines
Not touched (no `crates/pam` change). PASS.

### Panic Safety & Fail-Closed
No `unwrap`/`expect`/indexing added in production; poisoned mutex recovered via
`PoisonError::into_inner`; `saturating_*` arithmetic. No error path leads to an unlock. PASS.

### Test Integrity & Anti-Weakening
See section 2. New tests fail against plausible wrong implementations (e.g. evicting another
passkey's session, sharing the stream cap). `cargo test -p soos-remote --all-features`:
521 passed, 0 failed (re-run by the reviewer). PASS.

### Memory, Bounds & Secrets
Per-hint count table bounded by held global permits (<= 4 entries), entries removed at zero.
`AnonymousPermit` `Debug` names no address. No token, hash or hint is logged; constant-time
compares kept in `idle_record_of` and the existing lookup. PASS.

### Supply Chain & Automation
No `Cargo.*`, workflow or script change. `Option::is_none_or` is within MSRV 1.92. PASS.

### English-Only Policy
No non-ASCII French characters in added lines; code, docs, UI strings in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/websession.rs` (`create` takeover) / `crates/remote/src/challenge.rs:276` —
  pending Funnel unlock challenges of an evicted (or logged-out) session stay counted in the
  `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` total until their TTL, so after a takeover on a table
  whose sessions all hold 4 challenges the new session can get `PoolFull` for up to 120 s. Same
  behaviour as logout before this change; optional follow-up: drop a session's challenges when
  its record leaves the store.
- **[SUGGESTION]** `crates/remote/src/websession.rs` — a device that only keeps an SSE stream open
  (`Touch::Keep`) does not refresh `last_used`, so a new login of the same passkey may take it
  over after 60 s. Same principal with fresh UV, so acceptable; worth one sentence in
  `Docs/REMOTE_COMPANION.md`.

## 5. Final Verdict

**VERDICT: APPROVED**
