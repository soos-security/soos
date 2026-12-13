//! The PIN blind relay of a physical security key unlock (GitHub #817 PR 3; ADR 2026-12-12
//! "Physical Security Key PIN Blind Relay and Unlock Modes"; `Docs/IPC_PROTOCOL.md` §15).
//!
//! When `[hwkey] mode` asks for the key, the daemon answers an `Auth` [`crate::Request`] with a
//! [`KeyPinChallenge`] instead of a [`Response`], on the same connection:
//!
//! ```text
//! PAM    -> daemon  Request (Auth)                         tag 0xA0 (unchanged)
//! daemon -> PAM     KeyPinChallenge: key-agreement point   tag 0xB0
//! PAM    -> daemon  KeyPinHash: platform point, pinHashEnc tag 0xA2
//! daemon -> PAM     KeyPinToken: clientDataHash, token     tag 0xB1
//! PAM    -> daemon  KeyPinParam: pinUvAuthParam            tag 0xA3
//! daemon -> PAM     Response (final verdict)               untagged (unchanged)
//! ```
//!
//! The PIN never crosses the socket in any form: `pam_soos.so` runs the CTAP2 PIN/UV auth
//! protocol 2 key agreement itself, and an honest daemon relays ciphertexts it cannot read (the
//! PIN hash encrypted under a key the PAM module shares with the key-agreement point the daemon
//! forwarded, then the PIN token encrypted under the same key). Threat model: the PAM module
//! cannot authenticate that point, so a compromised root daemon could substitute its own and
//! learn `LEFT(SHA-256(PIN), 16)`, which is PIN-equivalent towards the key. That is accepted:
//! root can read the PAM process memory anyway. The relay protects the PIN against a daemon
//! that logs or keeps what it relays, and against a non-root impostor on the socket (the PAM
//! module checks with `SO_PEERCRED` that the daemon end is root before sending the hash). Every message is fixed-size, carries the
//! [`CURRENT_VERSION`] and the 256-bit `request_id` of the `Auth` request it continues, and
//! travels with a one-byte tag trailer (`>= 0x80`, never the last byte of an untagged
//! [`Response`], whose last field is a varint). Decoding is strict: one tag, the exact body,
//! nothing else. Any refusal, at any step, is a plain [`Response`] and the connection closes.
//!
//! `Debug` output of every message is redacted, and the messages are zeroized on drop.

use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::codec::{decode_payload_exact, encode_with_limit_and_trailer, CodecError};
use crate::message::{MessageError, MESSAGE_TAG_MIN};
use crate::types::{RequestId, Response, CURRENT_VERSION, MAX_MESSAGE_SIZE};

/// Tag of a [`KeyPinHash`] (client to daemon).
pub const MESSAGE_TAG_KEY_PIN_HASH: u8 = 0xA2;
/// Tag of a [`KeyPinParam`] (client to daemon).
pub const MESSAGE_TAG_KEY_PIN_PARAM: u8 = 0xA3;
/// Tag of a [`KeyPinChallenge`] (daemon to client).
pub const MESSAGE_TAG_KEY_PIN_CHALLENGE: u8 = 0xB0;
/// Tag of a [`KeyPinToken`] (daemon to client).
pub const MESSAGE_TAG_KEY_PIN_TOKEN: u8 = 0xB1;
/// The only PIN/UV auth protocol of the relay.
pub const KEY_RELAY_PIN_PROTOCOL: u8 = 2;

/// Daemon to client: the security key's key-agreement point (P-256, protocol 2).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyPinChallenge {
    /// Protocol version.
    pub version: u8,
    /// The `request_id` of the `Auth` request this relay continues.
    pub request_id: RequestId,
    /// The PIN/UV auth protocol ([`KEY_RELAY_PIN_PROTOCOL`]).
    pub pin_protocol: u8,
    /// x-coordinate of the key's key-agreement point.
    pub key_agreement_x: [u8; 32],
    /// y-coordinate of the key's key-agreement point.
    pub key_agreement_y: [u8; 32],
}

