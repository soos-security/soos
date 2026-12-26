//! The SOOS logo is one welded shape everywhere (owner decision of 2026-12-26, spec
//! `AI/architect_spec_logo_single_shape.md`, rows LOG1–LOG3).
//!
//! Shapes laid edge to edge show a thin line at every joint, so each copy of the wordmark is one
//! path on the 512 x 64 grid and each icon has no two shapes that share an edge.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

/// The wordmark: one outline and the two spikes of the star between the O, view box 512 x 64.
pub(crate) const WORDMARK_PATH: &str = "M8 0H128V16C128 7.163 135.163 0 144 0H240C248.837 0 256 7.163 256 16C256 7.163 263.163 0 272 0H368C376.837 0 384 7.163 384 16H272V40C272 44.418 275.582 48 280 48H360C364.418 48 368 44.418 368 40V32H400V48H453.836C457.417 48 458.295 43.016 454.93 41.792L384 16V8C384 3.582 387.582 0 392 0H512V32H496V16H442.164C438.583 16 437.705 20.984 441.07 22.208L512 48V56C512 60.418 508.418 64 504 64H384V48C384 56.837 376.837 64 368 64H272C263.163 64 256 56.837 256 48C256 56.837 248.837 64 240 64H144C135.163 64 128 56.837 128 48H240V24C240 19.582 236.418 16 232 16H152C147.582 16 144 19.582 144 24V32H112V16H58.164C54.583 16 53.705 20.984 57.07 22.208L128 48V56C128 60.418 124.418 64 120 64H0V32H16V48H69.836C73.417 48 74.295 43.016 70.93 41.792L0 16V8C0 3.582 3.582 0 8 0ZM256 32H240C248.837 32 256 39.163 256 48ZM256 32H272C263.163 32 256 24.837 256 16Z";

/// The Android mark: the square with the two spikes cut out by the nonzero rule.
const ANDROID_PATH: &str = "M0 0H508V508H0ZM254 0V254H508C367.72 254 254 140.28 254 0ZM0 254C140.28 254 254 367.72 254 508V254H0Z";

