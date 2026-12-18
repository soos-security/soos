# `soos-companion-credentials` Crate — Owner Credentials of the Remote Companion

## 1. Purpose

`soos-companion-credentials` (`crates/companion-credentials`) holds the owner credentials of the remote companion
`soos-remote` (`Docs/REMOTE_COMPANION.md` sections 2b and 8): the `0600` passkey credential store file and its
in-memory cache, the passkey-set baseline watch, the one-time enrolment code and its code file, and the Funnel web
sessions. It is the owner-credentials extraction of the split of `soos-remote` (GitHub #671, spec
`AI/architect_spec_split_remote_daemon.md` sections 4 to 6 and `AI/architect_spec_extract_companion_credentials.md`,
ADR 2026-12-10 "Split of `soos-remote` Into Domain Crates", ADR 2026-12-17 "Extraction of
`soos-companion-credentials` From `soos-remote`", matrix SPL1–SPL4, SPL7 and SPL22). It brought `crates/remote/src`
from 20,452 to 19,028 lines, back below the 20,000-line threshold of `AGENTS.md`.

It is a leaf business crate: `#![forbid(unsafe_code)]`, no logging, no task or process spawn, no socket, no `zbus`;
tokio is used for its monotonic `Instant` only (the web-session lifetimes, so the paused-time tests stay valid). Only
`soos-remote` depends on it (SPL2, SPL22).

## 2. Modules and public API

| Module | Items | Moved from |
|---|---|---|
| `credentials` | the store `CredentialStore`, `PasskeyFile`, `PasskeyRecord`, `StoreError`, `parse_store`, `encode_store`, `STORE_LOCK_RETRY_MS`; the transports `AuthenticatorTransport`, `TransportSet`; `allow_credentials`, `credential_hash`, `credential_fingerprint`; the re-exported `FileStamp` and `StoreLock` of `soos-companion-state` | `crates/remote/src/credentials.rs` |
| `credentials::device_bound` (GitHub #354) | `DeviceBoundAction`, `DeviceBoundPolicy` (`device_bound_actions` of `remote.toml`), `is_device_bound`, `CredentialKind` (`passkey-synced`, `passkey-device-bound`); pure, no I/O, no logging | new (ADR 2026-12-18 "Device-Bound Phone Authentication for `soos-remote`") |
| `passkey_watch` | `PasskeySetChange`, `PasskeyChangeSink`, `diff_passkey_sets`, `PasskeyWatch` | `crates/remote/src/passkey_watch.rs` |
| `enroll` | `EnrollCode`, `normalized_code_hash`, `CodeFile`, `encode_code_file`, `parse_code_file`, `write_code_file`, `read_code_file`, `remove_code_file`, `issue_code`, `IssueCodeError`, `EnrollError` | `crates/remote/src/enroll.rs` |
| `websession` | `WebSessionStore`, `IssuedToken`, `Touch`, `WebSessionError`, `session_token_hash`, `set_cookie_header`, `clear_cookie_header`, `suspend_adjusted`, `suspend_aware_now` | `crates/remote/src/websession.rs` |
| crate root | the 16 bounds the moved code reads: `MAX_PASSKEYS`, `MAX_CREDENTIAL_STORE_BYTES`, `MAX_WEB_SESSIONS`, `WEB_SESSION_IDLE_MS`, `WEB_SESSION_EVICT_IDLE_MS`, `WEB_SESSION_ABSOLUTE_MS`, `SESSION_TOKEN_BYTES`, `SESSION_COOKIE_NAME`, `SESSION_COOKIE_ATTRIBUTES`, `ENROLL_CODE_LEN`, `ENROLL_CODE_ALPHABET`, `ENROLL_CODE_TTL_S`, `ENROLL_CODE_FILE_NAME`, `MAX_ENROLL_CODE_FILE_BYTES`, `STORE_LOCK_TIMEOUT_MS`, `MAX_PASSKEY_BASELINE_BYTES`, with their two compile-time relations | `crates/remote/src/lib.rs` |

The four modules moved whole (spec rule 1): only their `use` lines changed, from `crate::auth` and `crate::webauthn` to
`soos_web_crypto`, the crate that already defined the CSPRNG seam, base64url and the WebAuthn credential-id and
user-handle bounds. No visibility, bound, message, log line or file format changed.

The `credentials::device_bound` submodule was added later (GitHub #354): the pure opt-in device-bound credential
policy that `soos-remote` applies to `POST /api/unlock` and `POST /api/camera/start`. It is a submodule of
`credentials` so the crate root keeps exactly its four modules (SPL22).

## 3. What stays in `soos-remote`

The passkey ceremonies and the authorization core (`auth.rs`, `challenge.rs`), the server and its routes, the
store-lock wait on the blocking pool, the audit events (`audit.rs` names `PasskeySetChange` through the re-exported
path), `soos-remote enroll-code` and `soos-remote phone` (which call `issue_code` and `EnrollCode`), the
`sessions revoke-all` request file, and every relation that mixes kept and moved bounds
(`MAX_PUSH_SUBSCRIPTIONS <= MAX_PASSKEYS`, the pending-challenge totals that multiply `MAX_WEB_SESSIONS`, the offline
stop deadline that adds `STORE_LOCK_TIMEOUT_MS`).

## 4. Compatibility with `soos-remote`

`soos-remote` keeps every former public path through re-exports (spec rule 2): `soos_remote::credentials`,
`soos_remote::enroll`, `soos_remote::passkey_watch` and `soos_remote::websession` are the moved modules, and the crate
root re-exports the 16 bounds. Wire formats, file formats (`remote-passkeys.json`, `remote-passkeys-seen.json`,
`enroll-code`), the session cookie, configuration keys and logs are unchanged.

## 5. Tests

No test moved: the passkey, enrolment and web-session suites drive the server harness or share `tests/common/` with
it, so they stay in `crates/remote/tests/it/` unchanged and reach the moved items through the re-exports, with the same
`soos-remote` test count (805). The crate's own contract is SPL22.

```sh
cargo test --locked -p soos-remote --all-features --test it passkey
cargo test --locked -p soos-invariants --all-features crate_split
cargo test --locked -p soos-invariants --all-features remote_passkey
```

## 6. Dependencies

`p256` (the SEC1 public-key check of a stored passkey) and `sha2` (credential id, enrolment code and session token
digests), which left `soos-remote` with the moved code; `subtle`, `serde`, `serde_json`, `thiserror`, `zeroize`,
`tokio` (the monotonic `Instant`) and `nix` (`time`: `CLOCK_BOOTTIME` and `CLOCK_MONOTONIC` of the suspend-aware session
clock) from `[workspace.dependencies]`; `soos-companion-state` (the owner-checked state files and their exclusive lock)
and `soos-web-crypto` (the CSPRNG seam, base64url and the WebAuthn bounds). No feature, no dev-dependency.
