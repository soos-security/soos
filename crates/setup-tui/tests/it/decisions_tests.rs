//! STW3–STW4: decision catalogue (recommended defaults, Normal/Advanced) and consistency.

use soos_setup_tui::answers::{parse_answers, Mode};
use soos_setup_tui::decisions::{check_consistency, questions, Decision, Recommended};
use soos_setup_tui::WizardError;

/// STW3: the recommended values are those of setup.sh (every companion feature on except
/// remote unlock and the camera view over Funnel; text inputs are asked).
#[test]
fn test_stw3_recommended_defaults_follow_setup_sh() {
    use Decision::*;
    let expected = [
        (Companion, Recommended::On),
        (TailscaleLogin, Recommended::Ask),
        (RpId, Recommended::Ask),
        (Funnel, Recommended::On),
        (RemoteUnlock, Recommended::Off),
        (Enroll, Recommended::On),
        (Presence, Recommended::On),
        (AbsenceLock, Recommended::Off),
        (KeyUnlock, Recommended::Off),
        (KeyPlainStick, Recommended::Off),
        (Sonar, Recommended::Off),
        (EyeModel, Recommended::On),
        (LockWidget, Recommended::On),
        (PasswordAlerts, Recommended::On),
        (Push, Recommended::On),
        (OfflineAlerts, Recommended::On),
        (CameraView, Recommended::On),
        (CameraViewFunnel, Recommended::Off),
        (Ring, Recommended::On),
    ];
    assert_eq!(Decision::ALL.len(), expected.len());
    for (i, (decision, recommended)) in expected.iter().enumerate() {
        assert_eq!(Decision::ALL[i], *decision, "catalogue order");
        assert_eq!(decision.recommended(), *recommended, "{decision:?}");
        let text = decision.explanation();
        assert!(!text.is_empty() && text.is_ascii() && text.ends_with('.'));
    }
    let keys: Vec<&str> = Decision::ALL.iter().map(|d| d.key()).collect();
    assert_eq!(
        keys,
        [
            "companion",
            "tailscale_login",
            "rp_id",
            "funnel",
            "remote_unlock",
            "enroll",
            "presence",
            "absence_lock",
            "key_unlock",
            "key_plain_stick",
            "sonar",
            "eye_model",
            "lock_widget",
            "password_alerts",
            "push",
            "offline_alerts",
            "camera_view",
            "camera_view_funnel",
            "ring"
        ]
    );
    // Every key is an answers-file key.
    for key in keys {
        let value = if key == "tailscale_login" || key == "rp_id" || key == "key_unlock" {
            "\"x\""
        } else {
            "true"
        };
        assert!(parse_answers(&format!("{key} = {value}")).is_ok(), "{key}");
    }
}

/// STW3: Normal mode asks the minimum (owner decision of 2026-12-02), Advanced asks all.
#[test]
fn test_stw3_normal_mode_asks_the_minimum_and_advanced_asks_all() {
    use Decision::*;
    assert_eq!(
        questions(Mode::Normal),
        vec![
            Companion,
            TailscaleLogin,
            RpId,
            Funnel,
            RemoteUnlock,
            Enroll
        ]
    );
    assert_eq!(questions(Mode::Advanced), Decision::ALL.to_vec());
    for d in Decision::ALL {
        assert_eq!(d.advanced_only(), !questions(Mode::Normal).contains(&d));
    }
}

/// STW4: only explicit contradictions are refused; absent keys never conflict.
#[test]
fn test_stw4_explicit_contradictions_are_refused() {
    let conflict = |text: &str| check_consistency(&parse_answers(text).unwrap()).unwrap_err();
    assert_eq!(
        conflict("push = true\npassword_alerts = false"),
        WizardError::Conflict {
            dependent: "push",
            requirement: "password_alerts"
        }
    );
    assert_eq!(
        conflict("offline_alerts = true\npush = false"),
        WizardError::Conflict {
            dependent: "offline_alerts",
            requirement: "push"
        }
    );
    assert_eq!(
        conflict("camera_view_funnel = true\ncamera_view = false"),
        WizardError::Conflict {
            dependent: "camera_view_funnel",
            requirement: "camera_view"
        }
    );
    assert_eq!(
        conflict("camera_view_funnel = true\nfunnel = false"),
        WizardError::Conflict {
            dependent: "camera_view_funnel",
            requirement: "funnel"
        }
    );
    for key in [
        "tailscale_login = \"a@b.c\"",
        "rp_id = \"pc.tail.ts.net\"",
        "funnel = false",
        "remote_unlock = false",
        "password_alerts = true",
        "push = false",
        "offline_alerts = false",
        "camera_view = false",
        "camera_view_funnel = false",
        "ring = false",
    ] {
        assert_eq!(
            conflict(&format!("companion = false\n{key}")),
            WizardError::CompanionOff,
            "{key}"
        );
    }

    for ok in [
        "",
        "push = true",
        "push = false\npassword_alerts = false\noffline_alerts = false",
        "camera_view_funnel = true",
        "camera_view_funnel = true\ncamera_view = true\nfunnel = true",
        "companion = false\nenroll = true\npresence = false\nlock_widget = false\nuser = \"bob\"",
    ] {
        assert!(
            check_consistency(&parse_answers(ok).unwrap()).is_ok(),
            "{ok:?}"
        );
    }
}
