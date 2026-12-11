//! GitHub #525 (ETH9): `soos-enroll` reads `daemon.toml` once and takes both the camera
//! settings and `[pipeline.thresholds]` from that one text. `parse_daemon_camera_config` is the
//! parsing half of `read_daemon_camera_config`, so the camera settings of a text are exactly
//! those the path reader returns for a file holding that text.
//!
//! Every test uses a temporary directory, never `/etc`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Contractual test suite uses assertions and unwrap"
)]

use soos_camera_v4l::daemon_config::{
    parse_daemon_camera_config, read_daemon_camera_config, read_daemon_config_text,
    DaemonConfigError,
};

#[test]
fn test_eth_parse_matches_the_path_reader() {
    let tmp = tempfile::tempdir().unwrap();
    for body in [
        "",
        "[pipeline]\ncamera_device = \"/dev/video2\"\nsensor_preference = \"rgb\"\n",
        "[pipeline]\ncamera_device = 3\nsensor_preference = \"bogus\"\nallow_virtual_camera = true\n",
        "[pipeline]\nallow_virtual_camera = \"yes\"\n[pipeline.thresholds]\npad_threshold = 0.9\n",
        "pipeline = 1\n",
        "[pipeline\n",
    ] {
        let path = tmp.path().join("daemon.toml");
        std::fs::write(&path, body).unwrap();
        let text = read_daemon_config_text(&path).unwrap();
        assert_eq!(
            parse_daemon_camera_config(&text),
            read_daemon_camera_config(&path),
            "{body:?}"
        );
    }
}

#[test]
fn test_eth_parse_refuses_malformed_text() {
    assert_eq!(
        parse_daemon_camera_config("[pipeline\n"),
        Err(DaemonConfigError::Malformed)
    );
    assert_eq!(
        parse_daemon_camera_config("pipeline = \"x\"\n"),
        Err(DaemonConfigError::Malformed)
    );
}
