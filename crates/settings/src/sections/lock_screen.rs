//! Lock screen: what shows and lights up while this PC is locked.

use super::{needs, number, word, FLASHING, OFF, ON, ROW};
use crate::catalogue::{
    Command, Control, Entry, Form, Group, Kind, Question, Reads, Section, Store, Unit, Value, When,
};

pub(super) const SECTION: Section = Section {
    title: "Lock screen",
    sentence: "What shows and lights up while this PC is locked.",
    groups: &[
        Group {
            title: "On the screen",
            rows: &[
                Entry {
                    name: "flag.lockwidget.disable",
                    title: "Scan status",
                    sentence:
                        "What soos shows on the GNOME and KDE lock screens, for every account.",
                    store: Store::Flag("/etc/soos/lockwidget.disable"),
                    control: Control::Switch,
                    default: ON,
                    needs: &[needs::CARD_ON_LOCK_SCREEN],
                    notes: &[
                        ("GNOME", "On GNOME, also turn on the soos extension."),
                        ("KDE", "On KDE, also choose the soos lock screen wallpaper."),
                        // Not in the sentence while the flag also hides the notice of the view.
                        (
                            "the cards keep the notice",
                            "The notice of a remote camera view always stays.",
                        ),
                    ],
                    words: "widget card extension wallpaper face",
                    ..ROW
                },
                Entry {
                    name: "lock-screen.design",
                    title: "Lock screen design",
                    sentence: "What soos shows while this PC is locked. From the next lock.",
                    more: &[
                        "Curtain covers the whole screen, behind the clock and the password, and \
                         rises when this PC unlocks. Banner is an island with the logo at the top \
                         of the screen. Eyes are the animated eyes, at the top of the screen.",
                        "GNOME and KDE follow this choice while Scan status is on, quickshell and \
                         swaylock-plugin always. \
                         swaylock-plugin shows the banner in place of the eyes. On quickshell, \
                         only the curtain shows while the animated eyes below are on. hyprlock \
                         always shows a still island.",
                    ],
                    kind: Kind::Own,
                    store: Store::LockScreen,
                    form: Form::Word(Reads::Exactly),
                    control: Control::Segments(&[
                        word("curtain", "Curtain"),
                        word("banner", "Banner"),
                        word("eyes", "Eyes"),
                        word("off", "None"),
                    ]),
                    default: Some(&Value::Word("banner")),
                    notes: &[(
                        "not valid",
                        "The settings file is not valid. Choosing a design writes it again.",
                    )],
                    words: "theme look curtain banner island eyes none gnome kde sway quickshell",
                    ..ROW
                },
                Entry {
                    name: "lock-eyes.enabled",
                    title: "Animated eyes",
                    sentence: "They follow the scan. Only on a quickshell lock screen.",
                    kind: Kind::Own,
                    store: Store::LockEyes,
                    form: Form::Bool,
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::QUICKSHELL],
                    notes: &[
                        (
                            "not valid",
                            "The settings file is not valid. Turning the eyes on writes it again.",
                        ),
                        ("not saved", "Could not save the setting of the eyes."),
                    ],
                    words: "mascot companion animation",
                    ..ROW
                },
                Entry {
                    name: "lock-eyes.density",
                    title: "Detail of the eyes",
                    sentence: "Number of dots across.",
                    kind: Kind::Own,
                    store: Store::LockEyes,
                    form: Form::Number(Unit::Count),
                    control: Control::Segments(&[
                        number(124, "124"),
                        number(160, "160"),
                        number(200, "200"),
                    ]),
                    default: Some(&Value::Number(124)),
                    needs: &[needs::EYES],
                    words: "animated density resolution",
                    ..ROW
                },
            ],
        },
        Group {
            title: "Lights during an alarm",
            rows: &[
                Entry {
                    name: "unit.soos-lights",
                    title: "Flash the lights of this PC",
                    sentence: "When the intruder alarm goes off: the RGB devices connected \
                               through OpenRGB, and the keyboard light.",
                    kind: Kind::Own,
                    store: Store::Unit("soos-lights.service"),
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::INTRUDER_ALARM],
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Flash the lights of this PC?",
                        text: FLASHING,
                    }],
                    words: "rgb openrgb led strobe siren",
                    ..ROW
                },
                Entry {
                    name: "lights.keyboard_backlight.mode",
                    title: "Keyboard backlight",
                    sentence: "Automatic uses it, except when OpenRGB already lights this \
                               keyboard.",
                    kind: Kind::Own,
                    store: Store::Lights,
                    form: Form::Word(Reads::Exactly),
                    control: Control::Segments(&[
                        word("auto", "Automatic"),
                        word("on", "On"),
                        word("off", "Off"),
                    ]),
                    default: Some(&Value::Word("auto")),
                    needs: &[needs::LIGHTS],
                    words: "alarm lights keys led",
                    ..ROW
                },
                Entry {
                    name: "lights.keyboard_backlight.pattern",
                    title: "Pattern of the keyboard light",
                    sentence: "The other lights and the lock screen still flash.",
                    more: &[
                        "To pulse once per second instead, SOOS_REDUCE_MOTION=1 in a drop-in of \
                         soos-lights.service and in the environment of your lock screen.",
                    ],
                    kind: Kind::Own,
                    store: Store::Lights,
                    form: Form::Word(Reads::Exactly),
                    control: Control::Segments(&[
                        word("strobe", "Flash"),
                        word("pulse", "Pulse"),
                        word("steady", "Steady"),
                    ]),
                    default: Some(&Value::Word("strobe")),
                    needs: &[needs::LIGHTS],
                    commands: &[
                        Command {
                            turns: None,
                            say: "Save these lines in ~/.config/systemd/user/\
                                  soos-lights.service.d/reduce-motion.conf.",
                            lines: &["[Service]", "Environment=SOOS_REDUCE_MOTION=1"],
                        },
                        Command {
                            turns: None,
                            say: "Then restart the lights.",
                            lines: &[
                                "systemctl --user daemon-reload",
                                "systemctl --user restart soos-lights.service",
                            ],
                        },
                        Command {
                            turns: None,
                            say: "Add this line to the script that starts your lock screen.",
                            lines: &["export SOOS_REDUCE_MOTION=1"],
                        },
                    ],
                    words: "alarm lights strobe flashing epilepsy photosensitive slow",
                    ..ROW
                },
            ],
        },
    ],
};
