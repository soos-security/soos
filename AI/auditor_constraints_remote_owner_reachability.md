# Audit Constraints — GitHub #482 (security review 2026-11-10 batch 5)

| # | Constraint | Applies to (file::fn) | Verified by |
|---|---|---|---|
| C1 | No `unwrap`/`expect`/`panic!`/indexing/unchecked arithmetic in production code; the per-hint map lock recovers a poisoned mutex | `auth.rs` `Capacity::enter_anonymous_from`, `AnonymousPermit::drop` | clippy `-D warnings` (workspace lints), grep |
| C2 | Every new collection is bounded: per-hint anonymous map ≤ `MAX_ANONYMOUS_FUNNEL_CONNECTIONS` entries; `FunnelSession` windows only for sessions present in the store (≤ `MAX_WEB_SESSIONS`); Funnel unlock pool ≤ `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES` | `auth.rs`, `challenge.rs` | ROR1, ROR3, ROR4 |
| C3 | An anonymous permit is counted against its hint before the global permit is kept; a refusal leaves both counts unchanged | `Capacity::enter_anonymous_from` | ROR1 |
| C4 | Anonymous served Funnel responses release every class permit after the bounded write and linger at most `FUNNEL_REFUSAL_LINGER_MS`; session-holder and tailnet responses keep their behaviour | `server.rs` `answer` | ROR2, existing test 54a |
| C5 | No session token, its hash, a client address or a hint in any `Debug`, log line or error text | `LimitKey`, `AnonymousPermit` | ROR1, ROR3 (`Debug` asserts), log-hygiene tests of the crate |
| C6 | Session-hash comparisons in the eviction scan are constant time over every record | `websession.rs` `create` | review; `subtle::ConstantTimeEq` |
| C7 | Eviction never removes a session of another passkey, nor one used within `WEB_SESSION_EVICT_IDLE_MS`; it never admits a login without a verified assertion (it runs after verification) | `websession.rs` `create`, `server.rs` `login_verify` | ROR9, ROR10, existing cap tests |
| C8 | The fetch-metadata gate runs before session validation (a refused cross-site read never refreshes a session) and answers `403 forbidden` without touching state | `server.rs` `handle_connection` | ROR7 |
| C9 | The gate covers every `GET`/`HEAD` API read route and none of the assets | `routes.rs` `check_read_fetch_metadata` | ROR6 |
| C10 | Stream caps: tailnet ≤ `MAX_SSE_STREAMS`, Funnel ≤ `MAX_FUNNEL_SSE_STREAMS`, sum plus camera views < `MAX_CONNECTIONS` (compile-time) | `server.rs` `serve_stream`, `lib.rs` | ROR8, const asserts |
| C11 | `#![forbid(unsafe_code)]` stays; no new dependency | `crates/remote` | invariants, `cargo deny` unchanged lockfile |
| C12 | The web app poll fallback never stacks intervals and is stopped by `closeStream` | `app.js` `openStream` | ROR11 |

### Pre-existing violations found (not introduced by this change)

None in the touched functions.

### Clearance: CLEARED
