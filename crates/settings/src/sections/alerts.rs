//! Alerts and view: what a phone can see and hear about this PC.

use super::{needs, number, phone::REMOTE, range, word, OFF, ON};
use crate::catalogue::{
    Command, Control, Entry, Form, Group, Question, Reads, Section, Unit, Value, Weaker, When,
};

/// The entry of the location service that lets the phone companion ask it.
pub(super) const ALLOW_LOCATION: Command = Command {
    turns: Some(true),
    say: "As root, add these lines to /etc/geoclue/geoclue.conf, with your own uid (id -u). Then \
          run `sudo systemctl restart geoclue`.",
    lines: &[
        "[soos-remote]",
        "allowed=true",
        "system=true",
        "users=<your uid>",
    ],
};

pub(super) const SECTION: Section = Section {
    title: "Alerts and view",
    sentence:
        "What your phone can see and hear about this PC. A change here signs the phone page out \
               and ends a camera view.",
    groups: &[
        Group {
            title: "Alerts",
            rows: &[
                Entry {
                    name: "remote.password_alerts",
                    title: "Show wrong passwords",
                    sentence: "Of the last 24 hours: when, where, whose account (yours, root or \
                               another) and how many times. Never the text that was typed.",
                    default: OFF,
                    needs: &[needs::COMPANION, needs::JOURNAL, needs::LOCK_SCREEN_WATCHED],
                    also_off: &[
                        "remote.push_notifications",
                        "remote.offline_alerts",
                        "remote.intruder_alarm",
                    ],
                    weaker: Weaker::Off,
                    words: "failed attempts alerts history log",
                    ..REMOTE
                },
                Entry {
                    name: "remote.push_notifications",
                    title: "Notify my phone",
                    sentence: "A few seconds after a wrong password, while you are signed in to \
                               this PC. Allow notifications on the phone page too.",
                    more: &[
                        "Failed password attempts on this PC are pushed to your phone as \
                         notifications. Alerts carry the time, source, account and count, never \
                         the typed text.",
                        "Off: no notification is sent; alerts remain visible on the phone page.",
                        "It needs `password_alerts = true`, `rp_id` and the soos-push-sender \
                         system service.",
                    ],
                    default: OFF,
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::WRONG_PASSWORDS,
                        needs::PUSH_SENDER,
                    ],
                    also_off: &["remote.offline_alerts"],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Notify your phone?",
                        text: "Whoever sees the screen of your phone can then read when, where \
                               and how many times a wrong password was typed on this PC. The \
                               text that was typed is never sent.",
                    }],
                    words: "push notification alert message",
                    ..REMOTE
                },
                Entry {
                    name: "remote.push_previews",
                    title: "Text of the notification",
                    sentence: "Detailed says where and how many times. Generic only says that \
                               there is a security alert.",
                    form: Form::Word(Reads::Exactly),
                    control: Control::Segments(&[
                        word("detailed", "Detailed"),
                        word("generic", "Generic"),
                    ]),
                    default: Some(&Value::Word("detailed")),
                    needs: &[needs::COMPANION, needs::PHONE_PAGE, needs::NOTIFY],
                    weaker: Weaker::Order(&[&["generic"], &["detailed"]]),
                    words: "push preview privacy",
                    ..REMOTE
                },
                Entry {
                    name: "remote.offline_alerts",
                    title: "Tell me when this PC is back online",
                    sentence: "With how long it was away.",
                    more: &[
                        "Your phone is told when this PC comes back online after being offline, \
                         with how long it was away. It uses the push alerts, so those must stay \
                         on.",
                        "Off: no offline history is recorded and no back-online notification is \
                         sent; push alerts keep working.",
                        "It needs `push_notifications = true` (soos-remote refuses offline alerts \
                         without push alerts).",
                    ],
                    default: OFF,
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::NOTIFY,
                        needs::PUSH_SENDER,
                    ],
                    words: "offline network connection notification",
                    ..REMOTE
                },
            ],
        },
        Group {
            title: "Live camera",
            rows: &[
                Entry {
                    name: "remote.camera_view",
                    title: "See the camera from my phone",
                    sentence: "Each view asks for your passkey. Nothing is recorded.",
                    more: &[
                        "You can watch the PC camera live from the phone, for a limited time and \
                         after a passkey check per view. Nothing is recorded or stored.",
                        "Off: the phone can no longer open the camera of this PC.",
                        "It needs `rp_id`, and [preview] of /etc/soos/daemon.toml must allow your \
                         uid and `remote_view` (administrator change).",
                    ],
                    default: OFF,
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::FACE,
                        needs::ACCOUNT_VIEW,
                        needs::PHONE_VIEW,
                        needs::SERVICE,
                    ],
                    also_off: &["remote.camera_view_funnel", "preview.remote_view"],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "See the camera from your phone?",
                        text: "Whoever holds your phone and can use its passkey can then see \
                               through the camera of this PC. Nothing is recorded.",
                    }],
                    commands: &[needs::ALLOW_CAMERA_VIEW],
                    words: "live view video webcam watch",
                    ..REMOTE
                },
                Entry {
                    name: "remote.camera_view_unlocked",
                    title: "Also while I am using this PC",
                    sentence: "Otherwise only when it is locked.",
                    default: OFF,
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::CAMERA_FROM_PHONE,
                    ],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "See the camera while you use this PC?",
                        text: "Whoever holds your phone and can use its passkey can then see you \
                               while you use this PC, not only while it is locked.",
                    }],
                    words: "camera live view unlocked",
                    ..REMOTE
                },
                Entry {
                    name: "remote.camera_view_funnel",
                    title: "See it over the Internet",
                    sentence: "Also when the VPN app is off on the phone.",
                    default: OFF,
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::CAMERA_FROM_PHONE,
                        needs::FROM_ANYWHERE,
                    ],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "See the camera over the Internet?",
                        text: "Whoever holds a passkey of this PC can then see through its camera \
                               from anywhere, without the VPN app.",
                    }],
                    words: "camera live view funnel remote",
                    ..REMOTE
                },
                Entry {
                    name: "remote.camera_max_view_s",
                    title: "Longest view",
                    sentence: "Then the picture stops by itself.",
                    form: Form::Number(Unit::Seconds),
                    control: Control::Stepper(range(10, 300, 10)),
                    default: Some(&Value::Number(120)),
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::CAMERA_FROM_PHONE,
                    ],
                    weaker: Weaker::Higher,
                    words: "camera live time limit seconds",
                    ..REMOTE
                },
                Entry {
                    name: "remote.camera_fps",
                    title: "Pictures per second",
                    sentence: "Fewer uses less data.",
                    form: Form::Number(Unit::Count),
                    control: Control::Stepper(range(1, 10, 1)),
                    default: Some(&Value::Number(5)),
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::CAMERA_FROM_PHONE,
                    ],
                    words: "camera live fps frame rate",
                    ..REMOTE
                },
                Entry {
                    name: "remote.camera_width",
                    title: "Picture size",
                    sentence: "Width in pixels.",
                    form: Form::Number(Unit::Count),
                    control: Control::Segments(&[number(320, "320"), number(640, "640")]),
                    default: Some(&Value::Number(640)),
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::CAMERA_FROM_PHONE,
                    ],
                    words: "camera live resolution",
                    ..REMOTE
                },
                Entry {
                    name: "remote.camera_quality",
                    title: "Picture quality",
                    sentence: "Higher is sharper and heavier.",
                    form: Form::Number(Unit::Count),
                    control: Control::Slider(range(50, 85, 1)),
                    default: Some(&Value::Number(70)),
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::CAMERA_FROM_PHONE,
                    ],
                    words: "camera live jpeg compression data",
                    ..REMOTE
                },
            ],
        },
        Group {
            title: "Find this PC",
            rows: &[
                Entry {
                    name: "remote.ring",
                    title: "Make it ring",
                    sentence: "You choose the volume and the time on the phone.",
                    default: OFF,
                    needs: &[needs::COMPANION, needs::PHONE_PAGE, needs::FACE],
                    also_off: &["remote.intruder_alarm"],
                    words: "sound find lost alarm",
                    ..REMOTE
                },
                Entry {
                    name: "remote.locate",
                    title: "Show where it is",
                    sentence: "Only when you ask from the phone. This PC then sends the addresses \
                               of the Wi-Fi networks around it to the location service of your \
                               system.",
                    form: Form::Words {
                        on: "on_request",
                        off: "off",
                        read: Reads::Exactly,
                    },
                    default: OFF,
                    needs: &[needs::COMPANION, needs::PHONE_PAGE, needs::LOCATION_ALLOWED],
                    also_off: &["remote.locate_funnel"],
                    commands: &[ALLOW_LOCATION],
                    words: "locate location position gps find lost geoclue",
                    ..REMOTE
                },
                Entry {
                    name: "remote.locate_funnel",
                    title: "Find it over the Internet",
                    sentence: "Also when the VPN app is off on the phone.",
                    default: OFF,
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::LOCATE,
                        needs::FROM_ANYWHERE,
                    ],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Find this PC over the Internet?",
                        text: "Whoever holds a passkey of this PC can then ask where it is from \
                               anywhere, without the VPN app.",
                    }],
                    words: "locate location position funnel lost",
                    ..REMOTE
                },
                Entry {
                    name: "remote.battery_status",
                    title: "Show the battery of this PC",
                    sentence: "On the phone page.",
                    default: ON,
                    needs: &[needs::COMPANION],
                    words: "charge power level",
                    ..REMOTE
                },
            ],
        },
    ],
};
