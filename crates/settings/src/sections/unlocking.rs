//! Unlocking: how this PC recognizes the person.

use super::{needs, number, range, OFF, ON, ROW};
use crate::catalogue::{
    Command, Control, Entry, Fact, Form, Group, Question, Reads, Section, Store, Unit, Value,
    Weaker, When,
};

/// The file that stops unlocking on arrival for the whole PC, and its name here.
pub const ARRIVAL_FLAG: &str = "flag.presence.disable";
pub(super) const ARRIVAL_FLAG_FILE: &str = "/etc/soos/presence.disable";

pub(super) const SECTION: Section = Section {
    title: "Unlocking",
    sentence: "How this PC recognizes you. Your password always keeps working.",
    groups: &[
        Group {
            title: "Face",
            rows: &[
                Entry {
                    name: "flag.disabled",
                    title: "Face unlock",
                    sentence: "Checks your face when you unlock the screen.",
                    more: &[
                        "When it is off, these stop too: unlocking on arrival, locking when you \
                         leave the camera, the security key, unlocking and the camera view from \
                         the phone, the ring, the intruder alarm and the pictures of intruders.",
                        "soos checks your face with the camera when you unlock the screen. It is \
                         off for sudo, su and polkit unless you turn it on with [auth] elevation \
                         = \"allow\" in /etc/soos/daemon.toml. Your password always remains \
                         accepted as a fallback, and a failed or unavailable check never blocks \
                         it. A per-service switch (/etc/soos/<service>.disable) can still turn it \
                         off for one service.",
                        "Off: soos stops checking faces everywhere; presence auto-unlock, phone \
                         unlock and the phone camera view stop too, so only passwords unlock this \
                         PC.",
                    ],
                    store: Store::Flag("/etc/soos/disabled"),
                    control: Control::Switch,
                    default: ON,
                    needs: &[needs::SERVICE],
                    questions: &[Question {
                        when: When::TurnedOffWhile("presence.absence_lock"),
                        title: "Turn off Face unlock?",
                        text: "This also stops locking this PC when you leave the camera.",
                    }],
                    words: "disable stop everything biometric recognition login sign in",
                    ..ROW
                },
                Entry {
                    name: "flag.gdm.disable",
                    title: "On the GNOME lock screen",
                    sentence: "Off: GNOME asks for the password; the other uses of your face stay \
                               as they are.",
                    more: &[
                        "After a restart the first sign-in always asks for the password, because \
                         face unlock needs an open session.",
                    ],
                    store: Store::Flag("/etc/soos/gdm.disable"),
                    control: Control::Switch,
                    default: ON,
                    only_with: Some(Fact::GdmUsed),
                    needs: &[needs::FACE, needs::GDM_CALLS_SOOS, needs::SERVICE],
                    words: "gdm login screen sign in greeter",
                    ..ROW
                },
                Entry {
                    name: "auth.elevation",
                    title: "Use my face for administrator actions",
                    sentence: "For sudo and su, for any other program that asks for your \
                               password, and on some systems for the administrator password \
                               window. Your face is then enough to change every setting of this \
                               page, and a program could use it while you simply sit here. Off \
                               is safer: only the logins and lock screens soos knows then accept \
                               your face.",
                    more: &[
                        "A lock screen that soos does not know asks for your password. An \
                         administrator can add its name to extra_face_services, under [auth] in \
                         /etc/soos/daemon.toml.",
                    ],
                    store: Store::Daemon,
                    form: Form::Words {
                        on: "allow",
                        off: "deny",
                        read: Reads::AnyCase,
                    },
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::FACE, needs::SERVICE],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Use your face for administrator actions?",
                        text: "Your face is then enough to change every setting of this page, and \
                               a program could use it while you simply sit here.",
                    }],
                    notes: &[("saving", "Confirm with your face or your password.")],
                    words: "root admin polkit pkexec terminal elevation privilege",
                    ..ROW
                },
            ],
        },
        Group {
            title: "On arrival",
            rows: &[
                Entry {
                    name: "arrival",
                    title: "Unlock when I arrive",
                    sentence: "Opens your session when you come back, without a key press. The \
                               room must be lit, and the camera must first have seen you leave. \
                               It does not ask for a second factor, such as a security key or a \
                               code. Leave it off if your lock screen relies on one.",
                    more: &[
                        "While your session is locked, soos-daemon looks for your face every few \
                         seconds and unlocks the session when it is verified, without a keypress. \
                         It unlocks only after the camera has seen the room empty in good light, \
                         and only for an account that turned it on (soos-enroll presence on; \
                         accounts enrolled before this option existed keep it, newer ones start \
                         with it off). The PC then opens whenever you are in front of it, even if \
                         you did not mean to use it. Presence does not run your lock screen's own \
                         authentication modules, a second factor included (a security key, a \
                         one-time code): none is asked for, so keep presence off if your lock \
                         screen relies on one. Presence unlock stops if an administrator arms \
                         lost mode.",
                        "Off: the session stays locked until you unlock it yourself; face unlock \
                         at a prompt keeps working.",
                    ],
                    store: Store::Elsewhere(
                        "the flag file, the settings of the service and the choice of this account",
                    ),
                    control: Control::Switch,
                    buttons: &["Show"],
                    needs: &[
                        needs::FACE,
                        needs::NO_KEY_REQUIRED,
                        needs::BLINK_IS_READ,
                        needs::SERVICE,
                    ],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOffWhile("presence.absence_lock"),
                        title: "Turn off Unlock when I arrive?",
                        text: "This also stops locking this PC when you leave the camera.",
                    }],
                    notes: &[
                        ("not read", "Not known for your account"),
                        (
                            "the flag file is there",
                            "Also remove /etc/soos/presence.disable.",
                        ),
                    ],
                    words: "presence automatic auto-unlock hands-free come back",
                    ..ROW
                },
                Entry {
                    name: "presence.attention",
                    title: "I must look at the screen",
                    sentence: "Being in front of the camera is not enough.",
                    more: &[
                        "sudo soos-enroll presence calibrate-attention measures the angles for \
                         your camera; the angles up and down stay in the file.",
                    ],
                    store: Store::Daemon,
                    form: Form::Words {
                        on: "head",
                        off: "off",
                        read: Reads::AnyCase,
                    },
                    control: Control::Switch,
                    default: OFF,
                    needs: &[
                        needs::FACE,
                        needs::ARRIVAL,
                        needs::NO_KEY_REQUIRED,
                        needs::SERVICE,
                    ],
                    weaker: Weaker::Off,
                    commands: &[Command {
                        turns: None,
                        say: "Run this command in a terminal. It measures the angles for your \
                              camera.",
                        lines: &["sudo soos-enroll presence calibrate-attention"],
                    }],
                    words: "attention gaze head presence",
                    ..ROW
                },
                Entry {
                    name: "presence.attention_dwell_ms",
                    title: "For how long",
                    sentence: "Looking away starts the count again.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::MillisecondsInSeconds),
                    control: Control::Stepper(range(300, 3000, 100)),
                    default: Some(&Value::Number(1000)),
                    needs: &[needs::FACE, needs::ARRIVAL, needs::ATTENTION],
                    weaker: Weaker::Lower,
                    words: "attention look at the screen time dwell seconds",
                    ..ROW
                },
                Entry {
                    name: "presence.attention_max_yaw_deg",
                    title: "Accepted angle to the side",
                    sentence: "Wider suits a camera placed beside the screen.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Degrees),
                    control: Control::Stepper(range(5, 45, 5)),
                    default: Some(&Value::Number(20)),
                    needs: &[needs::FACE, needs::ARRIVAL, needs::ATTENTION],
                    weaker: Weaker::Higher,
                    words: "attention look at the screen head yaw degrees",
                    ..ROW
                },
                Entry {
                    name: "presence.presence_intent",
                    title: "I must blink twice",
                    sentence: "Two deliberate blinks confirm that you want to unlock.",
                    store: Store::Daemon,
                    form: Form::Words {
                        on: "double_blink",
                        off: "none",
                        read: Reads::Exactly,
                    },
                    control: Control::Switch,
                    default: OFF,
                    needs: &[
                        needs::FACE,
                        needs::ARRIVAL,
                        needs::EYE_MODEL,
                        needs::NO_KEY_REQUIRED,
                        needs::SERVICE,
                    ],
                    weaker: Weaker::Off,
                    words: "intent eyes gesture wink presence",
                    ..ROW
                },
                Entry {
                    name: "presence.min_face_ratio",
                    title: "Distance",
                    sentence: "How far from the camera you can be recognized.",
                    more: &["sudo soos-enroll presence calibrate-distance measures your seat."],
                    store: Store::Daemon,
                    form: Form::Number(Unit::Hundredths),
                    control: Control::Segments(&[
                        number(18, "Near"),
                        number(10, "Normal"),
                        number(6, "Far"),
                        number(0, "Any"),
                    ]),
                    default: Some(&Value::Number(10)),
                    needs: &[needs::FACE, needs::ARRIVAL],
                    weaker: Weaker::Lower,
                    commands: &[Command {
                        turns: None,
                        say: "Run this command in a terminal. It measures your seat.",
                        lines: &["sudo soos-enroll presence calibrate-distance"],
                    }],
                    words: "range near far face size presence",
                    ..ROW
                },
                Entry {
                    name: "presence.scan_interval_ms",
                    title: "Look for me every",
                    sentence: "Shorter opens sooner, longer uses less power. Lock when I leave \
                               the camera uses it too.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::MillisecondsInSeconds),
                    control: Control::Stepper(range(1000, 60_000, 1000)),
                    default: Some(&Value::Number(2000)),
                    needs: &[needs::FACE, needs::ARRIVAL],
                    weaker: Weaker::Higher,
                    words: "scan interval presence battery speed seconds",
                    ..ROW
                },
            ],
        },
    ],
};
