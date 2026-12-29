//! Error types for the evidence-store crate.

use std::path::PathBuf;

use thiserror::Error;

/// Error variants encountered during evidence persistence, encryption, or rotation.
#[derive(Debug, Error)]
pub enum EvidenceStoreError {
    /// Evidence storage is disabled in configuration.
    #[error("Evidence storage is disabled in configuration")]
    Disabled,

    /// Daily capture limit exceeded for a specific UID.
    #[error("Daily capture cap exceeded for UID {uid} on {date}: reached limit of {cap}")]
    DailyCapExceeded {
        /// User identifier.
        uid: u32,
        /// Configured daily cap.
        cap: u32,
        /// Date string in `YYYY-MM-DD` format.
        date: String,
    },

    /// Global daily capture limit across all UIDs exceeded (GitHub #276).
    #[error("Global daily capture cap exceeded on {date}: reached limit of {cap}")]
    GlobalDailyCapExceeded {
        /// Configured global daily cap.
        cap: u32,
        /// Date string in `YYYY-MM-DD` format.
        date: String,
    },

    /// Cryptographic encryption or decryption failure.
    #[error("Cryptographic operation failed: {0}")]
    Crypto(String),

    /// Key management or loading error.
    #[error("Master key error: {0}")]
    KeyError(String),

    /// Corrupted ciphertext, invalid magic header, or truncated payload.
    #[error("Corrupt or invalid evidence payload: {0}")]
    CorruptPayload(String),

    /// Filesystem or I/O failure.
    #[error("Filesystem I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Serialization or deserialization failure.
    #[error("Serialization error: {0}")]
    Serialization(String),

    /// Invalid date format string.
    #[error("Invalid date format: {0}")]
    InvalidDate(String),

    /// Invalid UID parameter.
    #[error("Invalid UID {0}: must be a valid POSIX UID")]
    InvalidUid(u32),

    /// Frame metadata or payload is inconsistent, out of bounds, or of an unsupported
    /// record version (GitHub #181).
    #[error("Invalid evidence frame: {0}")]
    InvalidFrame(String),

    /// The exclusive base-directory lock could not be taken within the store's lock
    /// timeout (GitHub #310): another retention or migration holds it.
    #[error("Evidence store lock timeout: {0}")]
    LockTimeout(String),

    /// Invalid storage path, symlink detected, or path traversal attempt.
    #[error("Invalid store path: {0}")]
    InvalidPath(String),

    /// The evidence key is missing while snapshots exist (GitHub #635): no key is minted, so
    /// the snapshots stay decryptable once the key is restored.
    #[error(
        "Key file '{}' is missing while the evidence store holds snapshots; restore the key from \
         a backup or purge the store (no new key is created)",
        key_path.display()
    )]
    MissingKeyWithData {
        /// Path of the missing key file.
        key_path: PathBuf,
    },

    /// A key rotation of the evidence key is unfinished (`evidence.key.next` exists).
    #[error("A key rotation is in progress or unfinished; run 'soos-enroll rekey' to complete it")]
    KeyRotationInProgress,

    /// A snapshot decrypts with neither the current nor the staged key: the rotation is
    /// refused before any file is rewritten.
    #[error(
        "Stored file '{}' decrypts with neither the current nor the staged key; nothing was rewritten",
        path.display()
    )]
    RekeyUndecryptable {
        /// Path of the unreadable snapshot.
        path: PathBuf,
    },

    /// A rotation stopped after rewriting files: both keys are kept and a new run resumes.
    #[error("Key rotation incomplete: {0}; both keys are kept, run 'soos-enroll rekey' again")]
    RekeyIncomplete(String),

    /// The store directory of a key rotation is missing or holds no snapshot (GitHub #949): the
    /// store that uses the key may live elsewhere, so the key is not replaced.
    #[error(
        "Store directory '{}' is missing or holds no snapshot; the key was not replaced",
        dir.display()
    )]
    EmptyStore {
        /// The evidence base directory.
        dir: PathBuf,
    },
}
