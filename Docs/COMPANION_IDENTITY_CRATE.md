# `soos-companion-identity` Crate — Request Identity of the Remote Companion

## 1. Purpose

`soos-companion-identity` (`crates/companion-identity`) holds the request identity of the remote companion
`soos-remote` (`Docs/REMOTE_COMPANION.md` sections 2 and 2b): the pure host, identity and Funnel classification checks
of a request, its tailnet caller and Funnel client hint, the validated Tailscale login, and the bounded, single-use
WebAuthn challenge store whose entries are bound to that caller. It is the request-identity extraction of the split of
`soos-remote` (GitHub #671, spec `AI/architect_spec_split_remote_daemon.md` sections 4 to 6 and
`AI/architect_spec_extract_companion_identity.md`, ADR 2026-12-10 "Split of `soos-remote` Into Domain Crates", ADR
2026-12-19 "Extraction of `soos-companion-identity` From `soos-remote`", matrix SPL1–SPL4, SPL7, SPL16 and SPL23). It
brought `crates/remote/src` from 19,320 to 18,431 lines.

It is a leaf business crate: `#![forbid(unsafe_code)]`, no logging, no task or process spawn, no file, no socket, no
`zbus`; tokio is used for its monotonic `Instant` only (the challenge lifetimes, so the paused-time tests stay valid).
`soos-remote` depends on it, and `soos-companion-audit` (`PathClass`, the `path` field of an attributed audit line)
since the audit extraction of 2026-12-19 (SPL2, SPL23, SPL24).

## 2. Modules and public API

| Module | Items | Moved from |
|---|---|---|
| `identity` | `AuthError`, `HostError`, `is_valid_host_name`, `check_host`, `authorize`, `PathClass`, `Caller`, `TailnetCaller`, `classify_request`, `ClientHint`, `client_hint` | `crates/remote/src/identity.rs` |
| `challenge` | `ChallengePurpose`, `ChallengeBinding`, `PendingRegistration`, `Taken`, `ChallengeStore`, `ChallengeError` | `crates/remote/src/challenge.rs` |
| `login` | `TailscaleLogin` (validated, lowercased, redacted `Debug`) | `crates/remote/src/config.rs` |
| crate root | the 20 bounds the moved code reads: `MAX_ALLOWED_LOGINS`, `MAX_LOGIN_LEN`, `MAX_HOST_LEN`, `TS_NET_SUFFIX`, `IDENTITY_HEADER`, `FORWARDED_HOST_HEADER`, `FORWARDED_PROTO_HEADER`, `FORWARDED_PROTO_HTTPS`, `FUNNEL_HEADER`, `FUNNEL_HEADER_VALUE`, `FORWARDED_FOR_HEADER`, `MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES`, `MAX_LOGIN_CHALLENGES_PER_HINT`, `CHALLENGE_TTL_MS`, `MAX_PENDING_CHALLENGES`, `MAX_PENDING_TAILNET_CHALLENGES`, `MAX_PENDING_FUNNEL_UNLOCK_CHALLENGES`, `MAX_PENDING_FUNNEL_CAMERA_CHALLENGES`, `MAX_PENDING_FUNNEL_RING_CHALLENGES`, `MAX_PENDING_FUNNEL_INTRUDER_CHALLENGES`, with the relation `MAX_LOGIN_CHALLENGES_PER_HINT < MAX_PENDING_ANONYMOUS_LOGIN_CHALLENGES` | `crates/remote/src/lib.rs` |

The two modules moved whole (spec rule 1): only their `use` lines changed (`crate::config::TailscaleLogin` became
`crate::login::TailscaleLogin`; `CHALLENGE_BYTES` and `USER_HANDLE_BYTES` are read from `soos_web_crypto`, where they
are defined since PR 1). `TailscaleLogin` moved verbatim out of `config.rs` into `login.rs`. No visibility, bound,
message or behaviour changed.

## 3. What stays in `soos-remote`

The passkey ceremonies and the authorization core (`auth.rs`, which holds the limiter and the semaphores), `remote.toml`
parsing (`config.rs`, which reads `soos_locate::LocateMode`, LOC-S1), the self-origin refusal (`self_origin.rs`, which
reads `FORWARDED_FOR_HEADER` through the re-export), the server and its routes, and every relation that mixes kept and moved bounds
(`WEBAUTHN_TIMEOUT_MS == CHALLENGE_TTL_MS`). The fixed-text audit lines (`audit.rs`) stayed too, then moved to
`soos-companion-audit` once `LocateOutcome` had a home in `soos-locate-types` (ADR 2026-12-19 "Pure Locate Types in
`soos-locate-types` and Extraction of `soos-companion-audit` From `soos-remote`").

## 4. Compatibility with `soos-remote`

`soos-remote` keeps every former public path through re-exports (spec rule 2): `soos_remote::identity` and
`soos_remote::challenge` are the moved modules, `soos_remote::config::TailscaleLogin` is the moved type, and the crate
root re-exports the 20 bounds. Wire formats, headers, configuration keys and logs are unchanged.

## 5. Tests

The two pure suites of the moved modules moved with them into the crate's single integration test target
`crates/companion-identity/tests/it` (spec rule 4; SPL16, SPL23): `identity_tests` and `challenge_tests`, 20 tests,
with their assertions unchanged. Only their `use` paths changed: `soos_remote::identity`, `soos_remote::challenge` and
the moved constants became `soos_companion_identity::…`, `soos_remote::config::TailscaleLogin` became
`soos_companion_identity::login::TailscaleLogin`, `soos_remote::CHALLENGE_BYTES` became `soos_web_crypto::CHALLENGE_BYTES`
and `soos_remote::MAX_WEB_SESSIONS` became `soos_companion_credentials::MAX_WEB_SESSIONS`. The suites that drive the
server harness (`tailnet_caller_tests`, `auth_*`, `server_tests`) stay in `crates/remote/tests/it/` and reach the moved
items through the re-exports.

```sh
cargo test --locked -p soos-companion-identity --all-features
cargo test --locked -p soos-invariants --all-features crate_split
cargo test --locked -p soos-invariants --all-features remote_passkey
```

## 6. Dependencies

`thiserror`, `subtle` (constant-time comparison of challenge bytes) and `tokio` (the monotonic `Instant`) from
`[workspace.dependencies]`; `soos-web-crypto` (the WebAuthn challenge and user-handle lengths) and
`soos-companion-credentials` (`MAX_WEB_SESSIONS`, the per-session factor of the Funnel challenge pools). No feature,
no dev-dependency.
