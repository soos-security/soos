//! The sources that the static rules of the app read.

#![allow(
    clippy::expect_used,
    reason = "A source that cannot be read fails the rule"
)]

use std::path::Path;

/// The two crates of the app.
pub const APP: [&str; 2] = ["src", "../gui-onboarding/src"];
/// What runs on the interface thread: the window, its settings page, every page, the start-up and
/// what they draw with.
pub const INTERFACE_THREAD: [&str; 7] = [
    "src/app.rs",
    "src/app/settings_page.rs",
    "src/interface",
    "src/reveal.rs",
    "src/overlay.rs",
    "src/brand.rs",
    "src/motion.rs",
];

/// Every Rust source under `places` (relative to the `soos-gui` crate) with its path. Each place must
/// hold at least one, so that a rule never passes because the code has moved.
pub fn sources(places: &[&str]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for place in places {
        let before = found.len();
        read(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join(place),
            &mut found,
        );
        assert!(found.len() > before, "{place} holds no source");
    }
    found
}

fn read(path: &Path, found: &mut Vec<(String, String)>) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).expect("a source folder") {
            read(&entry.expect("a source").path(), found);
        }
    } else if path.extension().is_some_and(|e| e == "rs") {
        let text = std::fs::read_to_string(path).expect("a source");
        found.push((path.display().to_string(), text));
    }
}
