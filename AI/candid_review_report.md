# Candid Review Report

- **Date**: 2026-11-20
- **Target Branch**: `fix/remote-passkey-visibility`
- **Base (merge-base)**: `0cce947`
- **Reviewed-Diff-Fingerprint**: `a92e0a8996958ee87fc2f04076e2a9b2d23b6a22026ed66e923f83dfc6594f4a`
- **Audited Files**: `AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`,
  `AI/architect_spec_remote_passkey_visibility.md`,
  `AI/walkthroughs/257_remote_passkey_visibility.md`, `Docs/REMOTE_COMPANION.md`,
  `crates/remote/assets/app.js`, `crates/remote/assets/sw.js`, `crates/remote/src/audit.rs`,
  `crates/remote/src/config.rs`, `crates/remote/src/credentials.rs`, `crates/remote/src/lib.rs`,
  `crates/remote/src/logging.rs`, `crates/remote/src/main.rs`,
  `crates/remote/src/passkey_watch.rs`, `crates/remote/src/push.rs`,
  `crates/remote/src/routes.rs`, `crates/remote/src/server.rs`,
  `crates/remote/tests/activity_push_tests.rs`, `crates/remote/tests/log_filter_tests.rs`,
  `crates/remote/tests/passkey_visibility_server_tests.rs`,
  `crates/remote/tests/passkey_watch_tests.rs`, `packaging/soos-remote.service`,
  `tests/invariants/src/lib.rs`, `tests/invariants/src/remote_passkey_visibility_contract.rs`
  (`AI/plan_evaluator_report.md` is excluded from the fingerprint by the tool)

## 1. Executive Summary

