//! Camera: which one soos uses, and how strict it is.

use super::{needs, range, OFF, ROW};
use crate::catalogue::{
    Choice, Command, Control, Entry, Form, Group, Question, Section, Store, Unit, Value, Weaker,
    When,
};

pub(super) const SECTION: Section = Section {
    title: "Camera",
    sentence: "Which camera soos uses, and how strict it is.",
    groups: &[
        Group {
            title: "Device",
            rows: &[
                Entry {
                    name: "pipeline.camera_device",
                    title: "Camera",
                    sentence:
                        "Automatic picks the colour camera of this PC. Infrared cameras are not \
                               used.",
                    store: Store::Daemon,
                    form: Form::Camera,
                    // The cameras of this PC follow; each is `Value::Text` of its stable link.
                    control: Control::Menu(&[Choice {
                        value: Value::Word("auto"),
                        title: "Automatic",
                        sentence: "",
                        also: &["", "default", "/dev/v4l/by-id/default-camera"],
                    }]),
                    default: Some(&Value::Word("auto")),
                    words: "webcam device video sensor infrared ir rgb colour color",
                    ..ROW
                },
                Entry {
                    name: "pipeline.idle_timeout_secs",
                    title: "Turn the camera off after",
                    sentence: "Without any request.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Seconds),
                    control: Control::Stepper(range(5, 120, 5)),
                    default: Some(&Value::Number(10)),
                    needs: &[needs::CAMERA_MAY_SLEEP],
                    notes: &[("never", "Never. The camera and its light stay on.")],
                    words: "standby sleep idle light led seconds",
                    ..ROW
                },
                Entry {
                    name: "preview.allowed_uids",
                    title: "Camera view for this account",
                    sentence: "Every program of your account, this app included, can then see the \
                               camera while the service is running. The view from the phone needs \
                               it too.",
                    store: Store::Daemon,
                    control: Control::Switch,
                    default: OFF,
                    needs: &[needs::SERVICE],
                    weaker: Weaker::On,
                    questions: &[
                        Question {
                            when: When::TurnedOn,
                            title: "Let your programs see the camera?",
                            text: "Every program of your account, this app included, can then see \
                                   the camera while the service is running.",
                        },
                        Question {
                            when: When::TurnedOffWhile("remote.camera_view"),
                            title: "Turn off Camera view for this account?",
                            text: "Your phone will not see the camera any more.",
                        },
                    ],
                    commands: &[Command {
                        turns: Some(true),
                        say: "As root, set `enabled = true` and your uid in `allowed_uids` under \
                              [preview] in /etc/soos/daemon.toml, then run:",
                        lines: &["sudo systemctl restart soos-daemon.service"],
                    }],
                    words: "preview live picture access",
                    ..ROW
                },
            ],
        },
        Group {
            title: "Strictness",
            rows: &[
                Entry {
                    name: "pipeline.thresholds.match_threshold",
                    title: "Recognition",
                    sentence: "Higher refuses more look-alikes, and may refuse you more often.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Hundredths),
                    control: Control::Slider(range(40, 100, 1)),
                    default: Some(&Value::Number(50)),
                    weaker: Weaker::Lower,
                    words: "threshold score match face strict security",
                    ..ROW
                },
                Entry {
                    name: "pipeline.thresholds.pad_threshold",
                    title: "Liveness",
                    sentence: "Higher refuses more photos and screens.",
                    store: Store::Daemon,
                    form: Form::Number(Unit::Hundredths),
                    control: Control::Slider(range(50, 100, 1)),
                    default: Some(&Value::Number(85)),
                    weaker: Weaker::Lower,
                    words: "threshold score spoof photo screen mask strict security",
                    ..ROW
                },
                Entry {
                    name: "thresholds.recommended",
                    title: "Recommended values",
                    sentence: "Recognition 0.50 and liveness 0.85.",
                    buttons: &["Restore"],
                    words: "default reset threshold",
                    ..ROW
                },
            ],
        },
    ],
};
