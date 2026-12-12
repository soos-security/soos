# `soos-web-crypto` Crate — Web Cryptography of the Remote Companion

## 1. Purpose

`soos-web-crypto` (`crates/web-crypto`) holds the pure web cryptography of the remote companion `soos-remote`: the
in-house WebAuthn verification subset, the Web Push message encryption and VAPID signature, and the CSPRNG seam. It is
PR 1 of the split of `soos-remote` (GitHub #671, spec `AI/architect_spec_split_remote_daemon.md` sections 4 to 6, ADR
2026-12-10 "Split of `soos-remote` Into Domain Crates", ADR 2026-12-12 "Extraction of `soos-web-crypto`", matrix
SPL1–SPL11). The code was moved verbatim from `crates/remote/src`; no bound, message or behaviour changed.

It is a leaf business crate: `#![forbid(unsafe_code)]`, no Tokio, no `zbus`, no logging, no clock and no I/O besides
`getrandom`. Its only soos dependency is `soos-push-protocol` (the `PUSH_HOSTS` allow-list). Only `soos-remote`
depends on it (SPL2).

## 2. Modules

| Module | Role | Moved from |
|---|---|---|
| `lib` | the 13 constants of these modules (WebAuthn bounds `MAX_CLIENT_DATA_JSON_BYTES`, `MAX_ATTESTATION_OBJECT_BYTES`, `ASSERTION_AUTH_DATA_LEN`, `MAX_SIGNATURE_BYTES`, `MAX_CREDENTIAL_ID_BYTES`, `USER_HANDLE_BYTES`, `CHALLENGE_BYTES`, `COSE_ALG_ES256`; Web Push `MAX_PUSH_PLAINTEXT_BYTES`, `PUSH_RECORD_SIZE`, `VAPID_JWT_LIFETIME_S`, `VAPID_JWT_REUSE_S`, `MIN_PLAUSIBLE_UNIX_S`), plus the two fixed-length Web Push sizes added by GitHub #602 (`PADDED_RECORD_PLAINTEXT_BYTES` = 1025, `PUSH_ENCRYPTED_BODY_BYTES` = 1127) and the opaque topic length `PUSH_TOPIC_LEN` = 24 (ADR 2026-12-12 "Opaque Per-Install Web Push Topics") | `crates/remote/src/lib.rs` (the two sizes and `PUSH_TOPIC_LEN` are new) |
| `webauthn` | WebAuthn Level 3 §7.1 / §7.2 ES256 verification, attestation `none`, bounded base64url and CBOR (ADR 2026-10-06 "Tailscale Funnel Access and In-House Passkey Authentication for `soos-remote`") | `crates/remote/src/webauthn.rs` |
| `webpush` | VAPID key and ES256 JWT with its bounded cache (RFC 8292), subscription keys, RFC 8291 `aes128gcm` encryption (ADR 2026-10-06 "Web Push Notifications for Failed-Password Alerts Through a Separate Sender Unit"); `encrypt` zero-pads every record to `PADDED_RECORD_PLAINTEXT_BYTES`, so every notification body is `PUSH_ENCRYPTED_BODY_BYTES` long, while `encrypt_with` stays the unpadded RFC primitive of the Appendix A known answer (ADR 2026-12-12 "Fixed-Length Web Push Bodies", GitHub #602); `VapidKey::message_topic(label)` derives the opaque per-install `Topic` of one message kind (HKDF-SHA-256 of the private scalar, salt `soos web push topic v1`, info = the kind label, 24 lowercase hex digits; ADR 2026-12-12 "Opaque Per-Install Web Push Topics") | `crates/remote/src/webpush.rs` |
| `random` | the CSPRNG seam `RandomSource`, `RandomError`, `system_random` (`getrandom::fill`, the only random source of the companion family) | `crates/remote/src/auth.rs` |
| `soft_authenticator` | test-only (feature `soft-authenticator`): deterministic software passkeys, the WebAuthn L3 §16.2 vector, CBOR, hex and base64url helpers, and the phone's Web Push side (subscription keys `UaFixture`, the RFC 8291 receiver `decrypt_aes128gcm`, the VAPID check `verify_vapid`) | `crates/remote/tests/common/passkey.rs`, `crates/remote/tests/common/push.rs` |

## 3. Compatibility with `soos-remote`

`soos-remote` keeps every moved path working through re-exports (spec rule 2): `soos_remote::webauthn` and
`soos_remote::webpush` are the moved modules, `soos_remote::auth::{RandomSource, RandomError, system_random}` the seam,
and the 13 constants, with the two fixed-length sizes of GitHub #602, stay reachable at the `soos_remote` crate root. Its own compile-time relations over these
constants (for example `MAX_AUTH_BODY_BYTES` against the WebAuthn bounds) stay in `crates/remote/src/lib.rs`.

## 4. Test-only feature

`soft-authenticator` is never a default feature and is enabled only from `[dev-dependencies]` tables (owner answer Q5
of GitHub #671, the pattern of `soos-ring/mock-audio`, pinned by SPL11): by the crate itself for its own integration
tests, and by `soos-remote`, whose `tests/common/passkey.rs` and `tests/common/push.rs` re-export it and keep only the
companion-specific fixtures (credential store and enrollment-code file formats, file modes, the process uid, push
endpoints and subscription bodies, the fake push transport).

## 5. Tests

`crates/web-crypto/tests/webauthn_tests.rs` (9 tests), `crates/web-crypto/tests/android_webauthn_tests.rs` (3) and
`crates/web-crypto/tests/webpush_tests.rs` (8: the 6 moved from `crates/remote/tests/` with their test bodies unchanged,
only the `use` lines changed, and the padding tests PMP1 and PMP2 of GitHub #602). They build without Tokio, `zbus` or any other crate of the companion.

```sh
cargo test --locked -p soos-web-crypto --all-features
```

## 6. Dependencies

`p256` (ECDSA, no default features), `sha2`, `ciborium`, `base64ct`, `subtle`, `hmac`, `aes-gcm`, `getrandom`,
`zeroize`, `serde`, `serde_json`, `thiserror` and `soos-push-protocol`, all from `[workspace.dependencies]`. `ciborium`,
`hmac`, `aes-gcm` and `getrandom` left `crates/remote/Cargo.toml` with this crate (SPL11).
