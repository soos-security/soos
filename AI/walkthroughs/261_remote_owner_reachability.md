# Walkthrough 261 — Keep the Remote Companion Reachable for Its Owner Under Load

- **Date**: 2026-11-20
- **Issue**: GitHub #482 (security review 2026-11-10 batch 5, tracking #477; findings #600
  `RHTTP-01`, #614 `RWAN-01`, #615 `RWEB-01`, #641 `XDOS-02`; no backlog id) — **Branch**:
  `fix/remote-owner-reachability`
- **Matrix criteria**: ROR1–ROR13 (ROR14 owner question, ROR15 browser bench follow-up)
- **ADR**: "[2026-11-20] Owner Reachability of `soos-remote` Under Load" (amends items (3), (5),
  (7) and the accepted risks of the 2026-10-06 Funnel and passkey ADR)

## 1. Context & Objectives

Batch 5 groups four availability findings of `soos-remote` that let someone keep the owner away
from their own PC without ever unlocking it (attack chains CH-REMOTE-02, -04 and -06):

- #600: one Internet client could pin the 4 anonymous Funnel slots by not reading served
  responses (each kept its slot through the 2 s close linger), so the owner's sign-in got
  `503 busy`. The 2026-10-06 ADR accepted this for "a distributed attacker" only.
- #614: every Funnel session shared one limiter key and one unlock and camera challenge pool, so
  a stolen session cookie could lock the owner's own phone out of unlock and camera view.
- #615: the tailnet identity header is ambient; a cross-site page could open the event stream as
  the owner and hold its 4 global slots, and the page then showed "Unreachable" and disabled
  Lock now.
- #641: the 4 web sessions were never evicted, and the Android app loses its cookie with its
  process, so a few app restarts locked the owner out of Funnel sign-in for 15 minutes.

## 2. Architect Design

Spec `AI/architect_spec_remote_owner_reachability.md`. Constants in `crates/remote/src/lib.rs`:
`MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT` = 2, `WEB_SESSION_EVICT_IDLE_MS` = 60 000,
`MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` = 16, plus the compile-time bounds
`PER_HINT < MAX_ANONYMOUS_FUNNEL_CONNECTIONS`, `WEB_SESSION_EVICT_IDLE_MS < WEB_SESSION_IDLE_MS`
and `MAX_SSE_STREAMS + MAX_FUNNEL_SSE_STREAMS + MAX_CAMERA_VIEWS < MAX_CONNECTIONS`.

- `answer()` releases every class permit of an anonymous served Funnel response after the bounded
  write and lingers 100 ms (caveat G202-02: releasing the permits alone would have pinned the 16
  global permits instead); `Capacity::enter_anonymous_from(hint)` returns an `AnonymousPermit`
  holding the global permit and one per-hint reservation.
- `LimitKey::FunnelSession([u8; 32])`; windows only for sessions present in the store, purged
  when one is created. The `(Funnel, Unlock)` pool counts per `WebSession` binding.
- `routes::check_read_fetch_metadata` gates the nine API read routes before session validation;
  `serve_stream` takes a tailnet slot only for tailnet streams.
- `WebSessionStore::create` evicts the least recently used record of the same credential idle for
  a minute (constant-time credential comparison).
- `app.js` polls the status once its `EventSource` is `CLOSED`; the web and Android
  `too_many_sessions` texts say to wait a minute.

## 3. Plan Evaluation

`AI/plan_evaluator_report.md`: APPROVED with three minor findings: a per-hint cap of 2 can refuse
a third simultaneous anonymous asset request of one address (milliseconds window, documented in
the ADR); the stream-cap separation needs a compile-time bound (added); the Funnel camera pool
stays shared and #614 is only partly delivered (recorded below and in the PR).

## 4. Tester Contract

`AI/tester_contract_remote_owner_reachability.md`. Ten tests in
`crates/remote/tests/owner_reachability_tests.rs` (ROR1–ROR10) and three static contracts in
`tests/invariants/src/remote_owner_reachability_contract.rs` (ROR11–ROR13), all red against API
stubs with wrong behaviour, each on an assertion (for example ROR2 "anonymous request 4 served":
503; ROR10 "expected 200 logged_in": 429 too_many_sessions; ROR7 "expected 403 forbidden": 200).
No existing test was migrated, weakened or deleted; the session-cap tests fill the table at one
frozen instant, so they still hold under the idle-gated eviction.

## 5. Auditor Constraints

`AI/auditor_constraints_remote_owner_reachability.md`, C1–C12, CLEARED. Met by: no panic path and
a poison-recovering per-hint lock (C1); every new table bounded (C2, ROR1, ROR3, ROR4); a hint is
checked before the global permit is kept (C3); only anonymous Funnel responses change linger (C4,
existing test 54a still green); redacted `Debug` (C5); constant-time comparisons (C6); eviction
after a verified assertion, same passkey only (C7); the fetch-metadata gate runs before session
validation (C8, C9); stream caps by class with a compile-time bound (C10); no new dependency,
`forbid(unsafe_code)` kept (C11); the poll interval never stacks (C12).

