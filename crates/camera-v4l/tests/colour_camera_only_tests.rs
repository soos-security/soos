//! Contract tests of the colour-only rule in the shared resolver and settings (matrix CCO1–CCO5,
//! ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven",
//! `AI/architect_spec_colour_camera_only.md`): only a node classified `Rgb` is ever selected, no
//! setting of an installed build brings infrared back, and the reason is always named.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite uses assertions and unwrap"
)]

use soos_camera_v4l::daemon_config::parse_daemon_camera_config;
use soos_camera_v4l::{
    applied_sensor_preference, camera_refusal, explain_camera_resolution,
    ignored_infrared_settings, resolve_camera_device, resolve_camera_device_matching, CameraConfig,
    CameraDeviceInfo, CameraEnumerator, CameraRefusal, CameraResolutionSource, PixelFormat,
    SelectionReason, SensorPreference, SensorType, AUTO_CAMERA_DEVICE,
};
use std::path::{Path, PathBuf};

struct Fake(Vec<CameraDeviceInfo>);

impl CameraEnumerator for Fake {
    fn capture_devices(&self) -> Vec<CameraDeviceInfo> {
        self.0.clone()
    }

    fn by_id_aliases(&self) -> Vec<(PathBuf, PathBuf)> {
        Vec::new()
    }
}

fn node(path: &str, card: &str, formats: &[PixelFormat]) -> CameraDeviceInfo {
    CameraDeviceInfo {
        path: PathBuf::from(path),
        card_name: card.to_string(),
        supported_formats: formats.to_vec(),
    }
}

fn colour(path: &str) -> CameraDeviceInfo {
    node(
        path,
        "Integrated Camera: Integrated C",
        &[PixelFormat::Yuyv],
    )
}

fn infrared(path: &str) -> CameraDeviceInfo {
    node(
        path,
        "Integrated Camera: Integrated I",
        &[PixelFormat::Grey],
    )
}

fn unknown(path: &str) -> CameraDeviceInfo {
    node(path, "Mystery", &[])
}

const EVERY_SETTING: [Option<SensorPreference>; 5] = [
    None,
    Some(SensorPreference::PreferIr),
    Some(SensorPreference::PreferRgb),
    Some(SensorPreference::Any),
    Some(SensorPreference::RgbOnly),
];

/// CCO1: the colour camera is chosen whatever the order of the nodes; infrared and unknown nodes
/// are never a fallback, and the reason says that cameras exist but none is a colour one.
#[test]
fn test_cco1_only_a_colour_camera_is_selected() {
    for devices in [
        vec![infrared("/dev/video2"), colour("/dev/video0")],
        vec![unknown("/dev/video4"), colour("/dev/video0")],
        vec![colour("/dev/video0")],
    ] {
        let report = explain_camera_resolution(None, SensorPreference::RgbOnly, &Fake(devices));
        assert_eq!(report.resolution.path, PathBuf::from("/dev/video0"));
        assert_eq!(report.resolution.sensor_type, Some(SensorType::Rgb));
        assert_eq!(report.reason, SelectionReason::PreferredSensorMatched);
    }
    for devices in [
        vec![infrared("/dev/video2")],
        vec![unknown("/dev/video4")],
        vec![unknown("/dev/video4"), infrared("/dev/video2")],
    ] {
        let report = explain_camera_resolution(None, SensorPreference::RgbOnly, &Fake(devices));
        assert_eq!(report.resolution.path, PathBuf::from(AUTO_CAMERA_DEVICE));
        assert_eq!(report.resolution.source, CameraResolutionSource::Fallback);
        assert_eq!(report.selected, None);
        assert_eq!(report.reason, SelectionReason::NoColourCamera);
        assert_eq!(report.reason.as_str(), "no_colour_camera");
    }
    let none = explain_camera_resolution(None, SensorPreference::RgbOnly, &Fake(Vec::new()));
    assert_eq!(none.reason, SelectionReason::NoCaptureNode);
}

/// Both halves of a colour and infrared module, with the names the driver gives them.
struct Module {
    nodes: Vec<CameraDeviceInfo>,
    links: Vec<(PathBuf, PathBuf)>,
}

impl CameraEnumerator for Module {
    fn capture_devices(&self) -> Vec<CameraDeviceInfo> {
        self.nodes.clone()
    }

    fn by_id_aliases(&self) -> Vec<(PathBuf, PathBuf)> {
        self.links.clone()
    }
}

