# Plan Evaluation Report
- **Date**: 2026-11-20
- **Issue**: GitHub #482 — security review 2026-11-10 batch 5, findings #600, #614, #615, #641 (no backlog id; spec `AI/architect_spec_remote_owner_reachability.md`)
- **Branch**: `fix/remote-owner-reachability`
- **Base commit**: `3f7fbf5`

## 1. Coverage Matrix

| Acceptance line / regression test of the batch | Spec element | Status |
|---|---|---|
| #600: anonymous served responses no longer hold the anonymous permit through the 2 s linger | Behaviour 1 (`answer()`, 100 ms linger, permits released) | Covered |
| #600: per-hint cap on anonymous Funnel connections | `MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT`, `enter_anonymous_from` | Covered |
| #600 caveat `G202-02`: do not move the pin to the 16 global permits | linger shortened to 100 ms, not only permits released | Covered |
| #600: review regression (owner login options answered while one address holds served responses) | server test ROR2 | Covered |
| #614: one session cannot lock or exhaust another's limiter | `LimitKey::FunnelSession(hash)` | Covered |
| #614: one session cannot fill the Funnel unlock pool | per-session quota, total 16 | Covered |
| #614: one session cannot fill the Funnel camera pool | — | **Deferred** (pinned by an existing test; owner question) |
| #615: cross-site GETs of API routes refused | `check_read_fetch_metadata` | Covered |
| #615: separate tailnet and Funnel stream caps | tailnet `MAX_SSE_STREAMS`, Funnel `MAX_FUNNEL_SSE_STREAMS` | Covered |
| #615: page keeps polling after a refused stream | `app.js` `source.onerror` poll fallback | Covered (static contract) |
| #641: a re-login of the same passkey succeeds when its old sessions are orphaned | idle-gated LRU eviction | Covered |
| #641: sessions of another passkey are never evicted | eviction restricted to the same `credential_hash` | Covered |
| #641: refusal texts no longer say "sign out elsewhere" | `app.js`, `SoosApp.kt` | Covered |

## 2. Facts Verified Against Code

| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| served linger | `server.rs` `served_linger()` | `RESPONSE_WRITE_TIMEOUT_MS` = 2000 ms | yes |
| refusal linger | `lib.rs` `FUNNEL_REFUSAL_LINGER_MS` | 100 ms | yes |
| anonymous permits | `lib.rs` `MAX_ANONYMOUS_FUNNEL_CONNECTIONS` | 4 | yes |
| one Funnel limiter key | `server.rs` `RequestContext::unlock_key` | `LimitKey::FunnelSession` | yes |
| authenticated pool cap | `challenge.rs` `issue` | 4 per `(class, purpose)`, never evicts | yes |
| web sessions | `websession.rs` `create` | 4, never evicted | yes |
| stream caps | `server.rs` `serve_stream`, `auth.rs` `enter_funnel_stream` | 4 global, Funnel 2 counted inside the 4 | yes |
| only POST routes read `Sec-Fetch-Site` | `routes.rs` `check_action_csrf` | yes | yes |
| `onerror` makes one fetch, no poll | `app.js` `openStream` | yes | yes |
| Android refusal text | `SoosApp.kt` `refusalText` | no `too_many_sessions` case | yes |

## 3. Pillar Analysis

### Pillar 1 — Architecture & threat model
- Failure scenario considered: the fetch-metadata gate refuses the owner's own clients. The
  web app's `fetch` and `EventSource` send `same-origin` (`EventSource` destination `empty`);
  the Android app, Shortcuts and `curl` send no `Sec-Fetch-*`; a typed or bookmarked URL is
  `none`. Only `same-site`, `cross-site` and malformed or repeated values are refused, and
  only on `/api/*` read routes; the page and its assets stay navigable from anywhere.
- Failure scenario considered: eviction lets a thief holding the passkey push the owner out.
  The thief can already log in with the passkey; eviction only touches sessions of the same
  passkey idle for a minute, so an owner session in use stays.
- Result: PASS.

### Pillar 2 — PAM deadline & concurrency
- Not touched (no PAM, daemon or protocol change). The connection-level bounds stay finite:
  the anonymous hold is now the bounded write plus 100 ms.
- Result: PASS.

### Pillar 3 — Panic safety & fail-closed
- Failure scenario considered: the per-hint map lock is poisoned. It is recovered like the
  body-read map (`PoisonError::into_inner`), never a panic.
- Failure scenario considered: a `FunnelSession` window cannot be created (session removed in
  between): the recording is skipped; the session is gone, so nothing it could unlock remains.
- Result: PASS.

### Pillar 4 — Dependencies
- None added.
- Result: PASS.

### Pillar 5 — Data confidentiality
- Failure scenario considered: the new key variant or permit leaks a session hash or address
  through `Debug`. Both are redacted; no new log line carries either.
- Result: PASS.

### Pillar 6 — Test integrity
- Failure scenario considered: the camera pool fix contradicts
  `camera_challenge_tests::test_rlc_camera_view_challenge_pool` (5th issuance from another
  session refused). The plan leaves that pool unchanged and records an owner question.
- Failure scenario considered: the eviction contradicts the session-cap tests
  (`auth_store_tests` "Cap: never evicts", `auth_server_tests` "Cap" and "Rotation"). Those
  tests fill the table with sessions used at the same instant (frozen clock); the eviction is
  gated on one idle minute, so they stay valid unchanged and still prove that fresh sessions are
  never evicted.
- Failure scenario considered: `Capacity::enter_anonymous()` is called by test 55 without a
  hint; it is kept unchanged.
- Result: PASS.

## 4. Findings

- **[MINOR]** A per-hint cap of 2 can refuse a third simultaneous anonymous asset request of a
  logged-out page load from one address. Permits are now released right after the write, so the
  window is milliseconds; documented in the ADR, no plan change.
- **[MINOR]** Separating the stream caps raises the maximum number of open streams from 4 to 6;
  the compile-time bound against `MAX_CONNECTIONS` must be added (planned).
- **[MINOR]** The Funnel camera pool stays shared (owner question); the walkthrough and PR must
  say so, and #614 is closed only for the parts delivered.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
