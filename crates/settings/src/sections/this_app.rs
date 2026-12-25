//! This app: how its window looks and moves.

use super::{word, ON, ROW};
use crate::catalogue::{Control, Entry, Group, Kind, Section, Store, Value};

/// A preference of this app.
const PREFERENCE: Entry = Entry {
    kind: Kind::Own,
    store: Store::Preferences,
    ..ROW
};

pub(super) const SECTION: Section = Section {
    title: "This app",
    sentence: "How this window looks and moves.",
    groups: &[
        Group {
            title: "Motion",
            rows: &[
                Entry {
                    name: "app.opening_animation",
                    title: "Opening animation",
                    sentence: "Plays when soos starts. A click or a key skips it.",
                    control: Control::Switch,
                    default: ON,
                    buttons: &["Play now"],
                    words: "start splash intro logo",
                    ..PREFERENCE
                },
                Entry {
                    name: "app.reduce_motion",
                    title: "Reduce motion",
                    sentence: "Replaces movements with a plain change.",
                    control: Control::Segments(&[
                        word("system", "Same as system"),
                        word("on", "On"),
                        word("off", "Off"),
                    ]),
                    default: Some(&Value::Word("system")),
                    notes: &[("command line", "Set by the command line")],
                    words: "accessibility animation movement calm",
                    ..PREFERENCE
                },
            ],
        },
        Group {
            title: "Live page",
            rows: &[Entry {
                name: "app.shown_at_start",
                title: "Shown at start",
                sentence: "The last choice made on the Live page; the first time, the face box \
                           and the landmarks.",
                buttons: &["Open Live"],
                words: "layers overlay picture mesh",
                ..PREFERENCE
            }],
        },
    ],
};
