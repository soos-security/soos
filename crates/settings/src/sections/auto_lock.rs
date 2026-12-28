//! Auto-lock: what locks this PC when the person walks away.

use super::{needs, range, OFF, ROW};
use crate::catalogue::{
    Command, Control, Entry, Form, Group, Question, Reads, Section, Store, Unit, Value, Weaker,
    When,
};

pub(super) const SECTION: Section = Section {
    title: "Auto-lock",
    sentence: "Locks this PC when you walk away.",
    groups: &[
        Group {
            title: "Camera",
            rows: &[
                Entry {
                    name: "presence.absence_lock",
                    title: "Lock when I leave the camera",
                    sentence: "The camera stays on while the session is open, so video calls \
                               cannot use it. Closing the lid locks. Poor light or a second \
                               person can lock too.",
                    store: Store::Daemon,
                    form: Form::Words {
                        on: "on",
                        off: "off",
                        read: Reads::Exactly,
                    },
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::FACE, needs::ARRIVAL, needs::SERVICE],
                    also_off: &["presence.sonar_enabled"],
                    weaker: Weaker::Off,
                    commands: &[
                        Command {
                            turns: Some(true),
                            say: "Run these commands in a terminal.",
                            lines: &[
                                "sudo soos-admin absence-lock on",
                                "sudo systemctl restart soos-daemon",
                            ],
                        },
                        Command {
                            turns: Some(false),
                            say: "Run these commands in a terminal. They also turn off \
                                  Ultrasonic sensing.",
                            lines: &[
                                "sudo soos-admin sonar off",
                                "sudo soos-admin absence-lock off",
                                "sudo systemctl restart soos-daemon",
                            ],
                        },
                    ],
                    words: "absence away automatic leave walk presence maximum security",
                    ..ROW
                },
                Entry {
                    name: "presence.absence_lock_delay_s",
                    title: "Wait before locking",
                    sentence: "Long enough to pick up something from the floor.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Seconds),
                    control: Control::Stepper(range(3, 120, 1)),
                    default: Some(&Value::Number(8)),
                    needs: &[needs::ABSENCE_LOCK],
                    weaker: Weaker::Higher,
                    commands: &[Command {
                        turns: None,
                        say: "Run these commands in a terminal, with the number of seconds.",
                        lines: &[
                            "sudo soos-admin absence-lock on --delay-s <seconds>",
                            "sudo systemctl restart soos-daemon",
                        ],
                    }],
                    words: "delay absence camera leave seconds",
                    ..ROW
                },
                Entry {
                    name: "presence.sonar_enabled",
                    title: "Ultrasonic sensing",
                    sentence: "The speaker and microphone notice that you are still there. It \
                               never unlocks and never locks by itself. Some young people and \
                               most pets hear these tones.",
                    mark: Some("Experimental"),
                    store: Store::Daemon,
                    form: Form::Bool,
                    control: Control::Switch,
                    default: OFF,
                    needs: &[
                        needs::FACE,
                        needs::ARRIVAL,
                        needs::ABSENCE_LOCK,
                        needs::SONAR_READY,
                        needs::SERVICE,
                    ],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Turn on Ultrasonic sensing?",
                        text: "The sound cannot tell who is there. If someone takes your place, \
                               this PC can stay open until the next check with the camera. Some \
                               young people and most pets hear these tones.",
                    }],
                    commands: &[
                        Command {
                            turns: Some(true),
                            say: "Run these commands in a terminal.",
                            lines: &[
                                "sudo soos-admin sonar on",
                                "sudo systemctl restart soos-daemon",
                            ],
                        },
                        Command {
                            turns: Some(false),
                            say: "Run these commands in a terminal, the last one without sudo.",
                            lines: &[
                                "sudo soos-admin sonar off",
                                "sudo systemctl restart soos-daemon",
                                "systemctl --user disable --now soos-sonar-helper.service",
                            ],
                        },
                    ],
                    words: "sonar sound ultrasound speaker microphone echo",
                    ..ROW
                },
                Entry {
                    name: "presence.sonar_max_unconfirmed_s",
                    title: "Check with the camera at least every",
                    sentence: "Even when the sound says you are there.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Seconds),
                    control: Control::Stepper(range(10, 300, 10)),
                    default: Some(&Value::Number(60)),
                    needs: &[needs::ABSENCE_LOCK, needs::SONAR],
                    weaker: Weaker::Higher,
                    commands: &[Command {
                        turns: None,
                        say: "Run these commands in a terminal, with the number of seconds.",
                        lines: &[
                            "sudo soos-admin sonar on --max-unconfirmed-s <seconds>",
                            "sudo systemctl restart soos-daemon",
                        ],
                    }],
                    words: "sonar ultrasonic confirm seconds",
                    ..ROW
                },
            ],
        },
        Group {
            title: "What I carry",
            rows: &[
                Entry {
                    name: "proximity.walk_away_lock",
                    title: "Lock when my phone leaves",
                    sentence: "Uses the Bluetooth signal of your paired phone.",
                    store: Store::Daemon,
                    form: Form::Bool,
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::PHONE_PAIRED, needs::BLUETOOTH, needs::SERVICE],
                    weaker: Weaker::Off,
                    words: "proximity walk away nearby",
                    ..ROW
                },
                Entry {
                    name: "proximity.walk_away_delay_s",
                    title: "Wait before locking",
                    sentence: "Added to the 10 to 15 seconds soos needs to notice that the phone \
                               has left.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Seconds),
                    control: Control::Stepper(range(10, 600, 10)),
                    default: Some(&Value::Number(30)),
                    needs: &[needs::WALK_AWAY_LOCK],
                    weaker: Weaker::Higher,
                    words: "delay proximity bluetooth walk away",
                    ..ROW
                },
                Entry {
                    name: "hwkey.lock_on_removal",
                    title: "Lock when my security key is unplugged",
                    sentence: "Works with a registered FIDO2 key, not with a plain USB stick.",
                    store: Store::Daemon,
                    form: Form::Bool,
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::SERVICE, needs::KEY_ARMED],
                    weaker: Weaker::Off,
                    words: "removal unplug yubikey hardware token",
                    ..ROW
                },
            ],
        },
    ],
};
