//! Advanced: what can be left as it is.

use super::{range, word, ROW};
use crate::catalogue::{
    Command, Control, Entry, Form, Group, Kind, Reads, Section, Store, Unit, Value,
};

pub(super) const SECTION: Section = Section {
    title: "Advanced",
    sentence: "You can leave these as they are.",
    groups: &[
        Group {
            title: "Performance",
            rows: &[
                Entry {
                    name: "pipeline.inference_intra_threads",
                    title: "Processor threads",
                    sentence: "For recognition. More is faster and warmer.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Count),
                    control: Control::Stepper(range(1, 16, 1)),
                    // The key is then absent: the number of cores, at most 4.
                    default: Some(&Value::Word("automatic")),
                    notes: &[("Automatic", "the number of cores, at most 4")],
                    words: "cpu cores performance speed heat",
                    ..ROW
                },
                Entry {
                    name: "dispatcher.connection_timeout_ms",
                    title: "Time allowed for a request",
                    sentence: "With a security key, at least 5000, here and in the login files. \
                               More than 5000 does not help an unlock.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Milliseconds),
                    control: Control::Stepper(range(500, 10_000, 500)),
                    default: Some(&Value::Number(2500)),
                    words: "timeout connection wait milliseconds",
                    ..ROW
                },
                Entry {
                    name: "dispatcher.max_concurrent_connections",
                    title: "Requests at the same time",
                    sentence: "For the whole PC.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Count),
                    control: Control::Stepper(range(3, 32, 1)),
                    default: Some(&Value::Number(8)),
                    words: "concurrent connections limit",
                    ..ROW
                },
            ],
        },
        Group {
            title: "Encryption",
            rows: &[
                Entry {
                    name: "keys.seal",
                    title: "Tie the key to this PC",
                    sentence: "Protects a copied disk, not a stolen PC that still starts. If the \
                               TPM chip is cleared or the mainboard is replaced, every profile is \
                               lost and must be enrolled again.",
                    kind: Kind::Command,
                    buttons: &["Set up"],
                    commands: &[
                        Command {
                            turns: Some(true),
                            say: "Run these commands in a terminal.",
                            lines: &[
                                "sudo systemctl stop soos-daemon",
                                "sudo soos-enroll keys seal --tpm2",
                                "sudo systemctl start soos-daemon",
                            ],
                        },
                        Command {
                            turns: Some(false),
                            say: "To go back, run these commands in a terminal.",
                            lines: &[
                                "sudo systemctl stop soos-daemon",
                                "sudo soos-enroll keys unseal",
                                "sudo systemctl start soos-daemon",
                            ],
                        },
                    ],
                    words: "tpm seal encryption master profiles",
                    ..ROW
                },
                Entry {
                    name: "keys.rekey",
                    title: "New encryption key",
                    sentence: "Encrypts every profile again.",
                    kind: Kind::Command,
                    buttons: &["Set up"],
                    commands: &[Command {
                        turns: None,
                        say: "Run these commands in a terminal.",
                        lines: &[
                            "sudo systemctl stop soos-daemon",
                            "sudo soos-enroll rekey",
                            "sudo systemctl start soos-daemon",
                        ],
                    }],
                    words: "rekey rotate master profiles",
                    ..ROW
                },
            ],
        },
        Group {
            title: "Support",
            rows: &[
                Entry {
                    name: "log_level",
                    title: "Detail of the log",
                    sentence: "What soos writes in the system journal.",
                    store: Store::Daemon,
                    form: Form::Word(Reads::AnyCase),
                    control: Control::Segments(&[
                        word("warn", "Problems only"),
                        word("info", "Normal"),
                    ]),
                    default: Some(&Value::Word("info")),
                    words: "journal debug messages support",
                    ..ROW
                },
                Entry {
                    name: "config.check",
                    title: "Configuration file",
                    sentence: "/etc/soos/daemon.toml holds the remaining technical options.",
                    kind: Kind::Information,
                    buttons: &["Check"],
                    commands: &[Command {
                        turns: None,
                        say: "Checks the file as the service reads it, and changes nothing.",
                        lines: &["sudo /usr/libexec/soos/soos-daemon --check-config"],
                    }],
                    words: "settings file validate support",
                    ..ROW
                },
            ],
        },
    ],
};