## 6. Implementation

Files: `crates/remote/src/{lib,auth,challenge,websession,routes,server}.rs`,
`crates/remote/assets/app.js`, `android/app/src/main/java/org/soos/remote/ui/SoosApp.kt`,
`Docs/REMOTE_COMPANION.md`, `.agents/skills/dev-workflow/references/project-facts.md`,
`AI/DECISIONS.md`, `AI/VERIFICATION_MATRIX.md`, the tests above.

Decisions:

- The served anonymous response is written under the unchanged 2 s write bound with its permits
  held (a response that cannot be written is the only remaining hold, bounded and capped per
  hint), then released before the 100 ms linger.
- `Capacity::enter_anonymous()` stays as the global-only permit (pinned by test 55).
- The eviction is gated on one idle minute so that an owner session in use is never taken over,
  not even by a login of the same passkey; this keeps the existing "fresh sessions are never
  evicted" tests meaningful.
- `Sec-Fetch-Site: none` is accepted on reads (a typed or bookmarked address); the stream also
  requires `Sec-Fetch-Dest: empty` when present, so a top-level navigation or download of the
  stream (the only hold path the verifiers left) is refused.

Rebase onto `origin/main` `488bcf1` (2026-12-02; batches 1, 2, 3, 4, 6, 7, 10, 11 and 15
merged meanwhile):

- Batch 4 (GitHub #607) had already keyed the Funnel limiter per web session and counted the
  `(Funnel, Unlock)` pool per session with a total of `MAX_PENDING_CHALLENGES ×
  MAX_WEB_SESSIONS`; batch 2 (#584) keys the tailnet limiter per allowed login
  (`LimitKey::Tailnet(TailnetCaller)`) and binds tailnet challenges to their caller. Main's
  structures were kept: `challenge.rs` is main's code with the total named
  `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES`. What this batch still adds to #614 on top of #607:
  a `FunnelSession` window exists only for a session present in the store and is dropped once
  that session leaves it (replacing #607's oldest-window eviction, which kept windows of gone
  sessions and could evict a live session's lockout), and a session-less Funnel request that
  ever reached an unlock route uses its anonymous bucket instead of a shared all-zero key.
- Batch 1 (#478) added the read route `GET|HEAD /api/passkeys`; the fetch-metadata gate covers
  it and ROR6 lists it (a stronger contract, written red first).
- ROR3's tailnet key is built with `TailnetCaller::of` (setup only; assertions unchanged).

## 7. Candid Review

Not run in this change: the fingerprint-bound candid review is done next by an independent
reviewer, before any push.

## 8. Verification Results

Build environment: a per-worktree `CARGO_TARGET_DIR`, `CARGO_BUILD_JOBS=3`,
`--test-threads=4`, `LIBONNXRUNTIME_NO_PKG_CONFIG=1`.

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --locked -p soos-remote -p soos-invariants --all-targets --all-features -- -D warnings`: clean.
- `cargo test --locked -p soos-remote --all-targets --all-features`: every test binary green,
  `owner_reachability_tests` 10 passed (run 10 times in a row, all green).
- `cargo test --locked -p soos-invariants --all-features`: green, ROR11–ROR13 included.
- `./scripts/candid_review.sh` (layer 1): passes.

After the rebase on `488bcf1` (2026-12-02, `CARGO_TARGET_DIR` per worktree):

- `cargo test -p soos-remote --all-features`: 521 passed, 0 failed (`owner_reachability_tests`
  10 passed).
- `cargo clippy -p soos-remote --all-targets --all-features -- -D warnings`: clean (ROR8's
  constant bound moved into a `const` block, same assertion).
- `cargo test -p soos-invariants`: 1004 passed, 0 failed.
- `cargo fmt --all --check`: clean.

## 9. Known Limitations / Follow-ups

- **#614, camera part (owner question)**: the `(Funnel, CameraView)` pool stays shared because
  `camera_challenge_tests::test_rlc_camera_view_challenge_pool` pins a fifth issuance from
  another session as refused; counting it per session needs the owner to approve that test
  migration. Until then a stolen cookie can keep the Funnel camera pool full (delaying, never
  starting, a view); it can no longer lock the owner's limiter.
- **#614, revocation command**: `soos-remote sessions revoke-all` (the review's "deeper" remedy)
  is not added; the owner can still end every session by removing the passkey or restarting the
  service.
- **#615, browser bench**: the Playwright degradation spec for a refused stream (ROR15) is not
  added; the behaviour is pinned by the static contract ROR11.
- **#600, residual**: two addresses (or a dual-stack host) stalling 2 s writes, or a distributed
  attacker, can still delay a Funnel sign-in; the ADR states it.
- **#641, Android**: the app still keeps its cookie in memory only (by design); the server-side
  takeover is the fix, no logout-on-finish was added (process death gives no callback).
