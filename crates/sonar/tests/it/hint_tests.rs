//! SON15: the restrict-only mapping. No verdict produces anything but a camera decision.

use soos_sonar::{hint_for, SonarHint, UnknownCause, Verdict};

/// SON15: every verdict maps to exactly the camera decision of the ADR; `Unknown` of any cause
/// is the camera-only mode of today.
#[test]
fn test_son15_verdicts_map_only_to_camera_decisions() {
    assert_eq!(hint_for(Verdict::Present), SonarHint::CameraMayStayOff);
    assert_eq!(
        hint_for(Verdict::Absent),
        SonarHint::ConfirmAbsenceWithCamera
    );
    assert_eq!(
        hint_for(Verdict::Leaving),
        SonarHint::ConfirmAbsenceWithCamera
    );
    assert_eq!(
        hint_for(Verdict::Approaching),
        SonarHint::WakeCameraForArrival
    );
    for cause in [
        UnknownCause::Settling,
        UnknownCause::WrongLength,
        UnknownCause::NonFinite,
        UnknownCause::Clipped,
        UnknownCause::Silent,
        UnknownCause::OutputChanged,
    ] {
        assert_eq!(hint_for(Verdict::Unknown(cause)), SonarHint::CameraOnly);
    }
}
