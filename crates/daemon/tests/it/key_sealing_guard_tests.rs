//! `soos-daemon` and sealed store keys (GitHub #501, batch 17 part B; spec
//! AI/architect_spec_key_sealing.md §3; row KSL12): a sealed key that cannot be decrypted, an
//! unfinished seal/unseal or an unfinished sealed rotation stops the start (fail closed: PAM
//! then falls back to the password), and no plain key is ever minted next to a credential.
//!
//! Hardware-free: the credential written here is garbage, so `systemd-creds decrypt` (when the
//! host has it) or the missing program refuses it; either way the start must fail.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and expect"
)]

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use soos_biometric_store::{
    sealed_key_path, staged_key_path, BiometricStore, BiometricStoreError, BiometricTemplate,
    MasterKey,
};
use soos_daemon::config::PipelineConfig;
use soos_daemon::error::DaemonError;
use soos_daemon::pipeline::initialize_pipeline;
use tempfile::tempdir;
use zeroize::Zeroizing;

fn config_in(dir: &Path) -> PipelineConfig {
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

fn write_private(path: &Path, bytes: &[u8]) {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(bytes).unwrap();
}

#[tokio::test]
async fn test_ksl12_daemon_fails_closed_on_sealed_key_problems() {
    let dir = tempdir().expect("tempdir");
    let config = config_in(dir.path());
    enroll(&config);
    let sealed = sealed_key_path(&config.master_key_path);

    // Unfinished seal/unseal: both copies present.
    write_private(&sealed, b"not a credential");
    let res = initialize_pipeline(&config);
    assert!(
        matches!(
            res,
            Err(DaemonError::BiometricStore(
                BiometricStoreError::KeySealIncomplete { .. }
            ))
        ),
        "both the plain key and a credential: no start until the command finishes"
    );

    // Sealed only, undecryptable credential: no start, and no key minted over the templates.
    std::fs::remove_file(&config.master_key_path).unwrap();
    let res = initialize_pipeline(&config);
    assert!(
        matches!(res, Err(DaemonError::BiometricStore(_))),
        "an undecryptable sealed key stops the start"
    );
    assert!(
        !config.master_key_path.exists(),
        "a sealed store never gets a plain key minted next to it"
    );

    // Unfinished sealed rotation: the staged credential exists.
    write_private(&staged_key_path(&sealed), b"staged credential");
    let res = initialize_pipeline(&config);
    assert!(
        matches!(
            res,
            Err(DaemonError::BiometricStore(
                BiometricStoreError::KeyRotationInProgress
            ))
        ),
        "a staged credential is an unfinished rotation"
    );
}
