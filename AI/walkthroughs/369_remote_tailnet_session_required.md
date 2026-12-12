# Walkthrough 369 — A web session is required on the state-changing tailnet routes

- **Date**: 2026-12-12
- **Issue**: GitHub #751 (second half of remedy (a) of security review 2026-11-10 finding RIDN-01,
  GitHub #601; tracking #477) — **Branch**: `fix/remote-tailnet-session-required`
- **Owner decisions**: 2026-12-10, #601 Q1 (a) (both remedies) and Q2 (a) (state-changing routes
  only); the three questions of #751 were decided under the owner's overnight authorization of
  2026-12-11 (section 5)
- **Matrix criteria**: RTSR1 to RTSR8; ADR 2026-12-12 "A Web Session Is Required on the
  State-Changing Tailnet Routes"
- **Number**: 369, free on `main` and unused by every open pull request (assigned by the batch
  workflow).

## 1. Context

Walkthrough 345 closed the local-account path of RIDN-01: a tailnet request forwarded from one of
the PC's own addresses is refused. The owner chose both remedies, so the second one is the defence
in depth should that address check ever be bypassed: the routes that change state must need a web
session on the tailnet too, as they already do on Funnel. Login and logout were Funnel-only, so the
tailnet had no way to obtain a session.

## 2. Change

- **`crates/remote/src/routes.rs`**: `requires_tailnet_session(route)` names the eight guarded
  routes: lock, alerts ack, push subscribe, unsubscribe and test, camera stop, ring stop and
  intruder arm.
- **`crates/remote/src/server.rs`**:
  - the session cookie hash is read on both paths;
  - after the Funnel session step, a tailnet request with `rp_id` configured validates a presented
    cookie (only on the guarded routes, the auth state, the login verification and the logout) and
    a guarded route without a valid session answers `403 login_required` before any route work;
  - `RequestContext::tailnet_session` holds that session apart from the Funnel `session`, so limiter
    keys, challenge bindings, the camera view owner, the ring watcher and the event stream of a
    tailnet caller do not change;
  - `login_options`, `login_verify` and `logout` serve the tailnet: `login_key()` and
    `login_binding()` give the caller's own `LimitKey::Tailnet` and `ChallengeBinding::Tailnet`
    (Funnel keeps the anonymous bucket and its body-read reservation); `web_session()` lets logout
    and a repeated login drop the presented session on either path; the audit line names the path;
  - `GET /api/auth/state` on the tailnet adds `session_required` and `session`.
- **`crates/remote/src/challenge.rs`**: the tailnet `Login` purpose joins the per-caller pool.
- **`crates/remote/assets/app.js`**: Sign out is shown on the tailnet once a session is held. The
  sign-in screen already opened on `login_required`.
- **Docs**: `Docs/REMOTE_COMPANION.md` (section 2 trust model, the iPhone Lock PC shortcut, the HTTP
  surface table, the residual on remote lock).

## 3. Tests

- `crates/remote/tests/tailnet_session_tests.rs` (RTSR1 to RTSR8), written first; it did not
  compile against `main` (no `requires_tailnet_session`).
- Test migration (the behaviour the issue requires): the only changed assertion is the tailnet
  login options in `direct_biometric_tests::test_rdb_login_options_never_name_a_credential`
  (`403 forbidden` became `200` with the discoverable keys; its no-credential-id check is kept).
- Setup-only changes, no assertion changed: the shared harness gained `Via::TailnetSession`,
  `Harness::tailnet_session`, `sign_in_tailnet`, `try_sign_in_tailnet` and `signed_in`, and a
  `tailnet_cookie` field that `request`, `send` and `hold` add to tailnet requests; the start
  functions of the alerts, Android push, push, offline, passkey-visibility, camera, ring and
  intruder suites sign the tailnet caller in, as the web app now does; `server_tests.rs` signs in
  from its own harness and adds the cookie to its identity and Serve heads; individual tests sign
  in where they start the shared harness with `rp_id` (capacity, camera, reach, audit lines).
  Three setup adjustments follow from the sign-in itself: the alerts RNG-failure cases fail only the
  8-byte epoch draw (so a challenge and a token can still be drawn), the paced camera-options rounds
  start one options window later, and the audit-line count of `test_rpv_audit_lines_*` starts its
  capture after the sign-in.

## 4. Audit notes

- No `unwrap`/`expect` in production code; the guard runs before CSRF, limiters, logind, bodies
  and stores, so a refused request costs one session lookup at most.
- The cookie is never logged; the refusal logs a fixed `debug` line.
- The self-origin refusal still runs first (RTSR8).
- A tailnet login failure counts on the caller's own key, shared with its unlock lockout (fail
  closed), and its options use the same limiter.

## 5. Decisions taken (owner asleep, overnight authorization)

- **Q1** (test migration): applied, as the issue requires; one assertion migrated (section 3).
- **Q2** (`rp_id` unset): the guarded routes keep their one-tap tailnet behaviour. Without `rp_id`
  no passkey and so no session can exist, `scripts/setup.sh` always writes `rp_id`, and refusing
  would remove the remote lock, a protective action, from such hand-written configurations.
- **Q3** (ring stop, intruder arm): they follow the rule.

## 6. Verification

`cargo fmt --all -- --check`; `cargo clippy --locked -p soos-remote -p soos-invariants
--all-targets --all-features -- -D warnings`; `cargo test --locked -p soos-remote --all-features`;
`cargo test --locked -p soos-invariants --all-features`. The full workspace gate runs in the pull
request CI.
