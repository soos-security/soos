//! Contract tests of the camera identity pin (security review 2026-11-10 batch 14, GitHub #491;
//! CAMV-01 #502, G301-01 #537; matrix CRR1, CRR6, CRR7).
//!
//! - `resolve_camera_device_matching` restricts the auto resolution to the pinned sensor type
//!   and never falls back to another type, the `Unknown` class or the first node.
//! - The image-control snapshot keeps only pinned ids, once each, in pinned order, and
//!   `changed_controls` reports the baseline values of controls present on both sides whose
//!   value differs.
//! - `CameraManager::identity_changes` defaults to 0 (managers that cannot tell).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses assertions and unwrap"
)]

use soos_camera_v4l::image_controls::{
    changed_controls, control_name, ImageControlSnapshot, ImageControlValue, PINNED_IMAGE_CONTROLS,
    V4L2_CID_BRIGHTNESS, V4L2_CID_EXPOSURE_ABSOLUTE, V4L2_CID_EXPOSURE_AUTO, V4L2_CID_GAIN,
};
use soos_camera_v4l::{
    resolve_camera_device_matching, CameraConfigBuilder, CameraDeviceInfo, CameraEnumerator,
    CameraManager, MockCameraManager, PixelFormat, SensorPreference, SensorType,
};
use std::path::PathBuf;

struct FakeEnumerator {
    devices: Vec<CameraDeviceInfo>,
    aliases: Vec<(PathBuf, PathBuf)>,
}

impl CameraEnumerator for FakeEnumerator {
    fn capture_devices(&self) -> Vec<CameraDeviceInfo> {
        self.devices.clone()
    }

    fn by_id_aliases(&self) -> Vec<(PathBuf, PathBuf)> {
        self.aliases.clone()
    }
}

fn device(path: &str, card: &str, formats: Vec<PixelFormat>) -> CameraDeviceInfo {
    CameraDeviceInfo {
        path: PathBuf::from(path),
        card_name: card.to_string(),
        supported_formats: formats,
    }
}

fn rgb(path: &str) -> CameraDeviceInfo {
    device(
        path,
        "Integrated Camera: Integrated C",
        vec![PixelFormat::Yuyv],
    )
}

fn ir(path: &str) -> CameraDeviceInfo {
    device(
        path,
        "Integrated Camera: Integrated I",
        vec![PixelFormat::Grey],
    )
}

fn unknown(path: &str) -> CameraDeviceInfo {
    device(path, "Mystery", Vec::new())
}

fn enumerator(devices: Vec<CameraDeviceInfo>) -> FakeEnumerator {
    FakeEnumerator {
        devices,
        aliases: Vec::new(),
    }
}

/// CRR1: the IR node is gone and only an RGB node remains: no Infrared match, no fallback.
#[test]
fn test_crr1_pinned_infrared_never_falls_back_to_rgb_or_unknown() {
    let only_rgb = enumerator(vec![rgb("/dev/video0")]);
    assert_eq!(
        resolve_camera_device_matching(SensorPreference::PreferIr, SensorType::Infrared, &only_rgb),
        None
    );
    let rgb_and_unknown = enumerator(vec![unknown("/dev/video4"), rgb("/dev/video0")]);
    assert_eq!(
        resolve_camera_device_matching(
            SensorPreference::PreferIr,
            SensorType::Infrared,
            &rgb_and_unknown
        ),
        None
    );
    assert_eq!(
        resolve_camera_device_matching(
            SensorPreference::Any,
            SensorType::Infrared,
            &enumerator(Vec::new())
        ),
        None
    );
}

