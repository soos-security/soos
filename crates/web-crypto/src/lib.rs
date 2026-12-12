//! Pure web cryptography of the soos remote companion (GitHub #671, PR 1 of the split of the
//! companion; spec `AI/architect_spec_split_remote_daemon.md` sections 4 and 5; ADR 2026-12-10
//! "Split of `soos-remote` Into Domain Crates").
//!
//! - [`webauthn`]: the WebAuthn Level 3 ES256 verification subset (attestation `none`);
//! - [`webpush`]: the VAPID key and JWT (RFC 8292) and the RFC 8291 `aes128gcm` encryption;
//! - [`random`]: the CSPRNG seam ([`RandomSource`], [`RandomError`], [`system_random`]),
//!   `getrandom::fill` being the only random source.
//!
//! No I/O besides `getrandom`, no clock, no logging, no Tokio. The test-only feature
//! `soft-authenticator` adds [`soft_authenticator`], deterministic software passkey fixtures,
//! enabled only from `[dev-dependencies]` tables (owner answer Q5 of GitHub #671).
//!
//! This file is the single source of the constants of these modules; the companion re-exports
//! them at its crate root.

#![forbid(unsafe_code)]

pub mod random;
pub mod webauthn;
pub mod webpush;

#[cfg(feature = "soft-authenticator")]
pub mod soft_authenticator;

pub use random::{system_random, RandomError, RandomSource};

// ---------------------------------------------------------------------------------------
// WebAuthn (ADR 2026-10-06 "Tailscale Funnel Access and In-House Passkey Authentication for
// `soos-remote`", architect spec §3.1).
// ---------------------------------------------------------------------------------------

/// Decoded `clientDataJSON` bound.
pub const MAX_CLIENT_DATA_JSON_BYTES: usize = 1024;
/// Decoded `attestationObject` bound.
pub const MAX_ATTESTATION_OBJECT_BYTES: usize = 2048;
/// Exact assertion `authenticatorData` length.
pub const ASSERTION_AUTH_DATA_LEN: usize = 37;
/// DER ECDSA signature bound.
pub const MAX_SIGNATURE_BYTES: usize = 72;
/// Credential id bound (WebAuthn L3 §6.5.1).
pub const MAX_CREDENTIAL_ID_BYTES: usize = 1023;
/// Exact user handle length.
pub const USER_HANDLE_BYTES: usize = 16;
/// Challenge length.
pub const CHALLENGE_BYTES: usize = 32;
/// The only accepted COSE algorithm (ES256).
pub const COSE_ALG_ES256: i64 = -7;

// ---------------------------------------------------------------------------------------
// Web Push (architect spec `AI/architect_spec_remote_web_push.md` §3.1).
// ---------------------------------------------------------------------------------------

/// Largest notification payload (plaintext JSON).
pub const MAX_PUSH_PLAINTEXT_BYTES: usize = 1024;
/// RFC 8188 record size of the encrypted body.
pub const PUSH_RECORD_SIZE: u32 = 4096;
/// Plaintext length of the single record of every notification [`webpush::encrypt`] sends:
/// the payload, the `0x02` delimiter and zero padding up to this fixed length (RFC 8188 §2,
/// RFC 8291 §4; GitHub #602, ADR 2026-12-12 "Fixed-Length Web Push Bodies"), so the body
/// length never reveals which payload it carries.
pub const PADDED_RECORD_PLAINTEXT_BYTES: usize = MAX_PUSH_PLAINTEXT_BYTES + 1;
/// Length of every notification body [`webpush::encrypt`] produces: `salt(16) ‖ rs(4) ‖
/// idlen(1) ‖ as_public(65)`, then the padded record and its 16-byte tag (1127 bytes).
pub const PUSH_ENCRYPTED_BODY_BYTES: usize = 86 + PADDED_RECORD_PLAINTEXT_BYTES + 16;
const _: () = assert!(PADDED_RECORD_PLAINTEXT_BYTES + 16 <= PUSH_RECORD_SIZE as usize);
const _: () = assert!(PUSH_ENCRYPTED_BODY_BYTES <= soos_push_protocol::MAX_PUSH_BODY_BYTES);
/// Length of the opaque per-install `Topic` of one message kind
/// ([`webpush::VapidKey::message_topic`]): lowercase hex digits (ASCII letters and digits only,
/// as Apple's push service requires), within the RFC 8030 limit of 32 characters (GitHub #602,
/// ADR 2026-12-12 "Opaque Per-Install Web Push Topics").
pub const PUSH_TOPIC_LEN: usize = 24;
const _: () = assert!(PUSH_TOPIC_LEN <= soos_push_protocol::MAX_TOPIC_LEN);
const _: () =
    assert!(PUSH_TOPIC_LEN > 0 && PUSH_TOPIC_LEN.is_multiple_of(2) && PUSH_TOPIC_LEN <= 64);
/// VAPID JWT lifetime (`exp = now + 12 h`, below Apple's 24 h).
pub const VAPID_JWT_LIFETIME_S: u64 = 43_200;
/// A cached VAPID JWT is reused for at most this long.
pub const VAPID_JWT_REUSE_S: u64 = 3600;
/// A Unix clock below this is implausible: no JWT, nothing sent.
pub const MIN_PLAUSIBLE_UNIX_S: u64 = 1_700_000_000;
