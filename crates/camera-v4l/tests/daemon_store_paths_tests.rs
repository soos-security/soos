//! ESP6 (GitHub #949): the parser of the store and key paths of `daemon.toml` for `soos-enroll`.
//! Its equality with the loader of `soos-daemon` is pinned in the daemon's `config_tests.rs`.

#![allow(
    clippy::unwrap_used,
    reason = "Contractual test suite uses assertions and unwrap"
)]

use soos_camera_v4l::daemon_config::{
    parse_daemon_store_paths, DaemonStorePathError, DaemonStorePaths,
};
use std::path::PathBuf;

#[test]
fn test_esp6_the_four_keys_are_read_as_written() {
    let all = parse_daemon_store_paths(
        "[pipeline]\nbiometrics_dir = \"/srv/t\"\nmaster_key_path = \"/srv/m.key\"\n\
         [pipeline.evidence]\nbase_dir = \"/srv/e\"\nkey_path = \"/srv/e.key\"\n",
    )
    .unwrap();
    assert_eq!(
        all,
        DaemonStorePaths {
            biometrics_dir: Some(PathBuf::from("/srv/t")),
            master_key_path: Some(PathBuf::from("/srv/m.key")),
            evidence_dir: Some(PathBuf::from("/srv/e")),
            evidence_key_path: Some(PathBuf::from("/srv/e.key")),
        }
    );
    for absent in ["", "[pipeline]\n", "[pipeline.evidence]\nenabled = true\n"] {
        assert_eq!(
            parse_daemon_store_paths(absent).unwrap(),
            DaemonStorePaths::default(),
            "{absent:?}"
        );
    }
}

/// What the typed loader of soos-daemon refuses is an error, never an absent key, and the
/// message names the key without its value.
#[test]
fn test_esp6_an_unusable_text_is_an_error() {
    for malformed in [
        "[pipeline\n",
        "pipeline = 1\n",
        "[pipeline]\nevidence = 1\n",
    ] {
        assert_eq!(
            parse_daemon_store_paths(malformed),
            Err(DaemonStorePathError::Malformed),
            "{malformed:?}"
        );
    }
    for (text, key) in [
        (
            "[pipeline]\nbiometrics_dir = 4242\n",
            "[pipeline] biometrics_dir",
        ),
        (
            "[pipeline]\nmaster_key_path = 4242\n",
            "[pipeline] master_key_path",
        ),
        (
            "[pipeline.evidence]\nbase_dir = 4242\n",
            "[pipeline.evidence] base_dir",
        ),
        (
            "[pipeline.evidence]\nkey_path = 4242\n",
            "[pipeline.evidence] key_path",
        ),
    ] {
        let message = parse_daemon_store_paths(text).unwrap_err().to_string();
        assert!(message.contains(key), "{message}");
        assert!(!message.contains("4242"), "{message}");
    }
}
