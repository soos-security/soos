//! The only actions a sonar verdict may ask for (ADR 2026-12-19 "Experimental Ultrasonic Sonar
//! Presence Sensing", item (3), the restrict-only invariant).
//!
//! The sonar senses *something*, never *someone*. Its verdicts may only decide when the camera
//! wakes: they never unlock, never lock on their own, and never replace face verification. Every
//! unlock still comes from the unchanged face consensus; every lock from the camera-confirmed
//! absence lock of GitHub #811. There is deliberately no hint that grants anything.

use crate::estimator::Verdict;

/// What the presence worker may do with a verdict. No variant unlocks or locks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonarHint {
    /// Something holds still in front of the screen: the camera may stay off until the next
    /// periodic confirmation (the daemon bounds the time without a camera check).
    CameraMayStayOff,
    /// The echo left or is leaving: wake the camera to confirm the absence. The session locks
    /// only if the camera also sees no owner (#811); the sonar never locks by itself.
    ConfirmAbsenceWithCamera,
    /// Something approaches: wake the camera so the normal face path can run. The face
    /// consensus, not the sonar, decides any unlock.
    WakeCameraForArrival,
    /// No reliable verdict: behave exactly as without the sonar (camera-only mode).
    CameraOnly,
}

/// Maps a verdict to the only hint it may produce.
#[must_use]
pub const fn hint_for(verdict: Verdict) -> SonarHint {
    match verdict {
        Verdict::Present => SonarHint::CameraMayStayOff,
        Verdict::Absent | Verdict::Leaving => SonarHint::ConfirmAbsenceWithCamera,
        Verdict::Approaching => SonarHint::WakeCameraForArrival,
        Verdict::Unknown(_) => SonarHint::CameraOnly,
    }
}
