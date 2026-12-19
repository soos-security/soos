//! Decisions of the wizard: the questions with a security weight, their recommended default and
//! explanation, the Normal/Advanced question sets (owner decision of 2026-12-02) and the
//! consistency of explicit answers.

use crate::answers::{Answers, Mode};
use crate::WizardError;

/// Recommended answer shown as the default of a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recommended {
    /// Recommended on.
    On,
    /// Recommended off.
    Off,
    /// A text the user has to give (no default).
    Ask,
}

/// One question of the wizard, in catalogue order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Phone companion on or off.
    Companion,
    /// Tailscale login of the owner.
    TailscaleLogin,
    /// Tailscale node name of this PC.
    RpId,
    /// Internet access through Tailscale Funnel.
    Funnel,
    /// Unlock from the phone with a passkey.
    RemoteUnlock,
    /// Face enrollment.
    Enroll,
    /// Presence auto-unlock.
    Presence,
    /// Presence absence lock, the maximum security mode (GitHub #811).
    AbsenceLock,
    /// Physical security key unlock mode (GitHub #817); a choice among [`KEY_UNLOCK_MODES`].
    KeyUnlock,
    /// Plain USB stick with the face (GitHub #817); asked only for `key_and_face`.
    KeyPlainStick,
    /// Experimental ultrasonic sonar of the absence lock (GitHub #819 PR 4); asked only when
    /// the absence lock is answered on.
    Sonar,
    /// Opt-in eye-state model of the double blink (GitHub #881); asked only when `daemon.toml`
    /// already sets `[presence] presence_intent = "double_blink"`.
    EyeModel,
    /// Lock-screen face-scan widget.
    LockWidget,
    /// Failed-password alerts.
    PasswordAlerts,
    /// Push notifications.
    Push,
    /// Back-online notification.
    OfflineAlerts,
    /// Live camera view.
    CameraView,
    /// Camera view over Funnel.
    CameraViewFunnel,
    /// Ring this PC from the phone.
    Ring,
}

impl Decision {
    /// Every decision, in catalogue (and Advanced question) order.
    pub const ALL: [Decision; 19] = [
        Decision::Companion,
        Decision::TailscaleLogin,
        Decision::RpId,
        Decision::Funnel,
        Decision::RemoteUnlock,
        Decision::Enroll,
        Decision::Presence,
        Decision::AbsenceLock,
        Decision::KeyUnlock,
        Decision::KeyPlainStick,
        Decision::Sonar,
        Decision::EyeModel,
        Decision::LockWidget,
        Decision::PasswordAlerts,
        Decision::Push,
        Decision::OfflineAlerts,
        Decision::CameraView,
        Decision::CameraViewFunnel,
        Decision::Ring,
    ];

