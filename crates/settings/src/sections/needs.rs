//! What rows need, with the words said while it is missing.

use crate::catalogue::{Blocks, Command, Condition, Fact, Need};

/// A row that stays off until `on` is so.
const fn row(on: Condition, missing: &'static str, paused: &'static str) -> Need {
    Need {
        on,
        missing,
        paused,
        blocks: Blocks::Row,
        command: None,
    }
}

/// A row that can be turned on before `on` is so, and works only then.
const fn later(on: Condition, words: &'static str) -> Need {
    Need {
        on,
        missing: words,
        paused: words,
        blocks: Blocks::Nothing,
        command: None,
    }
}

const fn with(need: Need, command: &'static Command) -> Need {
    Need {
        command: Some(command),
        ..need
    }
}

pub(super) const SERVICE: Need = later(
    Condition::Fact(Fact::ServiceRuns),
    "Paused: the service is paused",
);

pub(super) const FACE: Need = row(
    Condition::On("flag.disabled"),
    "Needs Face unlock",
    "Paused: Face unlock is off",
);

pub(super) const ARRIVAL: Need = row(
    Condition::On("arrival"),
    "Needs Unlock when I arrive",
    "Paused: Unlock when I arrive is off",
);

pub(super) const NO_KEY_REQUIRED: Need = row(
    Condition::OneOf("hwkey.mode", &["off", "fallback"]),
    "Not while the key is required",
    "Paused: the key is required",
);

pub(super) const GDM_CALLS_SOOS: Need = with(
    later(Condition::Fact(Fact::GdmCallsSoos), "On, not set up"),
    &Command {
        turns: None,
        say: "Run this command in a terminal. It sets up the login file of GNOME.",
        lines: &["sudo soos-admin gdm enable"],
    },
);

const ADD_EYE_MODEL: Command = Command {
    turns: None,
    say: "Run this command in the folder of soos. It adds the eye model.",
    lines: &["./scripts/setup.sh --eye-model on"],
};

pub(super) const EYE_MODEL: Need = with(
    row(
        Condition::Fact(Fact::EyeModel),
        "Needs the eye model",
        "Paused: the eye model is missing",
    ),
    &ADD_EYE_MODEL,
);

/// Without the eye model, "I must blink twice" keeps every arrival from unlocking.
pub(super) const BLINK_IS_READ: Need = with(
    later(
        Condition::OffOr("presence.presence_intent", Fact::EyeModel),
        "Paused: the eye model is missing",
    ),
    &ADD_EYE_MODEL,
);

pub(super) const ATTENTION: Need = row(
    Condition::On("presence.attention"),
    "Needs I must look at the screen",
    "Paused: I must look at the screen is off",
);

pub(super) const ABSENCE_LOCK: Need = row(
    Condition::On("presence.absence_lock"),
    "Needs Lock when I leave the camera",
    "Paused: Lock when I leave the camera is off",
);

pub(super) const SONAR: Need = row(
    Condition::On("presence.sonar_enabled"),
    "Needs Ultrasonic sensing",
    "Paused: Ultrasonic sensing is off",
);

pub(super) const SONAR_READY: Need = with(
    later(Condition::Fact(Fact::SonarReady), "Paused: not calibrated"),
    &Command {
        turns: None,
        say: "Run these commands as yourself, away from the desk.",
        lines: &[
            "soos-sonar-helper --calibrate",
            "systemctl --user enable --now soos-sonar-helper.service",
        ],
    },
);

pub(super) const PAIR: Command = Command {
    turns: None,
    say: "On the phone, hold the soos icon, open Proximity token and tap Use this phone as a \
          proximity token. Then run these commands and compare the code on both screens.",
    lines: &[
        "sudo soos-admin proximity pair",
        "sudo systemctl restart soos-daemon",
    ],
};

pub(super) const PHONE_PAIRED: Need = with(
    row(
        Condition::Fact(Fact::PhonePaired),
        "Needs a paired phone",
        "Paused: no phone is paired",
    ),
    &PAIR,
);

pub(super) const GATE_PHONE_PAIRED: Need = with(
    row(
        Condition::Fact(Fact::PhonePaired),
        "Needs a paired phone",
        "Ignored now: no phone is paired. Your face unlocks without the phone.",
    ),
    &PAIR,
);

pub(super) const BLUETOOTH: Need = later(
    Condition::Fact(Fact::BluetoothWorks),
    "Paused: Bluetooth is off",
);

pub(super) const GATE_BLUETOOTH: Need = later(
    Condition::Fact(Fact::BluetoothWorks),
    "Ignored now: Bluetooth is off. Your face unlocks without the phone.",
);

pub(super) const WALK_AWAY_LOCK: Need = row(
    Condition::On("proximity.walk_away_lock"),
    "Needs Lock when my phone leaves",
    "Paused: Lock when my phone leaves is off",
);

pub(super) const KEY_ARMED: Need = later(Condition::Fact(Fact::KeyArmed), "On, not active");

