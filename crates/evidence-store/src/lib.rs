//! Local encrypted anti-intrusion evidence snapshot storage for the soos daemon.
//!
//! Provides strictly opt-in encrypted snapshot storage with 7-day retention
//! rotation and per-UID daily capture limits under `/var/lib/soos/evidence/`.

#![forbid(unsafe_code)]

pub mod config;
pub mod crypto;
pub mod error;
pub mod frame;
pub mod rekey;
pub mod snapshot;
pub mod store;

pub use config::{
    EvidenceConfig, DEFAULT_DAILY_CAP_PER_UID, DEFAULT_DAILY_CAP_TOTAL, DEFAULT_EVIDENCE_DIR,
    DEFAULT_KEY_PATH, DEFAULT_RETENTION_DAYS,
};
pub use crypto::MasterKey;
pub use error::EvidenceStoreError;
pub use frame::{
    EvidenceFrame, EvidencePixelFormat, FrameBytes, FrameMetadata, EVIDENCE_RECORD_VERSION,
    LEGACY_EVIDENCE_RECORD_VERSION, MAX_EVIDENCE_DIMENSION, MAX_EVIDENCE_FILE_BYTES,
    MAX_EVIDENCE_IMAGE_BYTES,
};
pub use rekey::{
    refuse_empty_snapshot_store, refuse_linked_snapshots, rekey_snapshot_store,
    rekey_snapshot_store_allow_empty, rekey_snapshot_store_with, staged_key_path,
    KeyRotationReport, PlainKeyCustody, RotationKeyCustody, STAGED_KEY_SUFFIX,
};
pub use snapshot::{
    format_date_from_timestamp, EvidenceRecord, RetentionReport, SnapshotMigrationFailure,
    SnapshotMigrationReport, SnapshotResult,
};
pub use store::{
    CapHeadroom, EvidenceStore, SnapshotClass, TempSweepReport, DAILY_COUNT_FILE_PREFIX,
    DAILY_RING_FILE_PREFIX, EVIDENCE_LOCK_TIMEOUT, FRAME_SNAPSHOT_EXTENSION,
    FUTURE_PARTITION_TOLERANCE_DAYS, MAX_KEY_PROBE_ENTRIES, MAX_TEMP_SWEEP_REMOVALS, MAX_VALID_UID,
    OPAQUE_SNAPSHOT_EXTENSION, TEMP_SWEEP_MIN_AGE,
};