    /// The answers-file key of the decision.
    pub fn key(self) -> &'static str {
        match self {
            Decision::Companion => "companion",
            Decision::TailscaleLogin => "tailscale_login",
            Decision::RpId => "rp_id",
            Decision::Funnel => "funnel",
            Decision::RemoteUnlock => "remote_unlock",
            Decision::Enroll => "enroll",
            Decision::Presence => "presence",
            Decision::AbsenceLock => "absence_lock",
            Decision::Sonar => "sonar",
            Decision::EyeModel => "eye_model",
            Decision::KeyUnlock => "key_unlock",
            Decision::KeyPlainStick => "key_plain_stick",
            Decision::LockWidget => "lock_widget",
            Decision::PasswordAlerts => "password_alerts",
            Decision::Push => "push",
            Decision::OfflineAlerts => "offline_alerts",
            Decision::CameraView => "camera_view",
            Decision::CameraViewFunnel => "camera_view_funnel",
            Decision::Ring => "ring",
        }
    }

    /// The recommended default: the default of `scripts/setup.sh` (owner decision: every
    /// companion feature on, except remote unlock and the camera view over Funnel; the absence
    /// lock, the experimental sonar, the security key unlock and the plain stick are off, their
    /// defaults in soos-daemon; the eye-state model is on, because the question is asked only
    /// when the owner already chose the double blink, which never unlocks without it).
    pub fn recommended(self) -> Recommended {
        match self {
            Decision::TailscaleLogin | Decision::RpId => Recommended::Ask,
            Decision::RemoteUnlock
            | Decision::CameraViewFunnel
            | Decision::AbsenceLock
            | Decision::Sonar
            | Decision::KeyUnlock
            | Decision::KeyPlainStick => Recommended::Off,
            Decision::Companion
            | Decision::Funnel
            | Decision::Enroll
            | Decision::Presence
            | Decision::EyeModel
            | Decision::LockWidget
            | Decision::PasswordAlerts
            | Decision::Push
            | Decision::OfflineAlerts
            | Decision::CameraView
            | Decision::Ring => Recommended::On,
        }
    }

    /// One English sentence shown under the question.
    pub fn explanation(self) -> &'static str {
        match self {
            Decision::Companion => {
                "The phone companion shows the lock state, locks this PC remotely and sends alerts."
            }
            Decision::TailscaleLogin => {
                "Your Tailscale login; only this account may reach the companion."
            }
            Decision::RpId => {
                "This PC's Tailscale node name <pc>.<tailnet>.ts.net, the domain of your passkey."
            }
            Decision::Funnel => {
                "Tailscale Funnel makes the companion reachable from the Internet, not only from your tailnet."
            }
            Decision::RemoteUnlock => {
                "Remote unlock lets your phone unlock this PC after a passkey check; it is off unless you turn it on."
            }
            Decision::Enroll => {
                "Face enrollment records your face template so face login can recognise you."
            }
            Decision::Presence => {
                "Presence auto-unlock unlocks the screen when the camera recognises you in front of it."
            }
            Decision::AbsenceLock => {
                "Maximum security locks this PC when your face has been out of the camera frame for a few seconds; the camera and its LED stay on while you are unlocked (CPU and battery), and it can lock by mistake in poor light."
            }
            Decision::Sonar => {
                "Experimental: the speaker plays near-ultrasonic tones (18-21 kHz) and the microphone hears their echo, so the camera of maximum security can stay off while someone is in front of the screen; some young people and most pets can hear these tones. It never unlocks or locks, the camera still checks you at least every minute, and no audio is stored; then, as you, calibrate with soos-sonar-helper --calibrate (away from the desk) and enable its user unit."
            }
            Decision::EyeModel => {
                "Your daemon.toml asks for the double blink, which never unlocks without its eye-state model: download Google's MediaPipe Face Landmarker v2 (Apache-2.0, about 3.8 MB) from storage.googleapis.com/mediapipe-models over HTTPS, check its pinned size and SHA-256 (any other file is refused), and attest it in the deployed models manifest; it is converted in memory and never leaves this PC."
            }
            Decision::KeyUnlock => {
                "Security key unlock: key_only unlocks with a FIDO2 key (PIN and touch) instead of the face, key_and_face needs both, fallback uses the key only when the camera is unavailable; the password always works, and setup never asks for the PIN: it prints the soos-admin key enroll command to run."
            }
            Decision::KeyPlainStick => {
                "A plain USB stick may stand for the key, together with the face only; it can always be copied (a copy is detected only after the genuine stick was used again), and once plugged it needs no touch and no PIN, so against your own processes it is no stronger than the face alone."
            }
            Decision::LockWidget => {
                "The lock-screen widget shows the face scan state on the lock screen."
            }
            Decision::PasswordAlerts => {
                "Failed-password alerts tell your phone when someone types a wrong password on this PC."
            }
            Decision::Push => {
                "Push notifications deliver the alerts to your phone even when the companion page is closed."
            }
            Decision::OfflineAlerts => {
                "The back-online notification tells your phone when this PC comes back online."
            }
            Decision::CameraView => {
                "The camera view lets your phone see a live image from this PC's camera, with an audit line."
            }
            Decision::CameraViewFunnel => {
                "The camera view over Funnel allows that view from the Internet; it is off unless you turn it on."
            }
            Decision::Ring => {
                "Ring lets your phone make this PC play a loud sound, after a passkey check."
            }
        }
    }

    /// True when only the Advanced mode asks the question (Normal keeps the recommended
    /// default, that is the current state kept by `setup.sh`).
    pub fn advanced_only(self) -> bool {
        !matches!(
            self,
            Decision::Companion
                | Decision::TailscaleLogin
                | Decision::RpId
                | Decision::Funnel
                | Decision::RemoteUnlock
                | Decision::Enroll
        )
    }
}