/// Client to daemon: the platform key-agreement point and `pinHashEnc` (IV and one block).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyPinHash {
    /// Protocol version.
    pub version: u8,
    /// The `request_id` of the relay.
    pub request_id: RequestId,
    /// x-coordinate of the platform key-agreement point.
    pub platform_x: [u8; 32],
    /// y-coordinate of the platform key-agreement point.
    pub platform_y: [u8; 32],
    /// `pinHashEnc`: IV (16 bytes) and `AES-256-CBC(LEFT(SHA-256(PIN), 16))` (16 bytes),
    /// encrypted under a key the daemon does not have.
    pub pin_hash_enc: [u8; 32],
}

/// Daemon to client: the `clientDataHash` the key will sign and the encrypted PIN token.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyPinToken {
    /// Protocol version.
    pub version: u8,
    /// The `request_id` of the relay.
    pub request_id: RequestId,
    /// The `clientDataHash` of the daemon's single-use unlock challenge.
    pub client_data_hash: [u8; 32],
    /// IV of the encrypted PIN token.
    pub token_iv: [u8; 16],
    /// The PIN token encrypted by the key (two AES blocks), unreadable by the daemon.
    pub token_ciphertext: [u8; 32],
}

/// Client to daemon: the `pinUvAuthParam` of the `clientDataHash` (HMAC-SHA-256 under the PIN
/// token).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyPinParam {
    /// Protocol version.
    pub version: u8,
    /// The `request_id` of the relay.
    pub request_id: RequestId,
    /// `pinUvAuthParam` (protocol 2: 32 bytes).
    pub pin_uv_auth_param: [u8; 32],
}

macro_rules! relay_message {
    ($name:ident, $tag:expr, [$($field:ident),*]) => {
        impl core::fmt::Debug for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                write!(f, concat!(stringify!($name), "(version {}, <redacted>)"), self.version)
            }
        }

        impl Zeroize for $name {
            fn zeroize(&mut self) {
                self.version.zeroize();
                self.request_id.zeroize();
                $(self.$field.zeroize();)*
            }
        }

        impl Drop for $name {
            fn drop(&mut self) {
                self.zeroize();
            }
        }

        impl $name {
            /// The tag trailer of this message.
            pub const TAG: u8 = $tag;

            /// Encodes the message as a tagged, length-prefixed frame bounded by
            /// [`MAX_MESSAGE_SIZE`].
            ///
            /// # Errors
            /// [`CodecError::Serialize`] or [`CodecError::MessageTooLarge`].
            pub fn encode(&self) -> Result<Vec<u8>, CodecError> {
                encode_with_limit_and_trailer(self, MAX_MESSAGE_SIZE, Some($tag))
            }

            /// Whether the message carries [`CURRENT_VERSION`] and continues `request_id`.
            #[must_use]
            pub fn continues(&self, request_id: &RequestId) -> bool {
                self.version == CURRENT_VERSION && self.request_id == *request_id
            }
        }
    };
}

relay_message!(
    KeyPinChallenge,
    MESSAGE_TAG_KEY_PIN_CHALLENGE,
    [pin_protocol, key_agreement_x, key_agreement_y]
);
relay_message!(
    KeyPinHash,
    MESSAGE_TAG_KEY_PIN_HASH,
    [platform_x, platform_y, pin_hash_enc]
);
relay_message!(
    KeyPinToken,
    MESSAGE_TAG_KEY_PIN_TOKEN,
    [client_data_hash, token_iv, token_ciphertext]
);
relay_message!(KeyPinParam, MESSAGE_TAG_KEY_PIN_PARAM, [pin_uv_auth_param]);

