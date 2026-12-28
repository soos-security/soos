//! Phone: locking and unlocking this PC from a phone.

use super::{needs, word, OFF, ON, ROW};
use crate::catalogue::{
    Command, Control, Entry, Fact, Form, Group, Kind, Question, Reads, Section, Store, Value,
    Weaker, When,
};

/// A row of `remote.toml`.
pub(super) const REMOTE: Entry = Entry {
    kind: Kind::Own,
    store: Store::Remote,
    form: Form::Bool,
    control: Control::Switch,
    ..ROW
};

pub(super) const SECTION: Section = Section {
    title: "Phone",
    sentence: "Lock and unlock this PC from your phone. A change here signs the phone page out.",
    groups: &[
        Group {
            title: "Linked phones",
            rows: &[
                Entry {
                    name: "unit.soos-remote",
                    title: "Phone companion",
                    sentence: "The page of this PC on your phone.",
                    more: &[
                        "A small service in your user session shows the lock state of this PC on \
                         your phone and lets you lock it remotely. It listens only on a local \
                         socket that Tailscale publishes to devices of your tailnet.",
                        "Off: the service is stopped and disabled; the phone page is unreachable.",
                    ],
                    kind: Kind::Own,
                    store: Store::Unit("soos-remote.service"),
                    control: Control::Switch,
                    needs: &[needs::COMPANION_INSTALLED, needs::COMPANION_ALLOWED],
                    commands: &[
                        Command {
                            turns: Some(true),
                            say: "Run as your own user (not root):",
                            lines: &["systemctl --user enable --now soos-remote.service"],
                        },
                        Command {
                            turns: Some(false),
                            say: "Run as your own user (not root):",
                            lines: &["systemctl --user disable --now soos-remote.service"],
                        },
                    ],
                    words: "remote service web page mobile iphone android tailscale",
                    ..ROW
                },
                Entry {
                    name: "phones.linked",
                    title: "Phone {n}",
                    sentence: "Linked on {date}, {fingerprint}, {place}",
                    kind: Kind::Own,
                    store: Store::Elsewhere("soos-remote passkeys list"),
                    buttons: &["Unlink"],
                    needs: &[needs::COMPANION, needs::PHONE_PAGE],
                    notes: &[
                        ("no phone", "No phone linked. Scan a code with your phone. It takes a minute."),
                        ("one device", "on this phone only"),
                        ("may sync", "can be synced with a cloud account"),
                        ("synced", "synced with a cloud account"),
                    ],
                    words: "passkey linked phones unlink remove add pair qr code access",
                    ..ROW
                },
                Entry {
                    name: "phones.notifications",
                    title: "Notification devices",
                    sentence: "The phones and browsers that receive the alerts.",
                    kind: Kind::Own,
                    store: Store::Elsewhere("soos-remote push list"),
                    buttons: &["Remove"],
                    needs: &[needs::COMPANION, needs::PHONE_PAGE],
                    notes: &[("none", "None")],
                    words: "push subscription alert",
                    ..ROW
                },
                Entry {
                    name: "phones.sign_out",
                    title: "Sign out every phone",
                    sentence: "Ends every Internet session. The phones stay linked.",
                    kind: Kind::Own,
                    buttons: &["Sign out"],
                    needs: &[needs::COMPANION, needs::PHONE_PAGE],
                    words: "log out revoke sessions",
                    ..ROW
                },
                Entry {
                    name: "phones.link",
                    title: "Link another phone",
                    sentence: "Up to four. For this step the phone needs the Tailscale app, \
                               signed in to your account.",
                    kind: Kind::Own,
                    buttons: &["Show the code"],
                    needs: &[needs::COMPANION, needs::PHONE_PAGE],
                    words: "add pair qr code passkey",
                    ..ROW
                },
                Entry {
                    name: "remote.allow_funnel",
                    title: "Reach this PC from anywhere",
                    sentence: "Over the Internet, without the VPN app on the phone. Needs \
                               Tailscale Funnel.",
                    more: &[
                        "Tailscale Funnel makes the phone page reachable from the Internet \
                         without the VPN app on the phone. Every action still needs your \
                         passkey, but the page is then exposed beyond your tailnet.",
                        "Off: requests from the Internet are refused with 403, so only devices \
                         signed in to your tailnet can use the page; the public Funnel listener \
                         stays published until you run tailscale funnel --https=443 off on this \
                         PC.",
                        "It needs `rp_id` and the Tailscale Funnel policy of your tailnet.",
                    ],
                    default: OFF,
                    buttons: &["Set up"],
                    needs: &[needs::COMPANION, needs::PHONE_PAGE],
                    also_off: &["remote.camera_view_funnel", "remote.locate_funnel"],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Reach this PC from the Internet",
                        text: "The page of your phone becomes reachable without the VPN app. \
                               Whoever holds a passkey of this PC can then sign in from the \
                               Internet. Run these commands, then come back.",
                    }],
                    commands: &[
                        Command {
                            turns: Some(true),
                            say: "Nothing else may use port 443: it would become public too.",
                            lines: &["tailscale serve status"],
                        },
                        Command {
                            turns: Some(true),
                            say: "Then publish the page, and check it.",
                            lines: &[
                                "tailscale funnel --bg unix:$XDG_RUNTIME_DIR/soos-remote/remote.sock",
                                "tailscale funnel status",
                            ],
                        },
                        Command {
                            turns: Some(false),
                            say: "The public address stays published until you run:",
                            lines: &[
                                "tailscale funnel --https=443 off",
                                "# if tailscale serve status no longer lists the companion socket:",
                                "tailscale serve --bg unix:$XDG_RUNTIME_DIR/soos-remote/remote.sock",
                            ],
                        },
                    ],
                    words: "remote access outside home public",
                    ..REMOTE
                },
            ],
        },
        Group {
            title: "Lock and unlock",
            rows: &[
                Entry {
                    name: "remote.allow_lock",
                    title: "Lock from my phone",
                    sentence: "Lets you lock this PC at any time.",
                    default: ON,
                    needs: &[needs::COMPANION],
                    weaker: Weaker::Off,
                    words: "remote lock",
                    ..REMOTE
                },
                Entry {
                    name: "remote.allow_lock_funnel",
                    title: "Lock over the Internet",
                    sentence: "Also when the VPN app is off on the phone.",
                    default: ON,
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::LOCK_FROM_PHONE,
                        needs::FROM_ANYWHERE,
                    ],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Lock this PC over the Internet?",
                        text: "Whoever signs in to the phone page from the Internet can then lock \
                               this PC. It never unlocks it.",
                    }],
                    words: "funnel remote outside home",
                    ..REMOTE
                },
                Entry {
                    name: "remote.allow_unlock",
                    title: "Unlock from my phone",
                    sentence: "Every unlock asks for your passkey on the phone.",
                    more: &[
                        "Locking from the phone is always available while the companion runs. \
                         Unlocking from the phone additionally needs a passkey check (Face ID, \
                         fingerprint or screen lock) every time, and is refused while a security \
                         key mode requires the key.",
                        "Off: the phone can still lock this PC, never unlock it.",
                        "It needs `rp_id` and a registered passkey.",
                    ],
                    default: OFF,
                    needs: &[
                        needs::COMPANION,
                        needs::PHONE_PAGE,
                        needs::FACE,
                        needs::NO_KEY_REQUIRED,
                        needs::SERVICE,
                    ],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Unlock this PC from your phone?",
                        text: "Whoever holds your phone and can use its passkey can then open \
                               this PC, without being in front of it.",
                    }],
                    words: "remote open",
                    ..REMOTE
                },
                Entry {
                    name: "remote.device_bound_actions",
                    title: "Accept only passkeys that never leave one device",
                    sentence: "Most phones copy their passkeys to your cloud account: such a \
                               phone can then no longer unlock this PC or open its camera.",
                    form: Form::Actions,
                    control: Control::Menu(&[
                        word("none", "Never"),
                        word("unlock", "To unlock"),
                        word("camera", "For the camera"),
                        word("both", "For both"),
                    ]),
                    default: Some(&Value::Word("none")),
                    needs: &[needs::COMPANION, needs::PHONE_PAGE],
                    weaker: Weaker::Order(&[&["both"], &["unlock", "camera"], &["none"]]),
                    questions: &[Question {
                        when: When::OnWithout(Fact::PasskeyStaysOnPhone),
                        title: "Accept only passkeys that never leave one device?",
                        text: "None of your linked phones would be accepted. Continue?",
                    }],
                    words: "device-bound synced icloud google hardware",
                    ..REMOTE
                },
            ],
        },
        Group {
            title: "Phone nearby",
            rows: &[
                Entry {
                    name: "phones.nearby",
                    title: "Bluetooth pairing",
                    sentence: "soos can notice by Bluetooth that your phone is near.",
                    more: &[
                        "soos follows the phone only while one of the options below is on. Until \
                         then it does not know whether a phone is paired.",
                    ],
                    kind: Kind::AdministratorNow,
                    store: Store::Elsewhere("/run/soos/proximity-status"),
                    buttons: &["Pair", "Unpair", "Show"],
                    commands: &[needs::PAIR],
                    notes: &[
                        ("near", "Paired and near"),
                        ("not detected", "Paired, not detected"),
                        ("away", "Paired and away"),
                        ("not paired", "Not paired"),
                        ("not valid", "The pairing is not valid. Pair the phone again."),
                        ("starting", "Bluetooth is starting"),
                        ("off", "Bluetooth is off"),
                        ("no adapter", "No Bluetooth adapter"),
                        ("error", "Bluetooth error"),
                    ],
                    words: "proximity token unpair phone nearby",
                    ..ROW
                },
                Entry {
                    name: "proximity.gate",
                    title: "My phone must be near to unlock",
                    sentence: "With the phone away, soos does not use your face. If Bluetooth is \
                               off on this PC, this check is skipped.",
                    store: Store::Daemon,
                    form: Form::Word(Reads::AnyCase),
                    control: Control::Menu(&[
                        word("off", "Never"),
                        word("presence_only", "On arrival only"),
                        word("face_and_presence", "Every face unlock"),
                    ]),
                    default: Some(&Value::Word("off")),
                    needs: &[needs::GATE_PHONE_PAIRED, needs::GATE_BLUETOOTH, needs::SERVICE],
                    weaker: Weaker::Order(&[
                        &["face_and_presence"],
                        &["presence_only"],
                        &["off"],
                    ]),
                    words: "proximity second factor bluetooth",
                    ..ROW
                },
                Entry {
                    name: "proximity.tap_unlock",
                    title: "Unlock with a tap on my phone",
                    sentence: "When this PC is locked and the paired phone is near, the phone \
                               asks to unlock it, and you confirm on the phone. Never confirm a \
                               request you did not expect: special radio equipment could relay \
                               the signal from farther away.",
                    more: &["It needs the soos app on Android 12 or later."],
                    store: Store::Daemon,
                    control: Control::Switch,
                    default: OFF,
                    needs: &[
                        needs::PHONE_PAIRED,
                        needs::NO_KEY_REQUIRED,
                        needs::BLUETOOTH,
                        needs::SERVICE,
                    ],
                    weaker: Weaker::On,
                    questions: &[Question {
                        when: When::TurnedOn,
                        title: "Unlock with a tap on your phone?",
                        text: "Whoever holds your paired phone near this PC, and can open the \
                               phone, can then unlock this PC. Never confirm a request you did \
                               not expect: special radio equipment could relay the signal from \
                               farther away.",
                    }],
                    commands: &[Command {
                        turns: Some(true),
                        say: "As root, set `tap_unlock = true` and `tap_unlock_user = \
                              \"<account>\"` under [proximity] in /etc/soos/daemon.toml, then \
                              run:",
                        lines: &["sudo systemctl restart soos-daemon.service"],
                    }],
                    words: "proximity bluetooth android",
                    ..ROW
                },
            ],
        },
    ],
};