/// The two star spikes (`STAR_SPIKES` of `brand.rs`).
pub(crate) const STAR_SPIKE_PATHS: [&str; 2] = [
    "M254 0C254 140.28 367.72 254 508 254L254 254Z",
    "M0 254C140.28 254 254 367.72 254 508V254H0Z",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The commands of an SVG path as `(letter, numbers)`.
fn commands(path: &str) -> Vec<(char, Vec<f64>)> {
    let mut out: Vec<(char, Vec<f64>)> = Vec::new();
    for part in path.split_inclusive(|c: char| c.is_ascii_alphabetic()) {
        let (numbers, letter) = part.split_at(part.len() - 1);
        if let Some(last) = out.last_mut() {
            last.1 = numbers
                .split_whitespace()
                .map(|n| n.parse().expect("number"))
                .collect();
        }
        out.push((letter.chars().next().expect("letter"), Vec::new()));
    }
    out
}

/// The commands of a Rust `[Cmd]` literal (`M(8.0, 0.0), H(128.0), ..., Z`), comments removed.
fn rust_commands(source: &str) -> Vec<(char, Vec<f64>)> {
    let code: String = source
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = Vec::new();
    let mut rest = code.as_str();
    while let Some(at) = rest.find(|c| "MLHVCZ".contains(c)) {
        let letter = rest[at..].chars().next().expect("letter");
        rest = &rest[at + 1..];
        let mut numbers = Vec::new();
        if letter != 'Z' {
            let open = rest.find('(').expect("(");
            let close = rest.find(')').expect(")");
            numbers = rest[open + 1..close]
                .split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(|n| n.parse().expect("number"))
                .collect();
            rest = &rest[close + 1..];
        }
        out.push((letter, numbers));
    }
    out
}

/// LOG1: one shape on the 512 x 64 grid, the same in the app, the web page and the prototype.
#[test]
fn test_log1_the_wordmark_is_one_shape_everywhere() {
    let brand = read("crates/gui/src/brand.rs");
    assert!(brand.contains("pub const WORDMARK_VIEWBOX: Vec2 = Vec2::new(512.0, 64.0);"));
    let from = brand
        .find("pub const WORDMARK: [&[Cmd]; 1] = [&[")
        .expect("WORDMARK is one shape");
    let body = &brand[from..];
    let body = &body[body.find("= [&[").unwrap() + 5..body.find("]];").expect("end")];
    assert_eq!(rust_commands(body), commands(WORDMARK_PATH));

    for (file, copies) in [
        ("crates/remote/assets/index.html", 1),
        ("Docs/prototypes/ui_motion_prototype.html", 3),
    ] {
        let html = read(file);
        assert_eq!(
            html.matches(r#"viewBox="0 0 512 64""#).count(),
            copies,
            "{file}"
        );
        assert_eq!(html.matches(WORDMARK_PATH).count(), copies, "{file}");
    }

    // Every straight edge of the outline lies on the grid: only the slanted strokes of the S have
    // an end between two units.
    let slanted = [58.164, 69.836, 442.164, 453.836];
    for (letter, numbers) in commands(WORDMARK_PATH) {
        if matches!(letter, 'H' | 'V') {
            let n = numbers[0];
            assert!(n % 8.0 == 0.0 || slanted.contains(&n), "{letter}{n}");
        }
    }
}

/// LOG2: no file of the product still draws the edge-to-edge shapes or the stretched copy.
#[test]
fn test_log2_the_old_shapes_are_gone() {
    for file in [
        "crates/gui/src/brand.rs",
        "crates/gui/src/app.rs",
        "crates/remote/assets/index.html",
        "crates/remote/assets/icon.svg",
        "packaging/desktop/io.github.soos_security.soos.svg",
        "android/app/src/main/res/drawable/ic_launcher_foreground.xml",
        "android/app/src/main/res/drawable/ic_launcher_monochrome.xml",
        "Docs/prototypes/ui_motion_prototype.html",
    ] {
        let text = read(file);
        for old in [
            "0 0 514 64",
            "514.0",
            "128.5",
            "M0 0H254V254H0V0Z",
            "M254 254H508V508H254V254Z",
            "508H0V254Z",
            "M254 0L508 0V254",
        ] {
            assert!(!text.contains(old), "{file} still has `{old}`");
        }
    }
}

/// LOG3: the icons are the blue square with the star on top; Android has one shape with the star
/// cut out.
#[test]
fn test_log3_the_icons_have_no_joint() {
    let icon = read("crates/remote/assets/icon.svg");
    assert_eq!(
        icon,
        read("packaging/desktop/io.github.soos_security.soos.svg"),
        "the web icon and the desktop icon are the same drawing"
    );
    let square = icon
        .find(r##"<rect width="508" height="508" fill="#0047BB"/>"##)
        .expect("blue square");
    let mut last = square;
    for spike in STAR_SPIKE_PATHS {
        let at = icon
            .find(&format!(r##"<path d="{spike}" fill="#EDF1FF"/>"##))
            .expect("pale spike");
        assert!(at > last, "the star is drawn on top of the square");
        last = at;
    }
    assert_eq!(icon.matches("<path").count(), 2);
    assert_eq!(icon.matches("<rect").count(), 1);

    for (file, color) in [
        ("ic_launcher_foreground.xml", "@color/soos_blue"),
        ("ic_launcher_monochrome.xml", "@color/soos_ink"),
    ] {
        let xml = read(&format!("android/app/src/main/res/drawable/{file}"));
        assert_eq!(xml.matches("<path").count(), 1, "{file}");
        assert!(xml.contains(&format!(
            r#"<path android:fillColor="{color}" android:pathData="{ANDROID_PATH}" />"#
        )));
    }
}