/// SEC1 uncompressed point `0x04 || x || y`.
#[must_use]
pub fn sec1_point(x: &[u8; 32], y: &[u8; 32]) -> [u8; 65] {
    let mut point = [0u8; 65];
    for (dst, src) in point
        .iter_mut()
        .zip(core::iter::once(&4u8).chain(x.iter()).chain(y.iter()))
    {
        *dst = *src;
    }
    point
}

/// Splits a SEC1 uncompressed point into its coordinates; `None` for any other encoding.
#[must_use]
pub fn split_sec1_point(point: &[u8]) -> Option<([u8; 32], [u8; 32])> {
    let (tag, coords) = point.split_first()?;
    if *tag != 4 || coords.len() != 64 {
        return None;
    }
    let (x, y) = coords.split_at(32);
    Some((x.try_into().ok()?, y.try_into().ok()?))
}

/// What the daemon sent in answer to an `Auth` request or a relay step.
#[derive(Debug, PartialEq, Eq)]
pub enum DaemonReply {
    /// The final verdict (untagged, exactly as before the relay existed).
    Response(Response),
    /// The relay starts: the key's key-agreement point.
    KeyPinChallenge(KeyPinChallenge),
    /// The encrypted PIN token and the `clientDataHash`.
    KeyPinToken(KeyPinToken),
}

/// Decodes one daemon payload (the bytes after the 4-byte length prefix): an untagged
/// [`Response`], or a tagged relay message. Strict: the body must be consumed exactly.
///
/// # Errors
/// [`MessageError::Empty`], [`MessageError::UnknownTag`] for a reserved byte naming no daemon
/// message, or [`MessageError::Malformed`].
pub fn decode_daemon_reply(payload: &[u8]) -> Result<DaemonReply, MessageError> {
    let (&last, body) = payload.split_last().ok_or(MessageError::Empty)?;
    if last < MESSAGE_TAG_MIN {
        return decode_payload_exact::<Response>(payload)
            .map(DaemonReply::Response)
            .map_err(|_| MessageError::Malformed);
    }
    match last {
        MESSAGE_TAG_KEY_PIN_CHALLENGE => decode_payload_exact::<KeyPinChallenge>(body)
            .map(DaemonReply::KeyPinChallenge)
            .map_err(|_| MessageError::Malformed),
        MESSAGE_TAG_KEY_PIN_TOKEN => decode_payload_exact::<KeyPinToken>(body)
            .map(DaemonReply::KeyPinToken)
            .map_err(|_| MessageError::Malformed),
        other => Err(MessageError::UnknownTag(other)),
    }
}

/// Decodes a client relay payload that must carry `tag`.
fn decode_tagged<T: serde::de::DeserializeOwned>(
    payload: &[u8],
    tag: u8,
) -> Result<T, MessageError> {
    let (&last, body) = payload.split_last().ok_or(MessageError::Empty)?;
    if last != tag {
        return Err(if last >= MESSAGE_TAG_MIN {
            MessageError::UnknownTag(last)
        } else {
            MessageError::Malformed
        });
    }
    decode_payload_exact::<T>(body).map_err(|_| MessageError::Malformed)
}

/// Decodes the client's [`KeyPinHash`] payload (tag [`MESSAGE_TAG_KEY_PIN_HASH`] only).
///
/// # Errors
/// [`MessageError`]: any other tag, an untagged payload or a malformed body.
pub fn decode_key_pin_hash(payload: &[u8]) -> Result<KeyPinHash, MessageError> {
    decode_tagged(payload, MESSAGE_TAG_KEY_PIN_HASH)
}

/// Decodes the client's [`KeyPinParam`] payload (tag [`MESSAGE_TAG_KEY_PIN_PARAM`] only).
///
/// # Errors
/// [`MessageError`]: any other tag, an untagged payload or a malformed body.
pub fn decode_key_pin_param(payload: &[u8]) -> Result<KeyPinParam, MessageError> {
    decode_tagged(payload, MESSAGE_TAG_KEY_PIN_PARAM)
}
