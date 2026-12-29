//! Error definitions for the biometric storage subsystem.

use std::path::PathBuf;

use thiserror::Error;

/// Enumeration of errors that can occur during biometric store operations.
#[derive(Debug, Error)]
pub enum BiometricStoreError {
    /// Standard I/O error occurred during file or directory operations.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Cryptographic operation failed (encryption, decryption, or authentication tag verification).
    #[error("Cryptographic operation failed: {0}")]
    Crypto(String),

    /// CBOR serialization or deserialization failed.
    #[error("Serialization error: {0}")]
    Serialization(String),

    /// Template metadata validation failed (e.g., empty model name, NaN floats).
    #[error("Invalid template metadata: {0}")]
    InvalidMetadata(String),

    /// Storage path or file name is invalid.
    #[error("Invalid store path: {0}")]
    InvalidPath(String),

    /// Template file on disk is corrupt or has invalid header/size.
    #[error("Corrupted template file: {0}")]
    CorruptFile(String),

    /// Master key generation, derivation, or loading error.
    #[error("Key error: {0}")]
    KeyError(String),

    /// The advisory store lock could not be acquired within the lock timeout (GitHub #289):
    /// another `enroll`, `delete`, `import` or `migrate` holds it. Nothing was changed.
    #[error("Biometric store is busy: {0}")]
    LockTimeout(String),

    /// The template file changed between the migration read and its rewrite (GitHub #289):
    /// the newer state is kept and the migration of that file is refused.
    #[error("Template changed concurrently: {0}")]
    ChangedConcurrently(String),

    /// [`crate::BiometricStore::enroll_if_absent`] found a template for this UID under the
    /// store lock (GitHub #291): nothing was written and the enrolled template is unchanged.
    #[error("UID {0} is already enrolled; the existing template was left unchanged")]
    AlreadyEnrolled(u32),

    /// The key file is missing while the store still holds encrypted data (GitHub #635): no
    /// key is minted, so the data stays decryptable once the key is restored.
    #[error(
        "Key file '{}' is missing while the store holds encrypted data; restore the key from a \
         backup or purge the store (no new key is created)",
        key_path.display()
    )]
    MissingKeyWithData {
        /// Path of the missing key file.
        key_path: PathBuf,
    },

    /// A key rotation runs or was interrupted (`<key>.next` exists, or the key lock is held
    /// exclusively): the key may not be used until `soos-enroll rekey` completes it.
    #[error("A key rotation is in progress or unfinished; run 'soos-enroll rekey' to complete it")]
    KeyRotationInProgress,

    /// The key lock is held by a process that uses the key (`soos-daemon`, `soos-enroll`,
    /// `soos-gui`): a rotation cannot start.
    #[error(
        "The key is in use by soos-daemon, soos-enroll or the soos desktop app; a key rotation cannot start"
    )]
    KeyInUse,

    /// A stored file decrypts with neither the current nor the staged key: the rotation is
    /// refused before any file is rewritten.
    #[error(
        "Stored file '{}' decrypts with neither the current nor the staged key; nothing was rewritten",
        path.display()
    )]
    RekeyUndecryptable {
        /// Path of the unreadable file.
        path: PathBuf,
    },

    /// A rotation stopped after rewriting files: both keys are kept and a new run resumes.
    #[error("Key rotation incomplete: {0}; both keys are kept, run 'soos-enroll rekey' again")]
    RekeyIncomplete(String),

    /// The store directory of a key rotation is missing or holds no template (GitHub #949): the
    /// store that uses the key may live elsewhere, so the key is not replaced.
    #[error(
        "Store directory '{}' is missing or holds no template; the key was not replaced",
        dir.display()
    )]
    EmptyStore {
        /// The template directory.
        dir: PathBuf,
    },

    /// Sealing with `systemd-creds` is not possible on this host (GitHub #501): program
    /// missing, systemd too old, no usable TPM2, or a signed PCR policy key present. Nothing
    /// was changed.
    #[error("Key sealing is unavailable: {0}; the plain key files are kept")]
    SealingUnavailable(String),

    /// Both the plain key file and its sealed credential exist: a `keys seal` / `keys unseal`
    /// was interrupted, or a plain key was created beside a sealed one (GitHub #933). The key is
    /// not used until the command is run again (GitHub #501).
    #[error(
        "The key exists both as the plain file '{}' and as the sealed credential '{}', the form \
         a sealed store uses; run 'soos-enroll keys seal --tpm2' or 'soos-enroll keys unseal' \
         again, which compares them. Delete neither file by hand: one may be the only copy of \
         the real key",
        key_path.display(),
        crate::sealing::sealed_key_path(key_path).display()
    )]
    KeySealIncomplete {
        /// Path of the plain key file.
        key_path: PathBuf,
    },

    /// The plain key file and its sealed credential hold different keys, or a freshly written
    /// credential did not decrypt to the key it seals: nothing was removed (GitHub #501).
    #[error(
        "The plain key '{}' and the sealed credential '{}' do not hold the same key; nothing was \
         changed. If both files exist, the credential is the form a sealed store uses, and the \
         plain file may come from a later install or upgrade. Delete neither: stop soos-daemon, \
         move the plain file to a root-only directory, start soos-daemon and check that face \
         unlock (evidence.key: the snapshots) works; if it does not, move the file back",
        key_path.display(),
        crate::sealing::sealed_key_path(key_path).display()
    )]
    SealedKeyMismatch {
        /// Path of the plain key file.
        key_path: PathBuf,
    },

    /// A `systemd-creds` invocation failed (exit status or reason only; its input and output
    /// are never reported).
    #[error("systemd-creds failed: {0}")]
    CredentialCommand(String),
}