pub(super) const COMPANION_INSTALLED: Need = with(
    row(
        Condition::Fact(Fact::CompanionInstalled),
        "Not installed",
        "Not installed",
    ),
    &Command {
        turns: None,
        say: "The phone companion is not installed for this user (scripts/install_remote.sh, \
              Docs/REMOTE_COMPANION.md).",
        lines: &["./scripts/install_remote.sh"],
    },
);

pub(super) const COMPANION_ALLOWED: Need = with(
    row(
        Condition::Fact(Fact::CompanionAllowed),
        "The unit is masked, so it cannot start.",
        "The unit is masked, so it cannot start.",
    ),
    &Command {
        turns: None,
        say: "Run this command as yourself. It allows the phone companion again and starts it.",
        lines: &["systemctl --user unmask soos-remote.service && \
             systemctl --user enable --now soos-remote.service"],
    },
);

pub(super) const COMPANION: Need = row(
    Condition::On("unit.soos-remote"),
    "Needs the phone companion",
    "Paused: the phone companion is off",
);

/// `rp_id`, the address of the phone page, which the setup writes.
pub(super) const PHONE_PAGE: Need = row(
    Condition::On("remote.rp_id"),
    "Run the soos setup again to set up the phone page.",
    "Run the soos setup again to set up the phone page.",
);

pub(super) const FROM_ANYWHERE: Need = row(
    Condition::On("remote.allow_funnel"),
    "Needs Reach this PC from anywhere",
    "Paused: Reach this PC from anywhere is off",
);

pub(super) const LOCK_FROM_PHONE: Need = row(
    Condition::On("remote.allow_lock"),
    "Needs Lock from my phone",
    "Paused: Lock from my phone is off",
);

pub(super) const JOURNAL: Need = later(
    Condition::Fact(Fact::JournalReadable),
    "This account cannot read the system journal. Add it to the group systemd-journal, then sign \
     out and back in.",
);

pub(super) const LOCK_SCREEN_WATCHED: Need = with(
    later(
        Condition::Fact(Fact::LockScreenWatched),
        "Your lock screen is not watched",
    ),
    &Command {
        turns: None,
        say: "Add this line to ~/.config/soos/remote.toml, with the full path of your lock \
              screen.",
        lines: &["lock_screen_programs = [\"<path of your lock screen>\"]"],
    },
);

pub(super) const WRONG_PASSWORDS: Need = row(
    Condition::On("remote.password_alerts"),
    "Needs Show wrong passwords",
    "Paused: Show wrong passwords is off",
);

pub(super) const PUSH_SENDER: Need = later(
    Condition::Fact(Fact::PushSender),
    "Paused: the service soos-push-sender does not run",
);

pub(super) const NOTIFY: Need = row(
    Condition::On("remote.push_notifications"),
    "Needs Notify my phone",
    "Paused: Notify my phone is off",
);

/// The administrator part of the camera view from the phone.
pub(super) const ALLOW_CAMERA_VIEW: Command = Command {
    turns: Some(true),
    say: "As root, set `enabled = true`, `remote_view = true` and your uid in `allowed_uids` \
          under [preview] in /etc/soos/daemon.toml, then run:",
    lines: &["sudo systemctl restart soos-daemon.service"],
};

pub(super) const ACCOUNT_VIEW: Need = with(
    later(
        Condition::On("preview.allowed_uids"),
        "Paused: Camera view for this account is off",
    ),
    &ALLOW_CAMERA_VIEW,
);

pub(super) const PHONE_VIEW: Need = with(
    later(
        Condition::On("preview.remote_view"),
        "Paused: the service does not allow the view from the phone",
    ),
    &ALLOW_CAMERA_VIEW,
);

pub(super) const CAMERA_FROM_PHONE: Need = row(
    Condition::On("remote.camera_view"),
    "Needs See the camera from my phone",
    "Paused: See the camera from my phone is off",
);

pub(super) const LOCATE: Need = row(
    Condition::On("remote.locate"),
    "Needs Show where it is",
    "Paused: it needs Show where it is",
);

pub(super) const LOCATION_ALLOWED: Need = with(
    later(
        Condition::Fact(Fact::LocationAllowed),
        "Paused: the location service of your system does not allow soos",
    ),
    &super::alerts::ALLOW_LOCATION,
);

pub(super) const RING: Need = row(
    Condition::On("remote.ring"),
    "Needs Make it ring",
    "Paused: Make it ring is off",
);

pub(super) const ALARM_LINE: Need = with(
    row(
        Condition::On("remote.intruder_alarm"),
        "Needs the line intruder_alarm = true",
        "Paused: the line intruder_alarm = true is missing",
    ),
    &Command {
        turns: None,
        say: "Set `intruder_alarm = true` in ~/.config/soos/remote.toml, then run:",
        lines: &["systemctl --user restart soos-remote.service"],
    },
);

