# Candid Review Report

- **Date**: 2026-12-12
- **Target Branch**: `fix/remote-sessions-batch`
- **Base (merge-base)**: `9f73030c` (re-bound after the rebase onto #774; added and removed lines byte-identical to the diff reviewed at `2d0a0ed8`, no rebase damage)
- **Reviewed-Diff-Fingerprint**: `3d4cda143ae129d643948485f5340782368bcfaa7f32d2137a15500e18bc3953`
- **Audited Files**: AI/DECISIONS.md, AI/VERIFICATION_MATRIX.md, AI/architect_spec_remote_sessions_revoke.md,
  AI/walkthroughs/367_locked_hint_wrapper_yields_to_running_locker.md, AI/walkthroughs/368_remote_sessions_revoke_all.md,
  AI/walkthroughs/369_remote_tailnet_session_required.md, AI/walkthroughs/370_remote_session_clock_flake.md,
  Docs/DISTRIBUTION_DEPLOYMENT.md, Docs/REMOTE_COMPANION.md, README.md, crates/remote/assets/app.js,
  crates/remote/src/{audit,challenge,lib,main,routes,server,sessions_revoke,websession}.rs,
  crates/remote/tests/{alerts_server,android_app,android_push,auth_capacity,auth_server,auth_store,battery_server,
  camera_server,direct_biometric,intruder_phone,lock_screen_reresolve,offline_server,passkey_visibility_server,
  phone_command,push_server,remote_reach,server,tailnet_session}_tests.rs,
  crates/remote/tests/common/{camera,harness,intruder,ring}.rs, tests/invariants/src/{lib,remote_passkey_contract,
  remote_reach_contract,remote_sessions_revoke_contract}.rs, tests/physical/screensaver_test.md

## 1. Executive Summary

Five changes in `soos-remote`: #539 (docs + invariant RLH1: the LockedHint wrapper leaves when a
locker already runs), #749 (`soos-remote sessions revoke-all` via a content-free request file in
the `0700` socket directory), #751 (with `rp_id` configured, eight state-changing tailnet routes
need a web session; tailnet login/logout served), #769 (injectable web-session clock for tests)
and the combination fix (revocation counts on the injected clock). No CRITICAL or MAJOR defect
was found. Two MINOR and two SUGGESTION items are listed. No PAM, daemon or unsafe code is touched.

## 2. Test Changes

Mechanical listing from `target/candid_diff.patch`:
- Removed/changed assertion lines: exactly one, `crates/remote/tests/direct_biometric_tests.rs`
  `test_rdb_login_options_never_name_a_credential`: tailnet `assert_result(&tailnet, 403, "forbidden")`
  becomes `200` with `json_keys == LOGIN_KEYS` and the kept `assert_no_id(&tailnet, …)`. Justified:
  #751 (ADR 2026-12-12 "A Web Session Is Required on the State-Changing Tailnet Routes" item 3)
  requires the login ceremony on the tailnet; the test's security property (login options are
  discoverable and never name a credential id) is still asserted on both paths, and the key-set
  check is stronger than before. Patch line 922 is a doc comment in `server.rs`, not a test.
