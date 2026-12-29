//! `soos-biometric-store`: Encrypted biometric embedding storage with CRUD operations.
//!
//! Provides AES-256-GCM authenticated encryption at rest for biometric templates,
//! atomic file writes with strict POSIX permissions (`0600`), metadata tracking,
//! and automatic memory zeroization on drop.

#![forbid(unsafe_code)]

pub mod crypto;
pub mod error;
pub mod keys;
pub mod presence;
pub mod rekey;
pub mod sealing;
pub mod store;
pub mod template;

pub use crypto::{
    decrypt_payload, decrypt_template_payload, encrypt_payload, encrypt_template_payload,
    template_aad, MasterKey, PayloadFormat, BOUND_FORMAT_MARKER, MAGIC_HEADER, MASTER_KEY_LEN,
    NONCE_LEN, PAYLOAD_FORMAT_VERSION, TAG_LEN, TEMPLATE_AAD_DOMAIN,
};
pub use error::BiometricStoreError;
pub use keys::{
    key_lock_path, rotation_pending, staged_key_path, KeyLock, KEY_LOCK_FILE_NAME,
    STAGED_KEY_SUFFIX,
};
pub use presence::PRESENCE_OFF_SUFFIX;
pub use rekey::{
    refuse_empty_template_store, rekey_template_store, rekey_template_store_allow_empty,
    rekey_template_store_with, KeyRotationReport, PlainKeyCustody, RotationKeyCustody,
};
pub use sealing::{
    credential_name, key_storage, parse_systemd_version, run_bounded, seal_key_file,
    sealed_key_path, unseal_key_file, unseal_key_if_sealed, CommandOutput, CredentialSealer,
    KeyStorage, SealOutcome, SealedKeyCustody, SystemdCreds, MAX_COMMAND_OUTPUT_BYTES,
    MAX_SEALED_KEY_BYTES, MIN_SYSTEMD_CREDS_VERSION, SEALED_KEY_SUFFIX, SEAL_COMMAND_TIMEOUT,
    SIGNED_PCR_POLICY_KEY_PATHS, SYSTEMD_ANALYZE_PATHS, SYSTEMD_CREDS_PATHS,
};
pub use store::{
    BiometricStore, TempSweepReport, TemplateMigration, TemplateMigrationFailure,
    TemplateMigrationReport, DEFAULT_BIOMETRICS_DIR, MAX_KEY_PROBE_ENTRIES,
    MAX_TEMPLATE_FILE_BYTES, MAX_TEMP_SWEEP_REMOVALS, STORE_LOCK_TIMEOUT, TEMPLATE_EXTENSION,
    TEMP_SWEEP_MIN_AGE,
};
pub use template::{
    classify_account_binding, validate_account_name, AccountBinding, BiometricTemplate,
    TemplateAccount, TemplateMetadata, MAX_ACCOUNT_NAME_LEN,
};
