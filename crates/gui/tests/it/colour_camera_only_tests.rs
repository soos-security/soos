//! Contract tests of the colour-only rule in the soos app (matrix CCO16, ADR 2026-12-26 "Colour
//! Cameras Only Until Infrared Is Proven"): a PC without a usable colour camera is told so.

use soos_camera_v4l::{CameraErrorKind, CameraStatus};
use soos_gui::camera_status::camera_status_banner;

fn detail(kind: CameraErrorKind) -> (String, String) {
    let banner = camera_status_banner(&CameraStatus::Error { kind, failures: 1 });
    (banner.title, banner.detail)
}

/// CCO16: a refused camera has its own title, and every state an infrared-only PC can show
/// explains that infrared cameras are not used and that the password still works.
#[test]
fn test_cco16_infrared_only_pc_gets_a_clear_message() {
    let (title, text) = detail(CameraErrorKind::NotColour);
    assert_eq!(title, "Not a colour camera");
    assert!(text.contains("password"), "{text}");
    for kind in [
        CameraErrorKind::NotColour,
        CameraErrorKind::DeviceNotFound,
        CameraErrorKind::SourceUnavailable,
    ] {
        let (_, text) = detail(kind);
        assert!(
            text.contains("nfrared cameras are not used for face unlock"),
            "{kind:?}: {text}"
        );
    }
}
