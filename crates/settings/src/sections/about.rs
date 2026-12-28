//! About: this version, and help.

use super::ROW;
use crate::catalogue::{Entry, Group, Kind, Section, Store};

const INFORMATION: Entry = Entry {
    kind: Kind::Information,
    ..ROW
};

pub(super) const SECTION: Section = Section {
    title: "About",
    sentence: "Recognition runs on this PC. No picture of your face is sent to be recognized.",
    groups: &[
        Group {
            title: "soos",
            rows: &[
                Entry {
                    name: "about.version",
                    title: "Version",
                    sentence: "{version}",
                    mark: Some("AGPL-3.0"),
                    words: "release number licence license",
                    ..INFORMATION
                },
                Entry {
                    name: "about.models",
                    title: "Models",
                    sentence: "Detection SCRFD, recognition SFace, liveness MiniFASNet.",
                    store: Store::Elsewhere("models/manifest.toml"),
                    notes: &[("checked when soos started", "Verified")],
                    words: "ai neural network onnx",
                    ..INFORMATION
                },
                Entry {
                    name: "about.profiles",
                    title: "Profiles",
                    sentence: "Encrypted with AES-256-GCM in the system store.",
                    buttons: &["Open"],
                    words: "faces accounts templates people",
                    ..INFORMATION
                },
            ],
        },
        Group {
            title: "Help",
            rows: &[
                Entry {
                    name: "about.tour",
                    title: "Guided tour",
                    sentence: "What soos does, in four steps.",
                    buttons: &["Start"],
                    words: "welcome introduction first steps",
                    ..INFORMATION
                },
                Entry {
                    name: "about.documentation",
                    title: "Documentation",
                    sentence: "Installation, security and troubleshooting.",
                    buttons: &["Open"],
                    words: "manual guide website github",
                    ..INFORMATION
                },
                Entry {
                    name: "about.report",
                    title: "Diagnostic report",
                    sentence: "A text file without names, pictures or passwords.",
                    buttons: &["Save"],
                    words: "support bug problem debug",
                    ..INFORMATION
                },
            ],
        },
    ],
};
