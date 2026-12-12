//! `soos-admin key list | revoke` (GitHub #817; ADR 2026-12-12 "Physical Security Key Unlock
//! (FIDO2) and Lock on Removal").
//!
//! Root only: the store is root-owned `0600` under `/var/lib/soos/hwkey/`. `list` prints the
//! key id, user, label, kind and status, never a credential id, public key, pad or counter.
//! `revoke` marks the key revoked for ever (atomic write under the store lock); a revoked key
//! stays listed for the audit trail. `enroll` needs the hardware transport of the next slice.

use serde::Serialize;
use soos_hwkey::{KeyId, KeyListing, StoreError};
use soos_hwkey_adapter::{CredentialStoreFile, StoreFileError};

/// The production store directory.
pub const DEFAULT_HWKEY_DIR: &str = soos_hwkey_adapter::HWKEY_DIR;

/// A refused `key` command; carries no credential material.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyCommandError {
    /// Not run as root.
    #[error("managing physical keys needs root (use sudo)")]
    NotRoot,
    /// The key id is not 32 lowercase hex digits.
    #[error("invalid key id (expected the 32 hex digits shown by `soos-admin key list`)")]
    InvalidKeyId,
    /// The store refused the operation.
    #[error("{0}")]
    Store(StoreFileError),
}

/// Refuses anyone but root.
///
/// # Errors
/// [`KeyCommandError::NotRoot`].
pub fn require_root(euid: u32) -> Result<(), KeyCommandError> {
    if euid == 0 {
        Ok(())
    } else {
        Err(KeyCommandError::NotRoot)
    }
}

/// One listed key, as printed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyRow {
    /// The key id.
    pub key_id: String,
    /// The user.
    pub user: String,
    /// The label.
    pub label: String,
    /// `fido2` or `stick`.
    pub kind: &'static str,
    /// `active`, `revoked` or `compromised`.
    pub status: &'static str,
}

impl From<&KeyListing> for KeyRow {
    fn from(listing: &KeyListing) -> Self {
        Self {
            key_id: listing.key_id.to_hex(),
            user: listing.user.as_str().to_owned(),
            label: listing.label.as_str().to_owned(),
            kind: listing.kind.as_str(),
            status: if listing.compromised {
                "compromised"
            } else {
                listing.status.as_str()
            },
        }
    }
}

/// The enrolled keys of the store in `dir`.
///
/// # Errors
/// [`KeyCommandError::Store`].
pub fn list(dir: &std::path::Path) -> Result<Vec<KeyRow>, KeyCommandError> {
    let store = CredentialStoreFile::new(dir)
        .load()
        .map_err(KeyCommandError::Store)?;
    Ok(store.listing().iter().map(KeyRow::from).collect())
}

/// Revokes `key_id` in the store in `dir`; returns the revoked row.
///
/// # Errors
/// [`KeyCommandError::InvalidKeyId`] or [`KeyCommandError::Store`] (unknown or already revoked
/// key included).
pub fn revoke(dir: &std::path::Path, key_id: &str) -> Result<KeyRow, KeyCommandError> {
    let id = KeyId::parse(key_id).map_err(|_| KeyCommandError::InvalidKeyId)?;
    CredentialStoreFile::new(dir)
        .update(|store| {
            store.revoke(&id)?;
            store
                .listing()
                .iter()
                .find(|l| l.key_id == id)
                .map(KeyRow::from)
                .ok_or(StoreError::NotFound)
        })
        .map_err(KeyCommandError::Store)
}

/// The table form of `key list`.
#[must_use]
pub fn format_table(rows: &[KeyRow]) -> String {
    if rows.is_empty() {
        return "No physical key enrolled.\n".to_owned();
    }
    let mut out = format!(
        "{:<32}  {:<12}  {:<16}  {:<5}  {}\n",
        "KEY ID", "USER", "LABEL", "KIND", "STATUS"
    );
    for row in rows {
        out.push_str(&format!(
            "{:<32}  {:<12}  {:<16}  {:<5}  {}\n",
            row.key_id, row.user, row.label, row.kind, row.status
        ));
    }
    out
}

/// The JSON form of `key list`.
#[must_use]
pub fn format_json(rows: &[KeyRow]) -> String {
    serde_json::to_string(rows).unwrap_or_else(|_| "[]".to_owned())
}
