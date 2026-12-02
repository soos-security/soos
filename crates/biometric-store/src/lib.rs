//! `soos-biometric-store`: Encrypted biometric embedding storage with CRUD operations.
//!
//! Provides AES-256-GCM authenticated encryption at rest for biometric templates,
//! atomic file writes with strict POSIX permissions (`0600`), metadata tracking,
//! and automatic memory zeroization on drop.

#![forbid(unsafe_code)]

pub mod crypto;
pub mod error;
pub mod keys;
pub mod rekey;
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
pub use rekey::{rekey_template_store, KeyRotationReport};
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
