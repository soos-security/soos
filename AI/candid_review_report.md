# Candid Review Report

- **Date**: 2026-12-01
- **Target Branch**: `fix/remote-passkey-visibility`
- **Base (merge-base)**: `a8a26a5`
- **Reviewed-Diff-Fingerprint**: `dd49bcb68dc280abde5d4c38b7336be7ae2ffa026adaf2e5d04e8a9f70734442`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_remote_passkey_visibility.md`, `AI/walkthroughs/257_remote_passkey_visibility.md`,
  `Docs/REMOTE_COMPANION.md`, `crates/remote/assets/app.js`, `crates/remote/assets/sw.js`,
  `crates/remote/src/audit.rs`, `crates/remote/src/config.rs`, `crates/remote/src/credentials.rs`,
  `crates/remote/src/lib.rs`, `crates/remote/src/logging.rs`, `crates/remote/src/main.rs`,
  `crates/remote/src/passkey_watch.rs`, `crates/remote/src/push.rs`, `crates/remote/src/routes.rs`,
  `crates/remote/src/server.rs`, `crates/remote/tests/activity_push_tests.rs`,
  `crates/remote/tests/log_filter_tests.rs`, `crates/remote/tests/passkey_visibility_server_tests.rs`,
  `crates/remote/tests/passkey_watch_tests.rs`, `packaging/soos-remote.service`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/remote_passkey_visibility_contract.rs`

## 1. Executive Summary