- New escape hatches (`#[ignore]`, `should_panic`, tolerance, epsilon): none.
- Inline `mod tests` changes: none.
- Other test-file edits are setup only: literal `Harness { … }` constructors gain
  `tailnet_cookie: Mutex::new(None)` and a `sign_in_tailnet()` call; `Harness::send`/`request`/held
  requests carry the tailnet cookie once signed in; `server_tests.rs` adds a thread-local cookie to
  `with_identity`; `passkey_visibility_server_tests` opens the tailnet session before
  `capture_logs()` so the counted audit lines stay the test's own (assertions unchanged);
  `alerts_server_tests` replaces `failing_random` by `failing_epoch_random` (fails every 8-byte
  draw, i.e. the alerts epoch, so the "RNG failure is unavailable" and "source never used" checks
  still bite on the alerts path while the login can draw its challenge and token);
  `intruder_phone_tests` uses `signed_in(&Via::Tailnet)`; the harness session clock is pinned to
  the paused tokio clock (#769). No assertion was removed or relaxed by these edits.
- New tests: `tailnet_session_tests.rs` RTSR1–RTSR8 (exhaustive route classification, `403
  login_required` on all eight routes without a session, reads open, login opens, rejected login
  issues no cookie, auth state and logout, no-`rp_id` one-tap, self-origin refusal first),
  `auth_server_tests`/`auth_store_tests` revoke-all cases, invariants RSR, WSCK3, RLH1.

## 3. Deep Reasoning Audit

### Logic & Architecture
- Route coverage (#751): enumerated every `Route` variant. State-changing POSTs: Lock, Unlock,
  LoginOptions/Verify, Logout, UnlockOptions, Register*, AlertsAck, Push{Subscribe,Unsubscribe,Test},
  CameraOptions/Start/Stop, RingOptions/Start/Stop, IntruderArm, IntruderDisarm(+Options),
  LostMode(+Options). The guarded set covers every one without a per-action proof; Unlock,
  CameraStart, RingStart, IntruderDisarm and LostMode verify a fresh UV passkey assertion,
  Register* needs the enrollment code, the *Options routes only issue bounded challenges. RTSR1
  pins the classification exhaustively. PASS.
- Bypass attempts: (a) no cookie → 403 before CSRF, limiter, logind or body read; (b) forged or
  expired cookie → `validate_session` returns `None` → 403; (c) cookie on a request forwarded
  from the host → self-origin refusal still runs first (RTSR8); (d) `rp_id` cannot be unset by a
  caller; (e) `GET` on a guarded path resolves to `MethodNotAllowed`, no effect. A Funnel session
  works on the tailnet and vice versa; both required a passkey assertion and the tailnet login
  additionally the tailnet identity, so no escalation. PASS.
- No-`rp_id` exemption: without `rp_id` no passkey can be registered, so no session can exist;
  requiring one would make remote lock (protective) unreachable. Documented in the ADR item 4 Q2
  and `Docs/REMOTE_COMPANION.md`, asserted by RTSR7. `scripts/setup.sh` always writes `rp_id`. PASS.
- Tailnet login rate limiting: `LimitKey::Tailnet(caller)` (shared with the unlock lockout),
  `locked_out` checked before verification, challenges in the bounded `Pool::Caller`
  (`MAX_PENDING_TAILNET_CHALLENGES`) bound to `ChallengeBinding::Tailnet(caller)`; the Funnel
  anonymous bucket and body-read reservation stay Funnel-only. PASS.
- Revoke-all (#749): `take_revoke_request` is one `unlink` (a symlink is removed, never followed;
  the content is never read); it runs under the auth lock before every session validation, SSE
  keep-alive and at start; `Taken` → clear the store + one WARN audit line with a count; `Stuck`
  (directory, EIO) → every session ends at every validation (fail closed), audited only when
  `ended > 0`, so anonymous requests cannot flood the journal (a flood needs successful logins,
  themselves rate-limited). Writer: `prepare_socket_dir` (O_NOFOLLOW, owner check, 0700) then
  `write_atomic` (temp + rename, 0600); root refused by `main`. A concurrent write and unlink only
  race on the final name; no race grants anything. PASS.
- Session clock (#769): `session_time` returns the production `suspend_aware_now()` reading
  unless the hook is set; `ServerState::new` sets `None`; `main.rs` never calls the hook (WSCK3).
  Login creation, validation, keep-alive and the revocation count use the same `now`. PASS
  (see SUGGESTION 1).
- #539: docs and a static invariant only; the residual non-atomic `pgrep` is fail closed. PASS.

### PAM Concurrency & Deadlines
- `crates/pam` untouched. PASS (not applicable).

### Panic Safety & Fail-Closed
- New production code has no `unwrap/expect/panic` or indexing; only
  `u64::try_from(..).unwrap_or(u64::MAX)`. Every new failure path refuses (403, Stuck → revoke).
  No path from an error to an allowed state change. PASS.

### Test Integrity & Anti-Weakening
- See section 2. The single changed assertion is required by #751 and keeps its property. The
  setup migration (signing in) could hide guarded routes being open without a session, but RTSR2
  asserts exactly that refusal with `rp_id`. PASS.

### Memory, Bounds & Secrets
- Request file: fixed 31-byte line, never read back. The audit line carries a count only; the
  `Stuck` debug line names nothing; the tailnet refusal log carries no cookie. Session store cap
  unchanged (4); `revoke_all` is O(n ≤ 4). PASS.

### Supply Chain & Automation
- No `Cargo.*`, `deny.toml`, `.github/` or `scripts/` change. PASS.

### English-Only Policy
- All code, comments and docs in English. PASS.

## 4. Detailed Findings & Action Items

- **[MINOR]** `crates/remote/src/main.rs:124`, `:134`, `:375`, `crates/remote/src/sessions_revoke.rs:6`,
  `AI/DECISIONS.md` (#749 ADR item 1, "never touches … the tailnet path") — after #751 the same
  session store holds tailnet web sessions and `revoke-all` ends them too. The CLI help, the
  printed message and the module doc still say "every Funnel web session". The behaviour is
  correct (and safer); reword to "every web session (Funnel and tailnet)".
- **[MINOR]** `crates/remote/src/server.rs:819` — a `Stuck` request entry is reported only at
  `debug`, invisible under the fixed `info` service filter; the owner sees only repeated
  `web sessions revoked ended=1` WARN lines after each login, without the cause. Consider one
  value-free WARN per transition into the stuck state.
- **[SUGGESTION]** `crates/remote/src/server.rs:502` — `with_session_clock` is a public,
  non-feature-gated builder (same pattern as `with_unix_clock`); "test-only" is enforced by the
  static contract WSCK3 on `main.rs`, not by the compiler. A `test-hooks` cargo feature would make
  it impossible to enable in a production build.
- **[SUGGESTION]** `crates/remote/src/routes.rs:224` — on the tailnet with `rp_id`, `CameraStop`
  and `RingStop` need a session while their start needs only a passkey assertion, so a phone that
  started a ring or camera view without signing in must sign in to stop it early. Both are
  time-bounded and this follows owner decision #751 Q3; consider noting it in the user docs.

## 5. Final Verdict

**VERDICT: APPROVED**
