//! Security key: a FIDO2 key with the face, or in its place.

use super::{needs, OFF, ROW};
use crate::catalogue::{
    Choice, Command, Control, Entry, Form, Group, Kind, Question, Reads, Section, Store, Value,
    Weaker, When,
};

pub(super) const ADD_KEY: Command = Command {
    turns: None,
    say: "Run this command in a terminal, type the PIN of the key, then touch the key when it \
          blinks.",
    lines: &["sudo soos-admin key enroll --user <account> --label <name>"],
};

/// Only the setup writes the mode and the files that let the service read the key.
pub(super) const CHOOSE_MODE: Command = Command {
    turns: None,
    say: "Run this command in the folder of soos, with off, fallback, key_and_face or key_only in \
          place of <mode>. It also lets the service read the key.",
    lines: &["./scripts/setup.sh --only-phase presence --key-unlock <mode>"],
};

pub(super) const ACCEPT_STICK: Command = Command {
    turns: Some(true),
    say: "Run this command in the folder of soos. It accepts the stick with your face, and lets \
          the service read it.",
    lines: &[
        "./scripts/setup.sh --only-phase presence --key-unlock key_and_face \
         --key-plain-stick on",
    ],
};

const fn card(word: &'static str, title: &'static str, sentence: &'static str) -> Choice {
    Choice {
        value: Value::Word(word),
        title,
        sentence,
        also: &[],
    }
}

pub(super) const SECTION: Section = Section {
    title: "Security key",
    sentence: "Use a FIDO2 key with your face, or in its place.",
    groups: &[
        Group {
            title: "When to ask for the key",
            rows: &[Entry {
                name: "hwkey.mode",
                title: "When to ask for the key",
                sentence: "Unlocking on arrival, by tap and from the phone stop while the key is \
                           required.",
                store: Store::Daemon,
                form: Form::Word(Reads::Exactly),
                control: Control::Cards(&[
                    card("off", "Never", "Your face alone unlocks this PC."),
                    card(
                        "fallback",
                        "Backup",
                        "The key takes over when the camera is not available.",
                    ),
                    card(
                        "key_and_face",
                        "Key and face",
                        "Both are needed. The strongest choice.",
                    ),
                    card("key_only", "Key only", "Your face is not used to unlock."),
                ]),
                default: Some(&Value::Word("off")),
                needs: &[
                    needs::KEY_FACE,
                    needs::KEY_REGISTERED,
                    needs::KEY_ACCESS,
                    needs::KEY_LOGIN_LINE,
                    needs::SERVICE,
                ],
                also_off: &["hwkey.plain_stick"],
                stays_with: Some("key_and_face"),
                weaker: Weaker::Order(&[&["key_and_face"], &["key_only"], &["off"], &["fallback"]]),
                commands: &[CHOOSE_MODE],
                notes: &[(
                    "something is missing",
                    "Until this is done, only your password would unlock this PC.",
                )],
                words: "yubikey fido2 hardware token usb second factor never backup key and face \
                        key only",
                ..ROW
            }],
        },
        Group {
            title: "Registered keys",
            rows: &[
                Entry {
                    name: "keys.list",
                    title: "Your security keys",
                    sentence: "The list is protected.",
                    kind: Kind::AdministratorNow,
                    store: Store::Elsewhere("soos-admin --format json key list"),
                    buttons: &["Show my keys"],
                    notes: &[("not read", "Protected")],
                    commands: &[
                        Command {
                            turns: None,
                            say: "See the registered keys, each with its id.",
                            lines: &["sudo soos-admin key list"],
                        },
                        Command {
                            turns: None,
                            say: "Refuse a lost key for ever: write its id in place of <key id>.",
                            lines: &["sudo soos-admin key revoke <key id>"],
                        },
                    ],
                    words: "yubikey fido2 registered",
                    ..ROW
                },
                Entry {
                    name: "keys.one",
                    title: "{key}",
                    sentence: "{account}, {kind}",
                    kind: Kind::AdministratorNow,
                    store: Store::Elsewhere("soos-admin --format json key list"),
                    buttons: &["Remove"],
                    notes: &[
                        ("key", "security key"),
                        ("stick", "USB stick"),
                        ("active", "Active"),
                        (
                            "copied",
                            "A copy of this stick was used. Register it again.",
                        ),
                    ],
                    words: "revoke remove delete registered security key usb stick",
                    ..ROW
                },
                Entry {
                    name: "keys.add",
                    title: "Add a key",
                    sentence: "Up to eight for each account. Keep a second one in a safe place.",
                    kind: Kind::Command,
                    buttons: &["Add a key"],
                    commands: &[ADD_KEY],
                    words: "register enroll security key yubikey fido2 pin",
                    ..ROW
                },
            ],
        },
        Group {
            title: "Plain USB stick",
            rows: &[Entry {
                name: "hwkey.plain_stick",
                title: "Accept a plain USB stick",
                sentence: "Weaker than a security key, because a stick can be copied. Only with \
                           Key and face.",
                store: Store::Daemon,
                form: Form::Bool,
                control: Control::Switch,
                default: OFF,
                needs: &[needs::KEY_AND_FACE, needs::STICK_ACCESS, needs::SERVICE],
                weaker: Weaker::On,
                questions: &[Question {
                    when: When::TurnedOn,
                    title: "Accept a plain USB stick?",
                    text: "Whoever copies the stick can then use the copy in its place. Your face \
                           is still needed.",
                }],
                commands: &[
                    Command {
                        turns: Some(true),
                        say: "Run this command in a terminal. It registers the stick.",
                        lines: &[
                            "sudo soos-admin key enroll-stick --user <account> --label usb --uuid \
                             <filesystem UUID> --accept-copy-risk",
                        ],
                    },
                    ACCEPT_STICK,
                    Command {
                        turns: Some(false),
                        say: "Run this command in the folder of soos.",
                        lines: &["./scripts/setup.sh --only-phase presence --key-unlock \
                             key_and_face --key-plain-stick off"],
                    },
                ],
                words: "flash drive key file",
                ..ROW
            }],
        },
    ],
};