Rebind after the rebase onto `origin/main` `a8a26a5` (adds #657, #651, #649, #650, #659). The
previous APPROVED review (pre-rebase tip `f1162c6`, merge-base `0cd12be`) is carried over
because the change set is proven identical: `git diff 0cd12be f1162c6` and `git diff a8a26a5
HEAD`, excluding the two reports and ignoring context, hunk, index and header lines, are
byte-identical over the same 26 files (one blank line before this branch's section of
`AI/VERIFICATION_MATRIX.md`, lost while resolving the append-only conflict, was restored).
Batch 2 (#651) changed `crates/remote` under this diff: `LimitKey::Tailnet` now carries a
`TailnetCaller`, `ChallengeBinding::Tailnet` was added, `RequestContext` gained `tailnet`, and
the harness `Options` gained `extra_logins`. This branch never names `LimitKey::Tailnet`; its
`fail_unlock(key, class)` receives `ctx.unlock_key()` (now the per-login key, so the lockout
audit line follows the per-login limiter), and its new tests build `Options` with
`..Options::funnel()` / `..Options::passkeys()` and a full `RemoteConfig` in
`activity_push_tests.rs` whose fields main did not change. `cargo test -p soos-remote
--all-features` on the rebased tree: 49 test binaries, 493 passed, 0 failed, 0 ignored.

Original review summary follows.

Fresh, independent review after the rebase onto `origin/main` `3f7fbf5` (the previous report's
fingerprint is void). The diff implements security review batch 1 (GitHub #478, findings #566,
#567, #569, #585, #608, #611) in `crates/remote` only: a passkey-set watch with a persisted
baseline (`remote-passkeys-seen.json`), a counts-only activity Web Push notice (passkey added or
removed, accepted Funnel unlock), attributed audit lines (`path`, 8-hex `credential`
fingerprint), new refusal / lockout / lock audit lines, a log filter fixed in code plus
`UnsetEnvironment=RUST_LOG`, an authenticated `GET /api/passkeys`, a passkeys card and
purpose-named passkey prompts in the web app, and documentation. No PAM, FFI, daemon or protocol
code is touched. No existing test is modified. `cargo test -p soos-remote`, `cargo test -p
soos-invariants` (929 passed), `cargo fmt --check` and `cargo clippy -p soos-remote -p
soos-invariants --all-targets -D warnings` are green in this worktree.

Two items of the issue's "What to change" list are not implemented and are closed with a written
rationale in ADR 2026-11-20 item (3) and (7): the Funnel login and camera-start notices (existing
owner-decision tests pin "no push" there) and the `enroll-code` step-up (same-uid code can write
the store directly, as the #585 verifier notes also state). The issue's definition of done allows
a written rationale; these are recorded as owner follow-ups, not defects of this diff.

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: four new files under `crates/remote/tests/`, one new invariant module
  `tests/invariants/src/remote_passkey_visibility_contract.rs`, and `tests/invariants/src/lib.rs`
  (seven added lines: the `mod` declaration and its doc comment).
- Removed or changed assertions / `#[test]` / `proptest!` / `#[should_panic]`: **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): **none**.
- Inline `mod tests` added or removed: **none**.
- Every removed line of the patch under a test path: **none**.

Conclusion: no test weakened. The new tests reference new public items (`service_filter`,
`PasskeyWatch`, `diff_passkey_sets`, `activity_payload`, `Route::Passkeys`, new audit lines), so
they fail (do not compile or assert) without the production change.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Direct file edit while running (PUID-01): `test_rpv_direct_store_edit_pushes_one_notice`
  writes a planted record, triggers one store read, and asserts exactly one `WARN passkey set
  changed added=1 removed=0` line and one activity push; later reads report nothing. PASS.
- Registration (PPHY-01): `update_locked` clears the cache, then `register_verify` calls
  `auth.revoke()`, which re-reads the store, so the watch sees the new id at once
  (`test_rpv_registration_pushes_passkey_added`). PASS.
- Change while stopped: `serve` calls `revoke()` once before accepting requests; the baseline
  diff reports it (`test_rpv_change_while_stopped_is_reported_at_start`). Push is active at that
  point (`PushRuntime::active` is set at construction, before `Shared::new`). PASS.
- Baseline edge cases: missing → silent record; malformed, oversized, wrong owner/mode, symlink →
  empty set, everything reported as added and the file rewritten; duplicate digests rejected;
  `MAX_PASSKEYS * 67 + 64 <= 1024` const-asserted. PASS.
- Funnel vs tailnet unlock: only `PathClass::Funnel` queues a notice, and only after
  `unlock_session` returned `Ok`; merging within 60 s is tested. PASS.
- `/api/passkeys` gating: not in `is_funnel_public`, so an anonymous Funnel caller gets `403
  login_required` (tested); `GET|HEAD` only, `405` otherwise (tested); response carries number,
  time, backup class and fingerprint only (tested against id, key, handle, transports). PASS.
- Scope: everything is in `crates/remote`, its docs, unit file and invariants; no unrelated
  change. PASS (deferrals noted in section 1).

### PAM Concurrency & Deadlines

Not affected: no file under `crates/pam` changes. The new code runs in the Tokio companion. The
passkey-change sink runs under the auth mutex but does only a tracing call and a `std` mutex
plus `Notify` (no await, no I/O beyond the baseline write that shares the existing synchronous
store-read pattern). PASS.

### Panic Safety & Fail-Closed

- No new `unwrap`/`expect`/`panic!`/indexing in production code (`grep` of added lines outside
  `tests/`); `encode_baseline` uses `unwrap_or_default` and the empty result is refused before
  writing; `digest_of` uses checked arithmetic and `as_chunks`.
- No error path reaches an unlock or a `200`: a store error on `/api/passkeys` is `503
  store_unavailable` (tested); a baseline read error only widens what is reported; a baseline
  write error is ignored without changing authorization. PASS.

### Test Integrity & Anti-Weakening

See section 2. Scenarios tried: the refusal audit gate (two rejected unlocks in one interval →
one line; after the interval → a second line; lockout transition → exactly one `locked out`
line; `429` refusals rate gated), the forbidden-value scan of captured logs (credential id in
base64url and hex, user handle, login, IP, session id). These tests would fail against an
implementation that logs every refusal, logs the id, or skips the lockout line. PASS.

### Memory, Bounds & Secrets

- Audit lines carry only `path` (fixed vocabulary), an 8-hex prefix of SHA-256(credential id)
  already printed by `passkeys list`, and counts. The push payload carries counts only, through a
  fixed sentence vocabulary; generic previews hide even those. PASS.
- Baseline file: read through `read_owned_file` (owner, mode, no-follow, size bound), written
  through `write_atomic` under a checked parent directory, `0600` (tested, symlink tested). PASS.
- Pending activity notice is a single merged `Option`, counts saturate; the dispatcher sends one
  attempt per subscription with no retry or carry. Bounded. PASS.

### Supply Chain & Automation

No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. The unit file only adds
`UnsetEnvironment=RUST_LOG`. PASS.

### English-Only Policy

All added code, comments, docs, commit messages and report text are English; no non-ASCII
French text in the added lines. No owner-host data: the only host-like string is the synthetic
`pc.tail1234.ts.net` fixture. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/server.rs` (`fail_unlock` and the rejected branch of
  `unlock_route`) — "on the transition" is evaluated per request under the auth mutex, but the
  initial `locked_out` check and the failure recording are not one critical section; two
  concurrent failing requests that both pass the entry check can each see `locked_out == true`
  after recording and emit two `remote unlock locked out` lines. Bounded by the connection
  permits; consider returning the transition from `record_failure` (was-not-locked → locked).
- **[MINOR]** `crates/remote/src/audit.rs` `emit_attributed` — recomputes the 8-hex fingerprint
  inline instead of reusing `credentials::credential_fingerprint`; two sources of truth for a
  value the docs promise is identical to `passkeys list` (currently equal, and pinned by
  `test_rpv_credential_fingerprint_is_the_list_digest_prefix` plus the audit test).
- **[MINOR]** `crates/remote/src/passkey_watch.rs` — a missing baseline is recorded silently, so
  a same-uid process that deletes the baseline and adds a passkey before a service restart stays
  silent. Documented as the same-uid residual (ADR 2026-11-20 item (2), docs section 8); the
  structural fix is the dedicated service uid follow-up of #585.
- **[MINOR]** Issue #478 scope — Funnel login and camera-start notices and the `enroll-code`
  step-up are deferred with a written rationale (ADR 2026-11-20 items (3) and (7)). Keep #478
  open or file follow-ups so the owner decides them; do not close the sub-issues as fully fixed.
- **[SUGGESTION]** `crates/remote/src/server.rs` `AuditGate` — doc comment says "tokio clock";
  it is (`tokio::time::Instant` is imported), fine; a unit test of the gate in isolation would
  make the interval semantics explicit.

No CRITICAL or MAJOR finding.

## 5. Final Verdict

**VERDICT: APPROVED**