Security review 2026-11-10 batch 1 (GitHub #478; findings #566 `PPHN-01`, #567 `PPHN-02`,
#569 `PPHY-01`, #585 `PUID-01`, #608 `RUNL-02`, #611 `RUNLB-01`). The diff adds a passkey-set
watch (digest baseline next to the store, compared on every fresh parse, at start and after a
registration), an activity Web Push notice (passkey added/removed, accepted Funnel unlock),
`path`/`credential` fields on the login, registration, unlock and new camera-authorized audit
lines, new refusal/lockout/lock audit lines, a fixed `info` log filter plus
`UnsetEnvironment=RUST_LOG`, an authenticated `GET /api/passkeys` with a page card, and
purpose-named passkey prompts plus documentation of sharing and the QR relay.

Every finding of the batch is addressed by code or documentation and has a regression test that
cannot pass on `origin/main` (missing symbols, missing lines, missing notices). Three items of the
batch "What to change" list are not implemented and are recorded with a rationale in the ADR, the
walkthrough and the docs: the Funnel-login and camera-start notices (existing tests pin "no
push" there, so they are correctly raised as owner questions rather than migrated) and the
`enroll-code` step-up (same-uid code can write the store directly, which the #585 verifier notes
also state). No CRITICAL or MAJOR finding. Five MINOR findings below.

Tests run by the reviewer with the lane build environment: `cargo test -p soos-remote` (all
binaries green), `cargo test -p soos-invariants` (928 passed), `cargo clippy -p soos-remote
-p soos-invariants --all-targets -- -D warnings` (clean), `cargo fmt --all -- --check` (clean).

## 2. Test Changes (mechanical listing from step 3)

- Test files touched: `crates/remote/tests/activity_push_tests.rs` (new),
  `crates/remote/tests/log_filter_tests.rs` (new),
  `crates/remote/tests/passkey_visibility_server_tests.rs` (new),
  `crates/remote/tests/passkey_watch_tests.rs` (new),
  `tests/invariants/src/remote_passkey_visibility_contract.rs` (new),
  `tests/invariants/src/lib.rs` (one `mod` declaration added).
- Removed or changed assertions (`^-` with `assert`/`#[test]`/`proptest!`/`should_panic`): **none**.
- New escape hatches (`#[ignore]`, `#[cfg(any())]`, `should_panic`, tolerance, epsilon): **none**.
- Inline test modules added or removed: **none**.
- The batch-3 default migration exception is not used. No existing test was modified.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Direct store edit while the service runs: the next store read (any Funnel request, including
  the attacker's own `login/options`) parses the new file, `PasskeyWatch::observe` diffs the
  digest sets and calls the sink once; the in-memory set moves on so a second read reports
  nothing. Covered by `test_rpv_direct_store_edit_pushes_one_notice`. PASS.
- Edit while stopped: `serve` starts the push runtime before `Shared::new` and then calls
  `revoke()` (which loads the store), so the notice is queued while `is_active()` is already true
  and picked up by the dispatcher spawned afterwards. Covered by
  `test_rpv_change_while_stopped_is_reported_at_start`. PASS.
- Store deleted: `observe(&[])` reports every passkey as removed. PASS.
- Baseline missing → recorded silently; unreadable/symlink/insecure → empty known set (fail-loud);
  write failure ignored but the change is still reported. Same-uid rewrite or deletion of both
  files is the documented residual (ADR item (2), Docs section 8). PASS.
- Funnel unlock notice only on `Ok(())` from `unlock_session`; tailnet unlock and Funnel login
  send none (asserted). PASS.
- `/api/passkeys` is not in `is_funnel_public`, so an anonymous Funnel caller gets
  `403 login_required`; output never includes id, key, handle, counter or transports. PASS.
- Lockout line: emitted only when the counted failure makes `locked_out` true; once locked out
  the route returns `429` before any counted failure, so the transition is reported once (a
  concurrent race could emit two lines; see MINOR 4).
- Fix-design caveats: no `require_device_bound`, no AAGUID policy (both flagged unsafe/
  impractical by the verifiers); unlock notice reverses the documented section 9 scope through a
  new ADR, as the #566 caveat requires; the batch issue itself asks for this notice. Funnel-login
  and camera notices are left as owner questions because existing tests pin "no push" (correct
  under the zero-test-weakening rule). `enroll-code` step-up deferred with the #585 verifier's
  rationale (a polkit gate alone is bypassed by a direct store write). Accepted.

### PAM Concurrency & Deadlines

- `crates/pam` untouched. `soos-remote` changes add one `std` mutex held without `.await`
  (`note_activity`, `activity_due_at`, dispatcher take) and a lock-free `AuditGate`. The sink runs
  synchronously under the `auth` tokio mutex and only does an audit emit plus a non-blocking queue;
  the baseline write is a bounded atomic write of at most 1 KiB, same class as the existing store
  writes under that lock. PASS.

### Panic Safety & Fail-Closed

- No `unwrap`/`expect`/`panic!`/indexing in the new production code (`digest_of` uses
  `as_chunks` and checked arithmetic, `encode_baseline` uses `unwrap_or_default` then refuses an
  empty buffer). `AuditGate::pass` uses `try_from(...).unwrap_or(u64::MAX)` (not a panic).
- No error is converted to success: a store error on `/api/passkeys` is `503`; an unreadable
  baseline reports more, never less; nothing touches authentication decisions. PASS.

### Test Integrity & Anti-Weakening

- Step 3 listing clean (section 2). New tests would fail on `origin/main`: `service_filter`,
  `PasskeyWatch`, `credential_fingerprint`, `activity_payload`, `PASSKEY_BASELINE_FILE_NAME` do not
  exist there, and the server tests assert lines and notices the old code never produces.
  `test_rpv_service_filter_ignores_rust_log` exercises `off`, `warn`, a target-only directive,
  `trace` and `soos_remote=error`. PASS, except the missing behavioural test of
  `camera view authorized` (MINOR 3).

### Memory, Bounds & Secrets

- Baseline bounded by `MAX_PASSKEY_BASELINE_BYTES` with a compile-time check against
  `MAX_PASSKEYS * 67 + 64`; parse refuses more than `MAX_PASSKEYS`, duplicates and non-hex. Read
  through `read_owned_file` (owner, mode, no symlink), written through `write_atomic` (0600); the
  symlink test asserts the target is never written. PASS.
- Logged/pushed data: 8-hex fingerprint (already printed by `passkeys list`), path class, counts.
  The server test asserts the log never contains the credential id (b64 or hex), the user handle,
  the login, the address or the session id. The push payload carries counts only. PASS.

### Supply Chain & Automation

- No `Cargo.*`, `deny.toml`, `.github/`, `scripts/` or hook change. `packaging/soos-remote.service`
  gains `UnsetEnvironment=RUST_LOG` only. `slice::as_chunks` is stable since 1.88, below the
  workspace MSRV 1.92. PASS.

### English-Only Policy

- Code, comments, docs, ADR, walkthrough and commit message are English. No owner-host material:
  the only host-like string, `pc.tail1234.ts.net`, is the existing synthetic fixture already used
  on `origin/main`. No content from private review material. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/push.rs:1697-1715` — `note_activity` was inserted between the
  doc comment of `offline_sink` and its function: `note_activity`'s rustdoc now starts with "The
  back-online notice sink handed to the offline runtime…" and `offline_sink` has no doc. Move
  lines 1697-1698 back above `offline_sink`.
- **[MINOR]** `Docs/REMOTE_COMPANION.md` section 2 (first changed hunk) — "Denials log their
  reason class only, at `debug`" is now contradicted by the `warn` lines `remote unlock refused` /
  `remote unlock locked out` in the table right below. Reword (e.g. "Other denials …").
- **[MINOR]** `crates/remote/src/server.rs:2600` — the new `camera view authorized` audit line
  (ADR item (4)) has no behavioural test (only a docs-string check in the invariant contract);
  add an assertion of its `path`/`credential` fields to a camera-start test. It is also emitted
  before the view-token RNG step, so a `503` after it leaves an "authorized" line followed by
  `camera view refused` (acceptable, worth a doc sentence).
- **[MINOR]** `crates/remote/src/server.rs` `AuditGate` / `fail_unlock` — the refusal rate gate
  is shared across path classes, so a tailnet refusal can suppress a Funnel refusal line for 5 s;
  and two concurrent counted failures can both observe the lockout transition and log it twice.
  Both are cosmetic for an audit trail; consider one gate per `PathClass`.
- **[MINOR]** `crates/remote/src/push.rs` `send_activity` / `passkey_watch.rs` `observe` — the
  baseline moves on before delivery, and an activity notice gets one attempt with no retry, so a
  sender outage at that moment loses the only push about a planted passkey (the `WARN` line
  remains). Documented as a design choice; consider a retry like the back-online notice in a
  follow-up.

## 5. Final Verdict

No CRITICAL or MAJOR finding; the MINOR items may be fixed in this PR (which requires a new
review round) or tracked as follow-ups.

**VERDICT: APPROVED**