/// The `[hwkey] mode` names offered by the wizard, in soos-daemon's order. A mirror of
/// `soos_hwkey::KeyMode::ALL` (this crate keeps light dependencies, STW12), pinned equal by
/// `soos-invariants`; `soos-admin key-unlock` checks the name again with soos-daemon's own
/// list, and the plain-stick rule is enforced there (the wizard only refuses the plain stick
/// with another mode up front, in [`check_consistency`], so an answers file fails before any run).
pub const KEY_UNLOCK_MODES: [&str; 4] = ["off", "key_only", "key_and_face", "fallback"];

/// The mode under which the plain stick question is asked.
pub const KEY_UNLOCK_WITH_FACE: &str = "key_and_face";

/// The questions the interactive front end asks in `mode`, in catalogue order.
pub fn questions(mode: Mode) -> Vec<Decision> {
    Decision::ALL
        .into_iter()
        .filter(|d| mode == Mode::Advanced || !d.advanced_only())
        .collect()
}

/// Refuses explicit contradictions only; an absent key never conflicts.
pub fn check_consistency(a: &Answers) -> Result<(), WizardError> {
    if a.companion == Some(false) {
        let companion_keys = [
            a.tailscale_login.is_some(),
            a.rp_id.is_some(),
            a.funnel.is_some(),
            a.remote_unlock.is_some(),
            a.password_alerts.is_some(),
            a.push.is_some(),
            a.offline_alerts.is_some(),
            a.camera_view.is_some(),
            a.camera_view_funnel.is_some(),
            a.ring.is_some(),
        ];
        if companion_keys.into_iter().any(|set| set) {
            return Err(WizardError::CompanionOff);
        }
    }
    if a.key_plain_stick.is_some() && a.key_unlock.is_none() {
        return Err(WizardError::InvalidValue {
            field: "key_plain_stick",
        });
    }
    // The plain stick unlocks only with the face (`soos-admin key-unlock` refuses it with any
    // other mode): refused here before any run instead of failing the presence phase.
    if a.key_plain_stick == Some(true) && a.key_unlock.as_deref() != Some(KEY_UNLOCK_WITH_FACE) {
        return Err(WizardError::InvalidValue {
            field: "key_plain_stick",
        });
    }
    if a.absence_lock_delay_s.is_some() && a.absence_lock != Some(true) {
        return Err(WizardError::InvalidValue {
            field: "absence_lock_delay_s",
        });
    }
    let rules: [(Option<bool>, Option<bool>, &'static str, &'static str); 7] = [
        (a.absence_lock, a.presence, "absence_lock", "presence"),
        (a.eye_model, a.presence, "eye_model", "presence"),
        (a.sonar, a.absence_lock, "sonar", "absence_lock"),
        (a.push, a.password_alerts, "push", "password_alerts"),
        (a.offline_alerts, a.push, "offline_alerts", "push"),
        (
            a.camera_view_funnel,
            a.camera_view,
            "camera_view_funnel",
            "camera_view",
        ),
        (
            a.camera_view_funnel,
            a.funnel,
            "camera_view_funnel",
            "funnel",
        ),
    ];
    for (dependent, requirement, dependent_key, requirement_key) in rules {
        if dependent == Some(true) && requirement == Some(false) {
            return Err(WizardError::Conflict {
                dependent: dependent_key,
                requirement: requirement_key,
            });
        }
    }
    Ok(())
}
