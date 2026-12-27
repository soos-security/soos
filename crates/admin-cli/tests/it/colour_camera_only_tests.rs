//! Contract tests of the colour-only rule in `soos-admin camera list` (matrix CCO16, ADR
//! 2026-12-26 "Colour Cameras Only Until Infrared Is Proven"): the report shows what the daemon
//! does, and why an infrared camera is not used.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses assertions and unwrap"
)]

use soos_admin_cli::camera::{resolve_list_settings, CameraListReport};
use soos_camera_v4l::diagnostics::{
    collect_camera_diagnostics, ProbeFailure, V4lDeviceProbe, V4lNodeDetails, V4L2_CAP_DEVICE_CAPS,
    V4L2_CAP_STREAMING, V4L2_CAP_VIDEO_CAPTURE,
};
use soos_camera_v4l::SensorPreference;
use std::path::Path;

const DEV: &str = "/dev/soos-hermetic";

/// `video0` is a colour camera, every other node an infrared one.
struct Probe;

impl V4lDeviceProbe for Probe {
    fn details(&self, path: &Path) -> Result<V4lNodeDetails, ProbeFailure> {
        let colour = path.ends_with("video0");
        Ok(V4lNodeDetails {
            driver: "uvcvideo".to_string(),
            card_name: if colour { "Webcam" } else { "Webcam: IR" }.to_string(),
            bus_info: "usb-0000:00:14.0-8".to_string(),
            device_caps: V4L2_CAP_VIDEO_CAPTURE | V4L2_CAP_STREAMING | V4L2_CAP_DEVICE_CAPS,
            fourccs: vec![if colour { *b"YUYV" } else { *b"GREY" }],
            frame_sizes: vec![(640, 480)],
        })
    }
}

fn report(nodes: &[&str], explicit: Option<&Path>) -> CameraListReport {
    let sysfs = tempfile::tempdir().unwrap();
    for name in nodes {
        std::fs::create_dir(sysfs.path().join(name)).unwrap();
    }
    CameraListReport::from_diagnostics(&collect_camera_diagnostics(
        sysfs.path(),
        Path::new(DEV),
        &[],
        &Probe,
        SensorPreference::RgbOnly,
        explicit,
    ))
}

const REFUSED: &str = "infrared cameras are not used for face unlock";

/// CCO16: with a colour camera nothing is reported as refused.
#[test]
fn test_cco16_colour_camera_is_selected() {
    let list = report(&["video0", "video2"], None);
    assert_eq!(list.selected.as_deref(), Some("/dev/soos-hermetic/video0"));
    assert_eq!(list.preference, "colour_only");
    assert_eq!(list.exit_code(), 0);
    assert!(!list.format_table().contains(REFUSED));
}

/// CCO16: an infrared-only machine selects nothing, says why and exits with 1.
#[test]
fn test_cco16_infrared_only_machine_says_why() {
    let list = report(&["video2"], None);
    assert_eq!(list.selected, None);
    assert_eq!(list.reason, "no_colour_camera");
    assert_eq!(list.exit_code(), 1);
    assert!(list.format_table().contains(REFUSED));
}

/// CCO16: an explicit infrared device is refused, not reported as usable.
#[test]
fn test_cco16_explicit_infrared_device_is_refused() {
    let list = report(&["video0", "video2"], Some(&Path::new(DEV).join("video2")));
    assert_eq!(list.selected, None);
    assert_eq!(list.reason, "explicit_not_colour");
    assert_eq!(list.exit_code(), 1);
    assert!(list.format_table().contains(REFUSED));
}

/// CCO16: `prefer_ir` in the settings or on the command line is shown as ignored.
#[test]
fn test_cco16_settings_note_says_infrared_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("daemon.toml");
    std::fs::write(&config, "[pipeline]\nsensor_preference = \"prefer_ir\"\n").unwrap();
    for cli in [None, Some(SensorPreference::PreferIr)] {
        let settings = resolve_list_settings(None, cli, &config);
        assert_eq!(settings.applied_preference(), SensorPreference::RgbOnly);
        let note = settings.note();
        assert!(note.contains("infrared"), "{note}");
        assert!(note.contains("ignored"), "{note}");
    }
    std::fs::write(&config, "").unwrap();
    let settings = resolve_list_settings(None, None, &config);
    assert_eq!(settings.applied_preference(), SensorPreference::RgbOnly);
    assert!(settings.note().contains("colour_only (default)"));
    assert!(!settings.note().contains("ignored"));
}
