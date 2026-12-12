# `soos-companion-http` Crate — HTTP/1.1 Framing of the Remote Companion

## 1. Purpose

`soos-companion-http` (`crates/companion-http`) holds the bounded HTTP/1.1 framing of the remote companion
`soos-remote`: the request-head parser, the bounded body reader of the passkey body routes, and the encoders of every
response, Server-Sent Events stream and live camera stream, each carrying the mandatory headers. It is PR 3 of the
split of `soos-remote` (GitHub #671, spec `AI/architect_spec_split_remote_daemon.md` sections 4 to 6, ADR 2026-12-10
"Split of `soos-remote` Into Domain Crates", ADR 2026-12-12 "Extraction of `soos-companion-http`", matrix SPL1–SPL10
and SPL14). The code was moved verbatim from `crates/remote/src/http.rs` (a 100 % rename); no bound, header, message
or behaviour changed.

It is a leaf business crate: `#![forbid(unsafe_code)]`, no application state, no logging, no `zbus`, no soos
dependency. It uses Tokio only for its I/O traits, the Unix stream of the body reader and the read and write
deadlines (never the `process` feature, SPL3). Only `soos-remote` depends on it (SPL2).

## 2. Modules

| Module | Role | Moved from |
|---|---|---|
| `lib` | the 10 constants of the module: head bounds `MAX_REQUEST_HEAD_BYTES` 8192, `MAX_HEADERS` 32, `MAX_PATH_LEN` 256, the write deadline `RESPONSE_WRITE_TIMEOUT_MS` 2000; body bounds `MAX_AUTH_BODY_BYTES` 8192, `BODY_READ_TIMEOUT_MS` 5000, `MAX_BODY_CHUNKS` 64, `MAX_CHUNK_SIZE_DIGITS` 8; camera stream `CAMERA_STREAM_BOUNDARY` `soosframe`, `CAMERA_STREAM_CONTENT_TYPE` `application/octet-stream` | `crates/remote/src/lib.rs` |
| `http` | request-head parsing with `httparse` (origin-form only, bounded head, header count and path), `Content-Length` and strict bounded chunked body framing, the deadline-bound body reader (`Zeroizing` buffer), response, SSE and camera-stream encoders with `MANDATORY_HEADERS` (CSP included) and `HARDENING_HEADERS` (HSTS, COOP, CORP, Permissions-Policy), the deadline-bound writer | `crates/remote/src/http.rs` |

## 3. Compatibility with `soos-remote`

`soos-remote` keeps every moved path working through re-exports (spec rule 2): `soos_remote::http` is the moved module
and the 10 constants stay reachable at the `soos_remote` crate root. Its own compile-time relations over these
constants (for example `MAX_AUTH_BODY_BYTES` against the WebAuthn bounds, `FUNNEL_REFUSAL_LINGER_MS` below
`RESPONSE_WRITE_TIMEOUT_MS`) stay in `crates/remote/src/lib.rs`. The invariants that pin the mandatory headers and the
CSP (`remote_security_hardening_contract`, `remote_camera_contract`, `remote_android_contract`,
`remote_motion_contract`, `remote_cross_browser_contract`) read `crates/companion-http/src/http.rs`, and every
directory scan of the companion reads this crate through `remote_family_rust_files()`.

## 4. Tests

`crates/companion-http/tests/http_tests.rs` (22 tests), moved from `crates/remote/tests/` with its test bodies
unchanged (only the `use` lines changed). It builds without `zbus`, the RustCrypto stack or any other crate of the
companion.

```sh
cargo test --locked -p soos-companion-http --all-features
```

## 5. Dependencies

`tokio`, `httparse`, `zeroize` and `thiserror`, all from `[workspace.dependencies]`; `tokio` with `test-util` and
`proptest` in `[dev-dependencies]` only. `httparse` left `crates/remote/Cargo.toml` with this crate and no other
manifest declares it (SPL14).
