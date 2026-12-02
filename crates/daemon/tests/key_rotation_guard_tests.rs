//! `soos-daemon` and key rotation (GitHub #494, finding #635; spec
//! AI/architect_spec_key_protection.md §3.3-§3.4; row KPR14): the daemon takes the shared key
//! lock before any key, refuses to start on an unfinished rotation and never mints a key over
//! existing templates. `initialize_pipeline` decides all of this before the model step.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and expect"
)]

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;

use soos_biometric_store::{
    key_lock_path, staged_key_path, BiometricStore, BiometricStoreError, BiometricTemplate,
    KeyLock, MasterKey,
};
use soos_daemon::config::PipelineConfig;
use soos_daemon::error::DaemonError;
use soos_daemon::pipeline::initialize_pipeline;
use tempfile::tempdir;
use zeroize::Zeroizing;

fn config_in(dir: &std::path::Path) -> PipelineConfig {
    let mut config = PipelineConfig {
        use_mock_camera: true,
        ..Default::default()
    };
    config.camera.warmup_frames = 0;
    config.models_dir = dir.join("nonexistent_models");
    config.biometrics_dir = dir.join("biometrics");
    config.master_key_path = dir.join("master.key");
    config.evidence.enabled = false;
    config.evidence.base_dir = dir.join("evidence");
    config.evidence.key_path = dir.join("evidence.key");
    config
}

fn enroll(config: &PipelineConfig) {
    let key = MasterKey::load_or_create(&config.master_key_path).unwrap();
    let template = BiometricTemplate::new(
        1000,
        "arcface_w600k_mbf".to_string(),
        "2.0.0".to_string(),
        1_700_000_000,
        Zeroizing::new(vec![0.5; 512]),
    )
    .unwrap();
    BiometricStore::new(&config.biometrics_dir, key)
        .unwrap()
        .enroll(&template)
        .unwrap();
}

#[tokio::test]
async fn test_kpr14_daemon_refuses_an_unfinished_rotation_and_never_mints_over_templates() {
    let dir = tempdir().expect("tempdir");
    let config = config_in(dir.path());
    enroll(&config);

    // Unfinished rotation: the staged key exists.
    let staged = staged_key_path(&config.master_key_path);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staged)
        .unwrap();
    file.write_all(MasterKey::generate().unwrap().as_bytes())
        .unwrap();
    drop(file);
    let res = initialize_pipeline(&config);
    assert!(
        matches!(
            res,
            Err(DaemonError::BiometricStore(
                BiometricStoreError::KeyRotationInProgress
            ))
        ),
        "an unfinished rotation stops the start (fail closed)"
    );
    std::fs::remove_file(&staged).unwrap();

    // Missing key while a template exists: no key is minted.
    std::fs::remove_file(&config.master_key_path).unwrap();
    let res = initialize_pipeline(&config);
    assert!(
        matches!(
            res,
            Err(DaemonError::BiometricStore(
                BiometricStoreError::MissingKeyWithData { .. }
            ))
        ),
        "a missing key over existing templates stops the start"
    );
    assert!(!config.master_key_path.exists());
}

#[tokio::test]
async fn test_kpr14_daemon_start_takes_the_shared_key_lock() {
    let dir = tempdir().expect("tempdir");
    let config = config_in(dir.path());
    let res = initialize_pipeline(&config);
    assert!(
        matches!(res, Err(DaemonError::Inference(_))),
        "fails at the model step, after the keys"
    );
    assert!(
        key_lock_path(&config.master_key_path).is_file(),
        "the key lock file is created next to the master key"
    );
    // The failed start released its lock: a rotation can run.
    drop(KeyLock::try_acquire_exclusive(&key_lock_path(&config.master_key_path)).unwrap());
}
