//! Bounded identifiers of the key store. The credential id and the public key are credential
//! material: they never appear in `Debug` output and have no `Display`.

use std::fmt;

use p256::ecdsa::VerifyingKey;
use subtle::ConstantTimeEq;

use crate::hex;

/// Bytes of a [`KeyId`].
pub const KEY_ID_BYTES: usize = 16;
/// Largest accepted credential id (real keys use 16 to about 200 bytes).
pub const MAX_CREDENTIAL_ID_BYTES: usize = 255;
/// Bytes of an uncompressed SEC1 P-256 point.
pub const PUBLIC_KEY_BYTES: usize = 65;
/// Longest user name.
pub const MAX_USER_NAME_LEN: usize = 32;
/// Longest key label.
pub const MAX_LABEL_LEN: usize = 32;
/// Longest filesystem UUID of a plain stick.
pub const MAX_VOLUME_ID_LEN: usize = 64;

/// An identifier input refused; fixed English reason classes, never a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdError {
    /// An all-zero identifier (never random).
    AllZero,
    /// Not exactly the expected lowercase hex.
    Hex,
    /// A user name outside `[A-Za-z0-9_][A-Za-z0-9._-]{0,31}`.
    UserName,
    /// A label outside `[A-Za-z0-9._-]{1,32}`.
    Label,
    /// A credential id of 0 or more than [`MAX_CREDENTIAL_ID_BYTES`] bytes.
    CredentialIdLength,
    /// Not an uncompressed SEC1 P-256 point on the curve.
    PublicKey,
    /// A filesystem UUID outside `[A-Za-z0-9][A-Za-z0-9-]{0,63}`.
    Volume,
}

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AllZero => "identifier is all zero",
            Self::Hex => "identifier is not lowercase hex of the expected length",
            Self::UserName => "user name is invalid",
            Self::Label => "key label is invalid",
            Self::CredentialIdLength => "credential id length is out of bounds",
            Self::PublicKey => "public key is not an uncompressed P-256 point",
            Self::Volume => "filesystem UUID is invalid",
        })
    }
}

impl std::error::Error for IdError {}

/// Random 16-byte identifier of one enrolled key, shown by `soos-admin key list` and used by
/// `soos-admin key revoke`. Not a secret.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyId([u8; KEY_ID_BYTES]);

impl KeyId {
    /// A key id from random bytes.
    ///
    /// # Errors
    /// [`IdError::AllZero`].
    pub fn from_bytes(bytes: [u8; KEY_ID_BYTES]) -> Result<Self, IdError> {
        if bytes == [0; KEY_ID_BYTES] {
            return Err(IdError::AllZero);
        }
        Ok(Self(bytes))
    }

    /// Parses exactly 32 lowercase hex digits.
    ///
    /// # Errors
    /// [`IdError::Hex`] or [`IdError::AllZero`].
    pub fn parse(text: &str) -> Result<Self, IdError> {
        Self::from_bytes(hex::decode_array(text).ok_or(IdError::Hex)?)
    }

    /// The raw bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; KEY_ID_BYTES] {
        &self.0
    }

    /// 32 lowercase hex digits.
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex::encode(&self.0)
    }
}

impl fmt::Debug for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyId({})", self.to_hex())
    }
}

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// A local account name: `[A-Za-z0-9_][A-Za-z0-9._-]{0,31}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UserName(String);

impl UserName {
    /// Parses a user name.
    ///
    /// # Errors
    /// [`IdError::UserName`].
    pub fn parse(text: &str) -> Result<Self, IdError> {
        let bytes = text.as_bytes();
        let first_ok = bytes
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
        let rest_ok = bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
        if !first_ok || !rest_ok || bytes.len() > MAX_USER_NAME_LEN {
            return Err(IdError::UserName);
        }
        Ok(Self(text.to_owned()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An owner-chosen key label: `[A-Za-z0-9._-]{1,32}` (no space: the store codec is
/// space-separated).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Label(String);

impl Label {
    /// Parses a label.
    ///
    /// # Errors
    /// [`IdError::Label`].
    pub fn parse(text: &str) -> Result<Self, IdError> {
        let ok = !text.is_empty()
            && text.len() <= MAX_LABEL_LEN
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
        if !ok {
            return Err(IdError::Label);
        }
        Ok(Self(text.to_owned()))
    }

    /// The label.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The filesystem UUID of a plain stick, as `blkid` prints it (`ABCD-1234` for FAT, the
/// RFC 4122 form for ext4): `[A-Za-z0-9][A-Za-z0-9-]{0,63}`, so it can never name a path. It
/// only locates the stick (`/dev/disk/by-uuid/<uuid>`); it is not a secret and proves nothing,
/// because a `dd` copy carries the same UUID.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VolumeId(String);

impl VolumeId {
    /// Parses a filesystem UUID.
    ///
    /// # Errors
    /// [`IdError::Volume`].
    pub fn parse(text: &str) -> Result<Self, IdError> {
        let bytes = text.as_bytes();
        let ok = bytes.first().is_some_and(u8::is_ascii_alphanumeric)
            && bytes.len() <= MAX_VOLUME_ID_LEN
            && bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-');
        if !ok {
            return Err(IdError::Volume);
        }
        Ok(Self(text.to_owned()))
    }

    /// The UUID text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The authenticator's credential id (sent in the `allowList`); redacted in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct CredentialId(Vec<u8>);

impl CredentialId {
    /// A credential id of 1..=[`MAX_CREDENTIAL_ID_BYTES`] bytes.
    ///
    /// # Errors
    /// [`IdError::CredentialIdLength`].
    pub fn new(bytes: &[u8]) -> Result<Self, IdError> {
        if bytes.is_empty() || bytes.len() > MAX_CREDENTIAL_ID_BYTES {
            return Err(IdError::CredentialIdLength);
        }
        Ok(Self(bytes.to_vec()))
    }

    /// The raw bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Constant-time equality with received bytes.
    #[must_use]
    pub fn matches(&self, other: &[u8]) -> bool {
        self.0.len() == other.len() && bool::from(self.0.as_slice().ct_eq(other))
    }
}

impl fmt::Debug for CredentialId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CredentialId(<redacted {} bytes>)", self.0.len())
    }
}

/// The credential's ES256 public key: an uncompressed SEC1 P-256 point on the curve; redacted
/// in `Debug`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PublicKey([u8; PUBLIC_KEY_BYTES]);

impl PublicKey {
    /// Parses exactly 65 bytes `0x04 || x || y` of a point on the curve.
    ///
    /// # Errors
    /// [`IdError::PublicKey`].
    pub fn from_sec1(bytes: &[u8]) -> Result<Self, IdError> {
        let point: [u8; PUBLIC_KEY_BYTES] = bytes.try_into().map_err(|_| IdError::PublicKey)?;
        if point.first() != Some(&0x04) || VerifyingKey::from_sec1_bytes(&point).is_err() {
            return Err(IdError::PublicKey);
        }
        Ok(Self(point))
    }

    /// The SEC1 bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; PUBLIC_KEY_BYTES] {
        &self.0
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PublicKey(<redacted>)")
    }
}
