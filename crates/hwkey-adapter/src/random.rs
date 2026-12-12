//! Key ids, nonces and pads from the system CSPRNG (`getrandom`, the only random source).

use soos_hwkey::{KeyId, Nonce, PadSecret};

/// The CSPRNG failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("random source failed")]
pub struct RandomError;

fn fill<const N: usize>() -> Result<[u8; N], RandomError> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| RandomError)?;
    Ok(bytes)
}

/// A random key id (an all-zero draw is drawn again, at most four times).
///
/// # Errors
/// [`RandomError`].
pub fn key_id() -> Result<KeyId, RandomError> {
    (0..4)
        .find_map(|_| fill().ok().and_then(|b| KeyId::from_bytes(b).ok()))
        .ok_or(RandomError)
}

/// A random nonce.
///
/// # Errors
/// [`RandomError`].
pub fn nonce() -> Result<Nonce, RandomError> {
    (0..4)
        .find_map(|_| fill().ok().and_then(|b| Nonce::from_bytes(b).ok()))
        .ok_or(RandomError)
}

/// A random plain-stick pad.
///
/// # Errors
/// [`RandomError`].
pub fn pad_secret() -> Result<PadSecret, RandomError> {
    (0..4)
        .find_map(|_| fill().ok().and_then(|b| PadSecret::from_bytes(b).ok()))
        .ok_or(RandomError)
}