/// CCO8: on a module that names both nodes "HD IR Camera" the colour half is used, whether udev
/// created two links, one or none, and the infrared half never is.
#[test]
fn test_cco8_colour_half_of_an_ir_named_module_is_used() {
    let card = "HD IR Camera: HD IR Camera";
    let colour = node(
        "/dev/video0",
        card,
        &[PixelFormat::Mjpeg, PixelFormat::Yuyv],
    );
    let infrared = node("/dev/video2", card, &[PixelFormat::Grey]);
    let link = |index: u32, target: &str| {
        (
            PathBuf::from(format!(
                "/dev/v4l/by-id/usb-Acme_HD_IR_Camera-video-index{index}"
            )),
            PathBuf::from(target),
        )
    };
    let both = vec![link(0, "/dev/video0"), link(2, "/dev/video2")];
    for links in [both.clone(), both[..1].to_vec(), both[1..].to_vec(), vec![]] {
        let module = Module {
            nodes: vec![infrared.clone(), colour.clone()],
            links,
        };
        let report = explain_camera_resolution(None, SensorPreference::RgbOnly, &module);
        assert_eq!(report.resolution.sensor_type, Some(SensorType::Rgb));
        assert_eq!(report.selected, Some(1));
        assert_eq!(report.candidates[0].sensor_type, SensorType::Infrared);
        let only = SensorPreference::RgbOnly;
        assert_eq!(
            camera_refusal(Some(Path::new("/dev/video0")), only, &module),
            None
        );
        assert!(camera_refusal(Some(Path::new("/dev/video2")), only, &module).is_some());
    }
}

/// CCO8: the colour half of a module never goes before a plain colour camera, whatever the order.
#[test]
fn test_cco8_a_plain_colour_camera_goes_first() {
    let card = "USB2.0 FHD: USB2.0 I";
    let devices = Fake(vec![
        node("/dev/video2", card, &[PixelFormat::Yuyv]),
        node("/dev/video4", card, &[PixelFormat::Grey]),
        colour("/dev/video6"),
    ]);
    let only = SensorPreference::RgbOnly;
    let expected = PathBuf::from("/dev/video6");
    assert_eq!(resolve_camera_device(None, only, &devices).path, expected);
    assert_eq!(
        resolve_camera_device_matching(only, SensorType::Rgb, &devices),
        Some(expected)
    );
}

/// CCO8: without a greyscale node of the same name, an infrared name still decides.
#[test]
fn test_cco8_an_ir_name_alone_is_still_refused() {
    let formats = [PixelFormat::Yuyv];
    let ir = || node("/dev/video0", "HD IR Camera: HD IR Camera", &formats);
    let mut twin = ir();
    twin.path = PathBuf::from("/dev/video2");
    for devices in [
        vec![ir()],
        vec![ir(), twin],
        vec![ir(), infrared("/dev/video4")],
    ] {
        let report = explain_camera_resolution(None, SensorPreference::RgbOnly, &Fake(devices));
        assert_eq!(report.reason, SelectionReason::NoColourCamera);
    }
}

/// CCO1: after a device loss the resolver never proposes a node of another type.
#[test]
fn test_cco1_re_resolution_never_adopts_infrared() {
    let laptop = Fake(vec![infrared("/dev/video2"), colour("/dev/video0")]);
    let only = SensorPreference::RgbOnly;
    assert_eq!(
        resolve_camera_device_matching(only, SensorType::Rgb, &laptop),
        Some(PathBuf::from("/dev/video0"))
    );
    for pinned in [SensorType::Infrared, SensorType::Unknown] {
        assert_eq!(resolve_camera_device_matching(only, pinned, &laptop), None);
    }
}

/// CCO2: colour only is the default everywhere a default exists.
#[test]
fn test_cco2_colour_only_is_the_default() {
    assert_eq!(SensorPreference::default(), SensorPreference::RgbOnly);
    assert_eq!(
        CameraConfig::default().sensor_preference,
        SensorPreference::RgbOnly
    );
    let laptop = Fake(vec![infrared("/dev/video2"), colour("/dev/video0")]);
    assert_eq!(
        resolve_camera_device(None, SensorPreference::default(), &laptop).path,
        PathBuf::from("/dev/video0")
    );
}

/// CCO3: in an installed build (no `infrared-lab`) every preference is `RgbOnly`.
#[test]
fn test_cco3_an_installed_build_has_no_infrared_preference() {
    for preference in EVERY_SETTING.into_iter().flatten() {
        assert_eq!(preference.enforced_in(false), SensorPreference::RgbOnly);
        assert_eq!(preference.enforced_in(true), preference);
        assert_eq!(
            preference.enforced(),
            preference.enforced_in(cfg!(feature = "infrared-lab"))
        );
    }
    assert!(!SensorPreference::RgbOnly.allows_infrared());
}

/// CCO3: `sensor_preference` alone never enables infrared, in any build; the opt-in works only
/// in a lab build and then restores the former default.
#[test]
fn test_cco3_settings_never_enable_infrared_without_the_opt_in() {
    for configured in EVERY_SETTING {
        assert_eq!(
            applied_sensor_preference(configured, false),
            SensorPreference::RgbOnly,
            "{configured:?}"
        );
    }
    let opted_in = applied_sensor_preference(None, true);
    if cfg!(feature = "infrared-lab") {
        assert_eq!(opted_in, SensorPreference::PreferIr);
    } else {
        assert_eq!(opted_in, SensorPreference::RgbOnly);
    }
}

