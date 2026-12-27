//! Protection: what happens when someone else tries.

use super::{needs, number, range, FLASHING, OFF, ROW};
use crate::catalogue::{
    Command, Control, Entry, Form, Group, Kind, Question, Section, Store, Unit, Value, Weaker, When,
};
use soos_protocol::types::MAX_LOST_MODE_CONTACT_CHARS;

pub(super) const SECTION: Section = Section {
    title: "Protection",
    sentence: "What happens when someone else tries.",
    groups: &[
        Group {
            title: "Intruder alarm",
            rows: &[
                Entry {
                    name: "alarm.armed",
                    title: "Arm the alarm",
                    sentence: "After several wrong passwords on the lock screen, this PC rings at \
                               full volume for 30 seconds. Some lock screens also flash red until \
                               you unlock this PC or turn the alarm off. It never unlocks this PC.",
                    kind: Kind::Own,
                    store: Store::Elsewhere("the state file of soos-intruder"),
                    control: Control::Switch,
                    default: OFF,
                    needs: &[
                        needs::ALARM_ON_LOCK_SCREEN,
                        needs::COMPANION,
                        needs::WRONG_PASSWORDS,
                        needs::RING,
                        needs::ALARM_LINE,
                        needs::ALARM_FACE,
                        needs::LOCK_SCREEN_WATCHED,
                    ],
                    weaker: Weaker::Off,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Arm the alarm?",
                        text: FLASHING,
                    }],
                    notes: &[
                        (
                            "not valid",
                            "The saved setting could not be read; it is treated as off",
                        ),
                        ("not saved", "Could not save the setting."),
                    ],
                    words: "siren sound thief burglar intruder flash",
                    ..ROW
                },
                Entry {
                    name: "alarm.threshold",
                    title: "Wrong passwords before it rings",
                    sentence: "It is changed on the phone, with a passkey.",
                    kind: Kind::Information,
                    store: Store::Elsewhere(
                        "the file of soos-intruder, else intruder_alarm_threshold",
                    ),
                    form: Form::Number(Unit::Count),
                    control: Control::Shown(range(1, 10, 1)),
                    default: Some(&Value::Number(3)),
                    notes: &[
                        ("phone", "Set from the phone"),
                        ("file", "From the settings file"),
                        ("default", "Default"),
                        (
                            "not valid",
                            "The value saved from the phone could not be read",
                        ),
                    ],
                    words: "alarm intruder number attempts",
                    ..ROW
                },
            ],
        },
        Group {
            title: "Loss and theft",
            rows: &[
                Entry {
                    name: "latch.lost-mode",
                    title: "Lost mode",
                    sentence: "Only the password opens this PC, until an administrator ends it.",
                    kind: Kind::AdministratorNow,
                    store: Store::Elsewhere("soos-admin lost-mode status"),
                    control: Control::Switch,
                    default: OFF,
                    buttons: &["Turn on now", "End lost mode"],
                    weaker: Weaker::Off,
                    questions: &[
                        Question {
                            when: When::TurnedOn,
                            title: "Turn on lost mode?",
                            text: "Every open session of this PC locks now, for every account. \
                                   After that only the password opens it, even after a restart, \
                                   until an administrator ends it. Your phone can still ring this \
                                   PC, lock it and find it.",
                        },
                        Question {
                            when: When::TurnedOff,
                            title: "End lost mode?",
                            text: "Your face, your phone and your key work again at once.",
                        },
                    ],
                    notes: &[
                        ("on", "Lost mode is on."),
                        ("the service is paused", "The service must run to end it."),
                    ],
                    commands: &[
                        Command {
                            turns: Some(true),
                            say: "Every open session of this PC locks at once, for every account. \
                                  Then only the password opens it.",
                            lines: &["sudo soos-admin lost-mode arm"],
                        },
                        Command {
                            turns: Some(false),
                            say: "To end it:",
                            lines: &["sudo soos-admin lost-mode clear"],
                        },
                    ],
                    words: "stolen theft lost lock everything arm",
                    ..ROW
                },
                Entry {
                    name: "lost_mode.auto_arm_after_hours",
                    title: "Turn it on by itself",
                    sentence: "When soos has not seen you sign in for this long, sleep included. \
                               A password typed in swaylock or hyprlock and an unlock from the \
                               phone do not count.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Hours),
                    control: Control::Menu(&[
                        number(0, "Never"),
                        number(24, "After 1 day"),
                        number(72, "After 3 days"),
                        number(168, "After 7 days"),
                        number(720, "After 30 days"),
                    ]),
                    default: Some(&Value::Number(0)),
                    needs: &[needs::LOST_FACE, needs::LOST_GNOME, needs::SERVICE],
                    weaker: Weaker::Later,
                    words: "lost mode automatic dead man days",
                    ..ROW
                },
                Entry {
                    name: "lost_mode.lock_screen_sign",
                    title: "Say it on the lock screen",
                    sentence: "While lost mode is on, shows \"Lost mode: password only\" and your \
                               contact. Not on GNOME and KDE yet.",
                    store: Store::Daemon,
                    form: Form::Bool,
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::SIGN_ON_LOCK_SCREEN, needs::SERVICE],
                    commands: &[
                        Command {
                            turns: Some(true),
                            say: "For hyprlock, add these lines to its settings file.",
                            lines: &[
                                "label {",
                                "    monitor =",
                                "    text = cmd[update:2000] soos-lockstatus --lost-mode",
                                "    color = rgb(e02424)",
                                "    font_size = 20",
                                "    position = 0, 60",
                                "    halign = center",
                                "    valign = bottom",
                                "}",
                            ],
                        },
                        Command {
                            turns: Some(true),
                            say: "For quickshell, copy the parts A and B of section 16.3 of \
                                  Docs/LOCKSCREEN_WIDGET.md. They show the output of this \
                                  command.",
                            lines: &["soos-lockstatus --lost-mode"],
                        },
                    ],
                    words: "lost mode message sign stolen",
                    ..ROW
                },
                Entry {
                    name: "lost_mode.lock_screen_contact",
                    title: "Your contact",
                    sentence: "For whoever finds it.",
                    store: Store::Daemon,
                    form: Form::Text,
                    control: Control::Field {
                        most: MAX_LOST_MODE_CONTACT_CHARS,
                        hint: "Phone number or e-mail",
                    },
                    default: Some(&Value::Text(String::new())),
                    needs: &[needs::SIGN],
                    words: "lost mode owner phone number mail found reward",
                    ..ROW
                },
                Entry {
                    name: "rule.network-lock",
                    title: "Protect the Wi-Fi connection",
                    sentence: "Changing or disconnecting a network asks for the administrator \
                               password, also for cable and VPN connections. Airplane mode is not \
                               covered.",
                    more: &[
                        "Changing or disconnecting the Wi-Fi of this PC asks for an administrator \
                         password, so whoever holds the PC cannot cut it off the network to \
                         silence the phone companion. Connecting to known networks keeps working.",
                        "Off: any local user can change the Wi-Fi again without a password; the \
                         optional airplane-mode lock is removed as well.",
                    ],
                    store: Store::Elsewhere("the polkit rule of soos-admin network-lock"),
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::NETWORK_MANAGER],
                    weaker: Weaker::Off,
                    questions: &[Question {
                        when: When::TurnedOff,
                        title: "Turn off Protect the Wi-Fi connection?",
                        text: "Any local user can change the Wi-Fi again without a password; the \
                               optional airplane-mode lock is removed as well.",
                    }],
                    commands: &[
                        Command {
                            turns: Some(true),
                            say: "Keeps the airplane-mode lock; leave out --rfkill to remove it.",
                            lines: &["sudo soos-admin network-lock install --rfkill"],
                        },
                        Command {
                            turns: Some(true),
                            say: "Without the airplane-mode lock:",
                            lines: &["sudo soos-admin network-lock install"],
                        },
                    ],
                    notes: &[("airplane mode", "Airplane mode is protected too.")],
                    words: "network lock wifi wireless ethernet disconnect polkit airplane rfkill",
                    ..ROW
                },
            ],
        },
        Group {
            title: "Pictures of intruders",
            rows: &[
                Entry {
                    name: "pipeline.evidence.enabled",
                    title: "Keep pictures of intruders",
                    sentence: "After a refused photo or screen, and after a wrong password if the \
                               camera was on just before. Encrypted on this PC. soos cannot show \
                               them yet.",
                    store: Store::Daemon,
                    form: Form::Bool,
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::FACE, needs::SERVICE],
                    weaker: Weaker::Off,
                    words: "evidence snapshot photo thief camera record",
                    ..ROW
                },
                Entry {
                    name: "pipeline.evidence.retention_days",
                    title: "Delete pictures after",
                    sentence: "Older pictures are erased by themselves.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Days),
                    control: Control::Stepper(range(1, 90, 1)),
                    default: Some(&Value::Number(7)),
                    needs: &[needs::INTRUDER_PICTURES],
                    weaker: Weaker::Lower,
                    words: "evidence intruder retention days keep",
                    ..ROW
                },
                Entry {
                    name: "pipeline.evidence.daily_cap_per_uid",
                    title: "Pictures per day at most",
                    sentence: "For each account.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Count),
                    control: Control::Stepper(range(1, 50, 1)),
                    default: Some(&Value::Number(10)),
                    needs: &[needs::INTRUDER_PICTURES],
                    weaker: Weaker::Lower,
                    words: "evidence intruder limit",
                    ..ROW
                },
            ],
        },
        Group {
            title: "Repeated attempts",
            rows: &[
                Entry {
                    name: "pipeline.rate_limit.max_attempts",
                    title: "Face checks per minute",
                    sentence: "For each account.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Count),
                    control: Control::Stepper(range(6, 120, 2)),
                    default: Some(&Value::Number(40)),
                    weaker: Weaker::Higher,
                    words: "rate limit attempts tries brute force",
                    ..ROW
                },
                Entry {
                    name: "pipeline.face_backoff.free_vetoes",
                    title: "Refused photos before a pause",
                    sentence: "A photo or a screen shown to the camera.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Count),
                    control: Control::Stepper(range(0, 10, 1)),
                    default: Some(&Value::Number(3)),
                    weaker: Weaker::Higher,
                    words: "backoff spoof attempts",
                    ..ROW
                },
                Entry {
                    name: "pipeline.face_backoff.base_cooldown_secs",
                    title: "First pause",
                    sentence: "Then longer each time, up to 15 minutes.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Seconds),
                    control: Control::Stepper(range(10, 900, 10)),
                    default: Some(&Value::Number(30)),
                    weaker: Weaker::Lower,
                    words: "backoff cooldown wait seconds",
                    ..ROW
                },
                Entry {
                    name: "pipeline.face_backoff.password_required_vetoes",
                    title: "Refused photos before the password",
                    sentence: "All refused photos count. Then your face is refused until your \
                               password is accepted at a login or sudo prompt; a password typed \
                               in swaylock or hyprlock does not count.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Count),
                    control: Control::Stepper(range(1, 20, 1)),
                    default: Some(&Value::Number(7)),
                    weaker: Weaker::Higher,
                    words: "backoff lockout spoof attempts",
                    ..ROW
                },
            ],
        },
    ],
};
