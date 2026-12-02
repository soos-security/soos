# Architect Spec — Security Review Batch 5 (GitHub #482): Keep the Companion Reachable for the Owner Under Load

- **Date**: 2026-11-20
- **Issue**: GitHub #482 (batch 5 of the 2026-11-10 security review, tracking #477), no backlog id
- **Findings**: #600 `RHTTP-01`, #614 `RWAN-01`, #615 `RWEB-01`, #641 `XDOS-02`
- **Branch**: `fix/remote-owner-reachability` (GitHub-only review findings: not registered in
  `BRANCH_TO_ISSUE`; the PR carries the `Closes` lines)
- **Base**: `origin/main` `3f7fbf5`

## Rebase Note (2026-12-02, base `488bcf1`)

Batch 4 (GitHub #607) landed `LimitKey::FunnelSession([u8; 32])` and the per-session
`(Funnel, Unlock)` pool (`Pool::PerSession`, total `MAX_PENDING_CHALLENGES × MAX_WEB_SESSIONS`)
before this batch; batch 2 (#584) turned `LimitKey::Tailnet` into `Tailnet(TailnetCaller)`.
The design below is kept on top of those structures, narrowed for #614 to: windows of
`FunnelSession` keys bound to the sessions present in the store (`purge_session_windows`
replaces #607's `make_room_for_session_key`), the session-less fallback to
`FunnelAnonymous(hint)`, and the named total `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` in main's
`Pool::PerSession`. Batch 1 (#478) added `Route::Passkeys`, a read route covered by the
fetch-metadata gate. No material design change: no new plan evaluation.

## Scope & Blast Radius

| Crate / file | Change |
|---|---|
| `crates/remote/src/lib.rs` | three new constants and their compile-time bounds |
| `crates/remote/src/auth.rs` | per-hint anonymous connection permit; per-session limiter key; bounded session windows |
| `crates/remote/src/challenge.rs` | the Funnel unlock pool counts per web session |
| `crates/remote/src/websession.rs` | a login evicts the least recently used idle session of the same passkey when the table is full |
| `crates/remote/src/routes.rs` | fetch-metadata check of the read routes |
| `crates/remote/src/server.rs` | anonymous served responses release their permits and linger 100 ms; per-hint permit; per-session key; fetch-metadata gate; separate tailnet and Funnel stream caps |
| `crates/remote/assets/app.js` | poll fallback when the event stream is closed for good; `too_many_sessions` text |
| `android/.../ui/SoosApp.kt` | `too_many_sessions` refusal text |
| Docs, ADR, matrix, walkthrough 261 | traceability |

No other crate depends on `soos-remote`. `LimitKey::FunnelSession` gains a field: its only users
are `auth.rs` and `server.rs` (no test names it). `ClassPermits::anonymous` changes type (private).
`Capacity::enter_anonymous()` stays (pinned by `test_rmc_capacity_permits_are_bounded`) as the
global-only permit; the server uses the new per-hint entry point.

## Types & Signatures

```rust
// auth.rs
pub enum LimitKey {
    Tailnet,
    /// One Funnel web session (SHA-256 of its token); review RWAN-01.
    FunnelSession([u8; 32]),
    FunnelAnonymous(ClientHint),
}
// Debug: "LimitKey::FunnelSession(<redacted>)".

impl AuthState {
    /// Number of limiter windows kept for `FunnelSession` keys (test hook).
    pub fn session_windows(&self) -> usize;
}

/// One anonymous Funnel connection: a global permit plus one per-hint reservation.
pub struct AnonymousPermit { /* OwnedSemaphorePermit, Arc<Mutex<HashMap<ClientHint, usize>>>, ClientHint */ }
impl Drop for AnonymousPermit; // decrements the hint count, removes the entry at 0

impl Capacity {
    /// Global anonymous permit (unchanged; test 55).
    pub fn enter_anonymous(&self) -> Result<OwnedSemaphorePermit, CapacityError>;
    /// Global permit and at most MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT for `hint`.
    pub fn enter_anonymous_from(&self, hint: ClientHint) -> Result<AnonymousPermit, CapacityError>;
}

// websession.rs
impl WebSessionStore {
    /// Purges expired records; when still full, evicts the least recently used record of the
    /// same `credential_hash` idle for at least WEB_SESSION_EVICT_IDLE_MS; otherwise TooMany.
    pub fn create(&mut self, now, token, credential_hash) -> Result<IssuedToken, WebSessionError>;
    /// Whether a record with `token_hash` exists (live or not yet purged).
    pub fn contains(&self, token_hash: &[u8; 32]) -> bool;
}

// routes.rs
/// Fetch-metadata rule of the read routes (Status, Events, AuthState, Alerts, Push, Camera,
/// CameraStream, Battery, Offline, Passkeys): one `Sec-Fetch-Site` absent, `same-origin` or `none`;
/// for Events also one `Sec-Fetch-Dest` absent or `empty`. Other routes: Ok.
pub fn check_read_fetch_metadata(head: &RequestHead, route: Route) -> Result<(), CsrfError>;
```

## Constants & Config (`crates/remote/src/lib.rs`)

| Name | Value | Bound / sentinel |
|---|---|---|
| `MAX_ANONYMOUS_FUNNEL_CONNECTIONS_PER_HINT` | 2 | `< MAX_ANONYMOUS_FUNNEL_CONNECTIONS` (one address never takes every anonymous slot); `ClientHint::UNKNOWN` is one hint like any other |
| `WEB_SESSION_EVICT_IDLE_MS` | 60 000 | `< WEB_SESSION_IDLE_MS`; a session used within the last minute is never evicted |
| `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` | `MAX_PENDING_CHALLENGES * MAX_WEB_SESSIONS` = 16 | total of the `(Funnel, Unlock)` pool; each session at most `MAX_PENDING_CHALLENGES` |

`MAX_SSE_STREAMS` (4) becomes the tailnet stream cap; Funnel streams keep their own
`MAX_FUNNEL_SSE_STREAMS` (2) and no longer take a tailnet slot. New bound:
`MAX_SSE_STREAMS + MAX_FUNNEL_SSE_STREAMS + MAX_CAMERA_VIEWS < MAX_CONNECTIONS` (7 < 16).

## Behaviour

1. **RHTTP-01 (#600)**. `answer()`: a Funnel response that holds an anonymous permit (no web
   session) or is a refusal releases every class permit after the bounded write and lingers at
   most `FUNNEL_REFUSAL_LINGER_MS` (100 ms), so the global connection permit is not pinned for
   2 s either (caveat `G202-02`). The anonymous permit is taken with `enter_anonymous_from(hint)`.
   A session holder's served responses are unchanged.
2. **RWAN-01 (#614)**. `RequestContext::unlock_key()` is `FunnelSession(session_hash)` on the
   Funnel path (no session there is unreachable; it falls back to `FunnelAnonymous(hint)`).
   The windows of `FunnelSession` keys are created only for a session present in the store;
   creating one first drops the windows of sessions no longer present (at most
   `MAX_WEB_SESSIONS` such windows). The `(Funnel, Unlock, WebSession(h))` pool refuses
   (`PoolFull`) when `h` has `MAX_PENDING_CHALLENGES` pending or the pool has
   `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES`; it never evicts. The `(Funnel, CameraView)` pool is
   unchanged (owner question, see below).
3. **RWEB-01 (#615)**. In `handle_connection`, after classification (and the Funnel host check)
   and before session validation, `check_read_fetch_metadata` refuses with
   `403 forbidden` on both paths. The index and assets stay navigable cross-site. Tailnet
   streams count against `MAX_SSE_STREAMS`, Funnel streams only against
   `MAX_FUNNEL_SSE_STREAMS`. `app.js` `source.onerror`: when
   `source.readyState === EventSource.CLOSED`, arm the `STATUS_POLL_MS` poll (once).
4. **XDOS-02 (#641)**. `WebSessionStore::create` eviction rule above (same passkey, idle at
   least one minute, oldest `last_used` first; constant-time hash comparisons). The `429
   too_many_sessions` text of the web app and the Android app tells the owner to wait a minute.

## Error Taxonomy

No new variant. `CapacityError::Busy` → `503 busy`; `CsrfError::CrossSite` → `403 forbidden`;
`ChallengeError::PoolFull` → `429 too_many_challenges`; `WebSessionError::TooMany` →
`429 too_many_sessions`. Every refusal is fail-closed; nothing here can admit a request.

## Invariants Touched

RMC37, RMC41 (capacity), RMC33 (sessions), RMC36 (unlock pool), RMC-S2 (no secret in `Debug`:
the new key variant and permit are redacted), the 2026-10-06 ADR items (3), (5) and (7).

## Test Hooks for Tester

`Capacity::enter_anonymous_from`, `AuthState::session_windows`, `WebSessionStore::contains`,
`routes::check_read_fetch_metadata`; the server harness (`Held`, `Via::funnel`, frozen clock).

## Documentation Drift / ADR

- The 2026-10-06 ADR says sessions are "never evicted", the Funnel unlock pool holds "at most
  4", limiters are keyed per "Funnel session holders", and its residual denial of service
  needs "a distributed attacker". New ADR "[2026-11-20] Owner Reachability of `soos-remote`
  Under Load" amends items (3), (5), (7) and the accepted risks.
- `Docs/REMOTE_COMPANION.md`: capacity, sessions, event-stream cap and stolen-cookie text.

## Owner Questions (not implemented)

- **Funnel camera-view pool per session**: `camera_challenge_tests::test_rlc_camera_view_challenge_pool`
  pins a `(Funnel, CameraView)` issuance from `session(2)` refused once `session(1)` holds 4.
  Counting the camera pool per session (as done for unlock) needs that assertion migrated; the
  test-integrity rule reserves that to the owner. Residual: a stolen cookie can keep the camera
  pool full (4 options per 120 s); the per-session limiter already stops it from locking the
  owner's camera key.
- **Session revocation command** (`soos-remote sessions revoke-all`, suggested as "deeper" by
  #614): a new CLI surface, not needed to break the denial of service; left for a follow-up.
