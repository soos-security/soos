//! The look of the desktop app (GitHub #920, ADR 2026-12-25 "New Interface of the soos App").
//!
//! - DUI26: `Docs/UI_DESIGN.md` gives every colour of the new interface the value it has in
//!   `crates/gui/src/theme.rs`, and leaves none out.
//! - DUI27: the approved prototype is one page that asks nothing from the network.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;

const DESIGN: &str = "Docs/UI_DESIGN.md";
const THEME: &str = "crates/gui/src/theme.rs";
const PROTOTYPE: &str = "Docs/prototypes/desktop_interface_prototype.html";
const MAX_PROTOTYPE_BYTES: usize = 520_000;

fn read(rel: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// The texts between backticks in `cell`.
fn quoted(cell: &str) -> Vec<&str> {
    cell.split('`').skip(1).step_by(2).collect()
}

/// The colour `#RRGGBB` as the source of the theme writes it, `share` of it in percent.
fn constant(name: &str, value: &str, share: Option<u32>) -> String {
    let byte = |at: usize| u32::from_str_radix(&value[at..at + 2], 16).expect("a colour");
    let [r, g, b] = [1, 3, 5].map(byte);
    let color = match share {
        None => format!("from_rgb(0x{r:02X}, 0x{g:02X}, 0x{b:02X})"),
        Some(share) => {
            let alpha = (255 * share + 50) / 100;
            let [r, g, b] = [r, g, b].map(|c| (c * alpha + 127) / 255);
            format!("from_rgba_premultiplied({r}, {g}, {b}, {alpha})")
        }
    };
    format!("pub const {name}: Color32 = Color32::{color};")
}

/// DUI26: the page and the theme say the same colours.
#[test]
fn test_dui26_the_design_page_gives_the_colours_of_the_theme() {
    let (page, theme) = (read(DESIGN), read(THEME));
    let section = page
        .split("## 3. Colours")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("the section of the colours");
    let mut named = BTreeMap::new();
    for row in section.lines().filter(|line| line.starts_with("| `")) {
        let cells: Vec<&str> = row.split('|').collect();
        let (names, values) = (quoted(cells[1]), quoted(cells[2]));
        assert_eq!(names.len(), values.len(), "{row}");
        let share = cells[2].split(" at ").nth(1).map(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().expect("a share in percent")
        });
        for (name, value) in names.into_iter().zip(values) {
            let line = constant(name, value, share);
            assert!(theme.contains(&line), "{THEME} must hold `{line}`");
            named.insert(name, value);
        }
    }
    for name in ["BLUE", "PINK", "PALE", "INK", "FACE_LIVE", "FACE_SPOOF"] {
        assert!(named.contains_key(name), "{DESIGN} must name {name}");
    }
    let new = theme
        .split("// New interface")
        .nth(1)
        .and_then(|rest| rest.split("/// Success (live PAD").next())
        .expect("the colours of the new interface");
    let mut count = 0;
    for name in new.lines().filter_map(|line| {
        let rest = line.strip_prefix("pub const ")?;
        rest.split_once(": Color32").map(|(name, _)| name)
    }) {
        assert!(named.contains_key(name), "{DESIGN} must name {name}");
        count += 1;
    }
    assert!(count >= 16, "only {count} colours were compared");
}

/// DUI27: the prototype opens in any browser without a network, stays small, and holds nothing
/// that a public repository must not.
#[test]
fn test_dui27_the_prototype_asks_nothing_from_the_network() {
    let html = read(PROTOTYPE);
    assert!(
        html.len() <= MAX_PROTOTYPE_BYTES,
        "{PROTOTYPE} is {} bytes, above {MAX_PROTOTYPE_BYTES}",
        html.len()
    );
    let small = html.to_lowercase();
    for forbidden in [
        "http://",
        "https://",
        "<link",
        "@import",
        "fetch(",
        "xmlhttprequest",
        "websocket",
        "eventsource",
        "sendbeacon",
        "getusermedia",
        "figma",
        "<iframe",
    ] {
        assert!(
            !small.contains(forbidden),
            "{PROTOTYPE} must not contain `{forbidden}`"
        );
    }
    for needle in ["<title>", "lang=\"en\"", "prefers-reduced-motion"] {
        assert!(
            small.contains(needle),
            "{PROTOTYPE} must contain `{needle}`"
        );
    }
}