/// CCO4: a setting that asks for infrared and is not applied is reported in one plain sentence;
/// a file that asks for nothing special is not.
#[test]
fn test_cco4_ignored_infrared_settings_are_reported() {
    for configured in [SensorPreference::PreferIr, SensorPreference::Any] {
        let text = ignored_infrared_settings(Some(configured), false)
            .unwrap_or_else(|| panic!("{configured:?} must be reported"));
        assert!(text.contains("sensor_preference"), "{text}");
        assert!(text.contains("infrared"), "{text}");
        assert!(text.contains("colour"), "{text}");
    }
    for quiet in [
        None,
        Some(SensorPreference::PreferRgb),
        Some(SensorPreference::RgbOnly),
    ] {
        assert_eq!(ignored_infrared_settings(quiet, false), None);
    }
    let opt_in = ignored_infrared_settings(None, true);
    assert_eq!(opt_in.is_none(), cfg!(feature = "infrared-lab"));
    if let Some(text) = opt_in {
        assert!(text.contains("allow_infrared"), "{text}");
    }
}

/// CCO4: the shared `daemon.toml` reader keeps what the file says and applies colour only; a
/// mistyped opt-in is `false`.
#[test]
fn test_cco4_shared_reader_applies_colour_only() {
    for body in [
        "",
        "[pipeline]\n",
        "[pipeline]\nsensor_preference = \"prefer_ir\"\n",
        "[pipeline]\nsensor_preference = \"ir\"\n",
        "[pipeline]\nsensor_preference = \"any\"\n",
        "[pipeline]\nsensor_preference = \"prefer_rgb\"\n",
        "[pipeline]\nallow_infrared = false\n",
        "[pipeline]\nallow_infrared = \"yes\"\n",
    ] {
        let config = parse_daemon_camera_config(body).unwrap();
        assert!(!config.allow_infrared, "{body:?}");
        assert_eq!(
            config.sensor_preference(),
            SensorPreference::RgbOnly,
            "{body:?}"
        );
    }
    let raw =
        parse_daemon_camera_config("[pipeline]\nsensor_preference = \"prefer_ir\"\n").unwrap();
    assert_eq!(
        raw.settings.sensor_preference,
        Some(SensorPreference::PreferIr)
    );
    let mistyped = parse_daemon_camera_config("[pipeline]\nallow_infrared = 1\n").unwrap();
    assert!(
        mistyped
            .warnings()
            .iter()
            .any(|w| w.contains("allow_infrared")),
        "{:?}",
        mistyped.warnings()
    );
    let opted_in = parse_daemon_camera_config("[pipeline]\nallow_infrared = true\n").unwrap();
    assert!(opted_in.allow_infrared);
    assert_eq!(
        opted_in.sensor_preference().allows_infrared(),
        cfg!(feature = "infrared-lab")
    );
}

/// CCO5: one function says why no camera can be used, for the auto choice and for an explicit
/// device; it stays silent when a colour camera is used, when no camera is present, and for an
/// explicit device the enumeration does not know (the supervisor decides then).
#[test]
fn test_cco5_refusal_is_named_for_auto_and_explicit_devices() {
    let only = SensorPreference::RgbOnly;
    let laptop = Fake(vec![infrared("/dev/video2"), colour("/dev/video0")]);
    let ir_only = Fake(vec![infrared("/dev/video2")]);
    let ir_path = Path::new("/dev/video2");

    assert_eq!(camera_refusal(None, only, &laptop), None);
    assert_eq!(camera_refusal(None, only, &Fake(Vec::new())), None);
    assert_eq!(
        camera_refusal(Some(Path::new("/dev/video0")), only, &laptop),
        None
    );
    assert_eq!(
        camera_refusal(Some(Path::new("/dev/video9")), only, &laptop),
        None
    );

    let auto = camera_refusal(None, only, &ir_only).unwrap();
    assert_eq!(auto, CameraRefusal::NoColourCamera);
    let sentinel = camera_refusal(Some(Path::new("auto")), only, &ir_only).unwrap();
    assert_eq!(sentinel, CameraRefusal::NoColourCamera);
    let explicit = camera_refusal(Some(ir_path), only, &laptop).unwrap();
    assert_eq!(
        explicit,
        CameraRefusal::ExplicitNotColour {
            found: SensorType::Infrared
        }
    );
    for refusal in [auto, explicit] {
        let text = refusal.to_string();
        assert!(
            text.contains("infrared cameras are not used for face unlock"),
            "{text}"
        );
        assert!(text.contains("password"), "{text}");
    }
    // An explicit device is refused, never replaced by the colour one.
    assert_eq!(
        resolve_camera_device(Some(ir_path), only, &laptop).path,
        ir_path
    );
}

/// CCO5: a by-id link given as the explicit device is recognised as the node it points to.
#[test]
fn test_cco5_explicit_link_is_matched_to_its_node() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("video2");
    std::fs::write(&target, b"").unwrap();
    let link = dir.path().join("usb-cam-video-index0");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let laptop = Fake(vec![infrared(target.to_str().unwrap())]);
    assert_eq!(
        camera_refusal(Some(&link), SensorPreference::RgbOnly, &laptop),
        Some(CameraRefusal::ExplicitNotColour {
            found: SensorType::Infrared
        })
    );
}