pub(super) const ALARM_FACE: Need = row(
    Condition::On("flag.disabled"),
    "Needs Face unlock",
    "Armed, but soos is turned off on this PC",
);

pub(super) const ALARM_ON_LOCK_SCREEN: Need = row(
    Condition::Fact(Fact::AlarmOnLockScreen),
    "Not available on the GNOME lock screen yet.",
    "Not available on the GNOME lock screen yet.",
);

/// Without these, a mode that requires the key leaves only the password.
const KEY_MODES: Blocks = Blocks::Choices(&["key_and_face", "key_only"]);

pub(super) const KEY_REGISTERED: Need = Need {
    on: Condition::Fact(Fact::KeyRegistered),
    missing: "Needs a registered key",
    paused: "Paused: no key is registered",
    blocks: KEY_MODES,
    command: Some(&super::key::ADD_KEY),
};

pub(super) const KEY_ACCESS: Need = Need {
    on: Condition::Fact(Fact::KeyAccess),
    missing: "Needs the file 50-soos-hwkey-fido2.conf",
    paused: "Paused: the file 50-soos-hwkey-fido2.conf is missing",
    blocks: KEY_MODES,
    command: Some(&super::key::CHOOSE_MODE),
};

pub(super) const KEY_LOGIN_LINE: Need = Need {
    on: Condition::Fact(Fact::KeyLoginLine),
    missing: "Needs a line in the login files",
    paused: "Paused: no login file asks for the key",
    blocks: KEY_MODES,
    command: Some(&Command {
        turns: None,
        say: "Add this line to the login file of each place where the key must work, never for \
              swaylock.",
        lines: &["auth [success=done default=ignore] pam_soos.so key_pin timeout_ms=5000"],
    }),
};

pub(super) const KEY_FACE: Need = Need {
    blocks: KEY_MODES,
    ..FACE
};

pub(super) const KEY_AND_FACE: Need = row(
    Condition::OneOf("hwkey.mode", &["key_and_face"]),
    "Needs Key and face",
    "Paused: Key and face is not chosen",
);

pub(super) const STICK_ACCESS: Need = with(
    later(
        Condition::Fact(Fact::StickAccess),
        "Paused: the file 50-soos-hwkey-stick.conf is missing",
    ),
    &super::key::ACCEPT_STICK,
);

/// The delay of lost mode still runs while Face unlock is off, but no password stops it.
pub(super) const LOST_FACE: Need = row(
    Condition::On("flag.disabled"),
    "Needs Face unlock",
    "Face unlock is off: soos no longer sees your passwords and turns lost mode on by itself.",
);

pub(super) const LOST_GNOME: Need = later(
    Condition::On("flag.gdm.disable"),
    "On the GNOME lock screen is off: soos no longer sees the passwords typed there and can turn \
     lost mode on by itself.",
);

pub(super) const SIGN: Need = row(
    Condition::On("lost_mode.lock_screen_sign"),
    "Needs Say it on the lock screen",
    "Paused: Say it on the lock screen is off",
);

pub(super) const SIGN_ON_LOCK_SCREEN: Need = later(
    Condition::Fact(Fact::SignOnLockScreen),
    "Not on GNOME and KDE yet.",
);

pub(super) const NETWORK_MANAGER: Need = row(
    Condition::Fact(Fact::NetworkManager),
    "Needs NetworkManager",
    "Paused: NetworkManager does not run",
);

pub(super) const INTRUDER_PICTURES: Need = row(
    Condition::On("pipeline.evidence.enabled"),
    "Needs Keep pictures of intruders",
    "Paused: Keep pictures of intruders is off",
);

pub(super) const CAMERA_AUTOMATIC: Need = row(
    Condition::OneOf("pipeline.camera_device", &["auto"]),
    "Used when Camera is Automatic.",
    "Used when Camera is Automatic.",
);

pub(super) const CAMERA_MAY_SLEEP: Need = row(
    Condition::Off("presence.absence_lock"),
    "No effect while Lock when I leave the camera is on",
    "No effect while Lock when I leave the camera is on",
);

pub(super) const CARD_ON_LOCK_SCREEN: Need = later(
    Condition::Fact(Fact::CardOnLockScreen),
    "Only for GNOME and KDE",
);

pub(super) const EYES: Need = row(
    Condition::On("lock-eyes.enabled"),
    "Needs Animated eyes",
    "Paused: Animated eyes is off",
);

pub(super) const QUICKSHELL: Need = later(
    Condition::Fact(Fact::Quickshell),
    "quickshell was not found. The eyes show only on a quickshell lock screen.",
);

pub(super) const INTRUDER_ALARM: Need = row(
    Condition::On("alarm.armed"),
    "Needs the intruder alarm",
    "Paused: the intruder alarm is off",
);

pub(super) const LIGHTS: Need = row(
    Condition::On("unit.soos-lights"),
    "Needs Flash the lights of this PC",
    "Paused: Flash the lights of this PC is off",
);