/// CRR1: a node of the pinned type is returned, by its by-id alias when one exists.
#[test]
fn test_crr1_pinned_type_is_resolved_through_its_alias() {
    let laptop = FakeEnumerator {
        devices: vec![rgb("/dev/video0"), ir("/dev/video2")],
        aliases: vec![
            (
                PathBuf::from("/dev/v4l/by-id/usb-Cam_RGB-video-index0"),
                PathBuf::from("/dev/video0"),
            ),
            (
                PathBuf::from("/dev/v4l/by-id/usb-Cam_IR-video-index0"),
                PathBuf::from("/dev/video2"),
            ),
        ],
    };
    assert_eq!(
        resolve_camera_device_matching(SensorPreference::PreferIr, SensorType::Infrared, &laptop),
        Some(PathBuf::from("/dev/v4l/by-id/usb-Cam_IR-video-index0"))
    );
    // A pin of Rgb (an RGB-only machine under PreferIr) never moves to an IR-named node.
    assert_eq!(
        resolve_camera_device_matching(SensorPreference::PreferIr, SensorType::Rgb, &laptop),
        Some(PathBuf::from("/dev/v4l/by-id/usb-Cam_RGB-video-index0"))
    );
    let only_ir = enumerator(vec![ir("/dev/video2")]);
    assert_eq!(
        resolve_camera_device_matching(SensorPreference::PreferIr, SensorType::Rgb, &only_ir),
        None
    );
    // Without an alias the node itself is returned.
    assert_eq!(
        resolve_camera_device_matching(SensorPreference::PreferIr, SensorType::Infrared, &only_ir),
        Some(PathBuf::from("/dev/video2"))
    );
}

/// CRR6: the snapshot keeps pinned ids only, once each, in pinned order.
#[test]
fn test_crr6_snapshot_keeps_pinned_ids_once_in_order() {
    let snapshot = ImageControlSnapshot::from_values([
        ImageControlValue {
            id: V4L2_CID_GAIN,
            value: 4,
        },
        ImageControlValue {
            id: 0x0012_3456,
            value: 9,
        },
        ImageControlValue {
            id: V4L2_CID_EXPOSURE_AUTO,
            value: 3,
        },
        ImageControlValue {
            id: V4L2_CID_GAIN,
            value: 99,
        },
    ]);
    assert_eq!(
        snapshot.values(),
        &[
            ImageControlValue {
                id: V4L2_CID_EXPOSURE_AUTO,
                value: 3
            },
            ImageControlValue {
                id: V4L2_CID_GAIN,
                value: 4
            },
        ]
    );
    assert!(ImageControlSnapshot::default().is_empty());
    assert_eq!(PINNED_IMAGE_CONTROLS.len(), 9);
    assert_eq!(
        PINNED_IMAGE_CONTROLS[0], V4L2_CID_EXPOSURE_AUTO,
        "auto modes are restored first"
    );
    for id in PINNED_IMAGE_CONTROLS {
        assert_ne!(control_name(id), "unknown");
    }
    assert_eq!(control_name(0x0012_3456), "unknown");
}

/// CRR6: only ids present on both sides with another value are reported, with the baseline
/// value, in pinned order.
#[test]
fn test_crr6_changed_controls_reports_baseline_values_of_common_ids() {
    let v = |id, value| ImageControlValue { id, value };
    let baseline = ImageControlSnapshot::from_values([
        v(V4L2_CID_EXPOSURE_AUTO, 3),
        v(V4L2_CID_GAIN, 10),
        v(V4L2_CID_BRIGHTNESS, 0),
    ]);
    let same = baseline.clone();
    assert!(changed_controls(&baseline, &same).is_empty());

    let tampered = ImageControlSnapshot::from_values([
        v(V4L2_CID_EXPOSURE_AUTO, 1),
        v(V4L2_CID_EXPOSURE_ABSOLUTE, 3),
        v(V4L2_CID_GAIN, 0),
    ]);
    assert_eq!(
        changed_controls(&baseline, &tampered),
        vec![v(V4L2_CID_EXPOSURE_AUTO, 3), v(V4L2_CID_GAIN, 10)],
        "brightness is unreadable now (absent): not counted; exposure_absolute is new: not counted"
    );
}

/// CRR7: managers that cannot tell report no identity change.
#[test]
fn test_crr7_identity_changes_defaults_to_zero() {
    let mock = MockCameraManager::new(
        CameraConfigBuilder::new()
            .device_path("/dev/null")
            .resolution(4, 2)
            .build(),
    );
    assert_eq!(mock.identity_changes(), 0);
    mock.stop();
}
