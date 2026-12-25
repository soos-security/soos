//! Static contract of the start-up of the phone page: the curtain, first marked part of
//! `crates/remote/assets/scene.js` (GitHub #921 section 6; ADR 2026-12-25 "New Interface of the
//! Phone Page"; `Docs/UI_MOTION.md` section 14; matrix BRV8 to BRV11), and of its second part, the
//! drawings and the movements.
//!
//! Owner-approved contract migration (2026-12-25, GitHub #921 section 12). Until then this file pinned
//! `reveal.js`, the "Pinwheel Exit" of ADR 2026-12-07, which the owner replaced by the curtain.
//! The desktop app keeps that reveal and its own contracts. What each test checked before, and
//! what it checks now:
//!
//! - RBR-S1 served and embedded: the same, for `scene.js`;
//! - RBR-S2 the logo: before, the contours of `crates/brand-reveal` verbatim; now, no logo of its
//!   own at all, the one of the header (pinned by RMC-S51) is moved, so nothing can differ;
//! - RBR-S3 the timeline: before, the constants of the pinwheel; now, those of the curtain, and
//!   the length of the whole start-up;
//! - RBR-S4 classic script, one IIFE; feature detection, reduced motion and a hidden page are
//!   checked before anything is changed; setup and every frame run inside `try` (BRV9): the same;
//! - RBR-S5 before, one canvas added over the page; now, nothing is added, the decorative canvas
//!   of the markup is used; the caps of the resolution and of the backing store are the same;
//! - RBR-S6 bans: HTML injection, eval, `Date`, network, storage, cookies, inline style
//!   attributes, element ids, text, app state (BRV8, BRV11): the same for the curtain, and the
//!   same for the drawings but for one exact list of what they read and write;
//! - RBR-S7 input: window capture listeners `{ capture: true, passive: false }` for every skip
//!   event, `pointercancel` ends the swallow, modifier combinations keep their default (BRV10):
//!   the same;
//! - RBR-S8 lifetime: 12 s `setTimeout` hard cap, `MAX_STEP_S` clamp, page hide and reduce-change
//!   end it, full teardown (BRV10): the same;
//! - RBR-S9 before, the tilt of the tiles; now, the exact list of what moves, by opacity and
//!   transform only;
//! - RBR-S10 the README web captures force reduced motion: untouched;
//! - RBR-S11 bfcache-safe life cycle (no `unload`), nothing focusable, the app never inert, no
//!   text drawn (a drawing can never spoof a state), no control pressed under the curtain: the
//!   same.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::fs;
use std::path::{Path, PathBuf};

const SCENE_JS: &str = "crates/remote/assets/scene.js";
const INDEX: &str = "crates/remote/assets/index.html";
const STYLE: &str = "crates/remote/assets/style.css";
const ASSETS_RS: &str = "crates/remote/src/assets.rs";
const ROUTES_RS: &str = "crates/remote/src/routes.rs";
const GUI_REVEAL_RS: &str = "crates/gui/src/reveal.rs";
const CAPTURE_SCRIPT: &str = "scripts/capture_readme_web.sh";
const README_ASSETS_DOC: &str = "Docs/README_ASSETS.md";

/// The constants of the curtain, in seconds but for the last three (GitHub #921 section 6 and
/// annex B section 7). A pair is `[start, length]`.
const CURTAIN_CONSTANTS: [(&str, &str); 15] = [
    ("MAX_STEP_S", "0.12"),
    ("LOGO_IN", "[0.15,0.45]"),
    ("LOGO_FLIGHT", "[1.1,1.15]"),
    ("LINE_DRAWN", "[2.4,0.6]"),
    ("LIGHT_UP", "[0.2,0.95]"),
    ("LIGHT_STEP_S", "0.06"),
    ("BANDS_FALL", "[1.05,1.55]"),
    ("TILES_FROM_S", "1.85"),
    ("TILE_STEP_S", "0.15"),
    ("TEXT_LATER_S", "0.22"),
    ("FADE_S", "1.05"),
    ("REVEAL_HARD_CAP_S", "12"),
    ("LOGO_HEIGHT", "0.42"),
    ("LOGO_SCALE", "1.58"),
    ("GESTURE_END_MS", "600"),
];

/// The geometry of the cascade, the background of the desktop window cut to a phone.
const CASCADE_CONSTANTS: [(&str, &str); 5] = [
    ("VIEW_W", "1199"),
    ("VIEW_H", "1449"),
    ("STRIPS", "6"),
    ("STEPS", "24"),
    ("CENTRE_H", "2050"),
];

/// Every event the overlay swallows at window capture while it exists (spec 3.2, N3).
const SWALLOWED_EVENTS: [&str; 9] = [
    "pointerdown",
    "pointerup",
    "pointercancel",
    "click",
    "touchstart",
    "touchend",
    "keydown",
    "keyup",
    "wheel",
];

/// Everything the curtain takes from the page, by class and never by id.
const CURTAIN_SELECTORS: [&str; 5] = [
    ".cascade",
    ".brand",
    ".link-line",
    ".panel.is-open > .card",
    ".tabs",
];

/// The attributes that the drawings read, each written by `app.js` on the element drawn.
const DRAWING_ATTRIBUTES: [&str; 6] = [
    "data-state",
    "data-attempts",
    "data-volume",
    "data-ringing",
    "data-level",
    "data-minutes",
];

/// Calls that would add to or change the live document.
const ATTACH_CALLS: [&str; 6] = [
    "appendChild(",
    "insertBefore(",
    ".prepend(",
    ".append(",
    ".before(",
    ".after(",
];

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn read(rel: &str) -> String {
    let path = workspace_root().join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// `scene.js` without its comments (strings kept), so a comment can neither satisfy nor break a
/// rule.
fn code() -> String {
    strip_js_comments(&read(SCENE_JS))
}

/// The two marked parts of `scene.js`, each without its comments. Together with the few helpers
/// above the first mark and the last call, they are the whole file.
fn parts() -> (String, String) {
    let js = read(SCENE_JS);
    let marks = [
        "// --- the curtain ---",
        "// --- end of the curtain ---",
        "// --- the drawings ---",
        "// --- end of the drawings ---",
    ];
    let at: Vec<usize> = marks
        .iter()
        .map(|mark| {
            assert_eq!(js.matches(mark).count(), 1, "one mark `{mark}`");
            js.find(mark).unwrap()
        })
        .collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "the marks are in order");
    assert!(
        strip_js_comments(&js[at[1]..at[2]]).trim().is_empty(),
        "nothing between the two parts"
    );
    assert_eq!(
        strip_js_comments(&js[at[3]..])
            .split_whitespace()
            .collect::<String>(),
        "startCurtain();})();",
        "after the drawings the curtain starts, and nothing else"
    );
    (
        strip_js_comments(&js[at[0]..at[1]]),
        strip_js_comments(&js[at[2]..at[3]]),
    )
}

/// The first string of every call of `name(` in `code`, for example the attribute names of
/// `getAttribute(`.
fn first_arguments(code: &str, name: &str) -> Vec<String> {
    code.match_indices(name)
        .map(|(at, _)| {
            let open = at + name.len() - 1;
            let close = matching(code, open);
            js_string_literals(&code[open..close])
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("a literal name in `{}`", &code[at..close]))
        })
        .collect()
}

/// The text of `code` without `//` and `/* */` comments (strings kept).
fn strip_js_comments(code: &str) -> String {
    let bytes = code.as_bytes();
    let mut out = String::with_capacity(code.len());
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' | b'`' => {
                let quote = bytes[i];
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i = (i + 1).min(bytes.len());
                out.push_str(&code[start..i]);
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            _ => {}
        }
        let ch = code[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// The contents of every string literal (`"`, `'` or `` ` ``) of comment-free JavaScript.
fn js_string_literals(code: &str) -> Vec<String> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if matches!(bytes[i], b'"' | b'\'' | b'`') {
            let quote = bytes[i];
            let start = i + 1;
            i += 1;
            while i < bytes.len() && bytes[i] != quote {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            out.push(code[start..i.min(bytes.len())].to_string());
        }
        i += 1;
    }
    out
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

/// Byte offsets where `word` occurs as a whole JavaScript identifier.
fn word_positions(code: &str, word: &str) -> Vec<usize> {
    let bytes = code.as_bytes();
    code.match_indices(word)
        .map(|(at, _)| at)
        .filter(|&at| {
            let before = at == 0 || !is_ident(bytes[at - 1]);
            let end = at + word.len();
            let after = end >= bytes.len() || !is_ident(bytes[end]);
            before && after
        })
        .collect()
}

/// Index of the bracket closing the one opened at `open` (`(`, `[` or `{`), skipping strings.
fn matching(code: &str, open: usize) -> usize {
    let bytes = code.as_bytes();
    let (o, c) = match bytes[open] {
        b'(' => (b'(', b')'),
        b'[' => (b'[', b']'),
        b'{' => (b'{', b'}'),
        other => panic!("not an opening bracket: {}", other as char),
    };
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' | b'\'' | b'`' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b if b == o => depth += 1,
            b if b == c => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
        i += 1;
    }
    panic!("unbalanced bracket at {open}");
}

/// `[start, end]` byte ranges of every `try { ... }` block.
fn try_blocks(code: &str) -> Vec<(usize, usize)> {
    word_positions(code, "try")
        .into_iter()
        .filter_map(|at| {
            let rest = &code[at + 3..];
            let skip = rest.len() - rest.trim_start().len();
            let open = at + 3 + skip;
            (code.as_bytes().get(open) == Some(&b'{')).then(|| (open, matching(code, open)))
        })
        .collect()
}

/// Canonical form of a Rust or JavaScript constant value (N7): no whitespace, no numeric type
/// suffix (`_f32`, `f32`, `_usize`), numbers without trailing fractional zeros (`9.50` and
/// `9.5_f32` give `9.5`, `1752.0` gives `1752`), no trailing comma before `]`.
fn normalise_value(raw: &str) -> String {
    let compact: Vec<char> = raw.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < compact.len() {
        let c = compact[i];
        let starts_number = c.is_ascii_digit()
            && (i == 0 || !(compact[i - 1].is_ascii_alphanumeric() || compact[i - 1] == '_'));
        if starts_number {
            let mut int = String::new();
            while i < compact.len() && (compact[i].is_ascii_digit() || compact[i] == '_') {
                if compact[i] != '_' {
                    int.push(compact[i]);
                }
                i += 1;
            }
            let mut frac = String::new();
            if i < compact.len()
                && compact[i] == '.'
                && compact.get(i + 1).is_some_and(char::is_ascii_digit)
            {
                i += 1;
                while i < compact.len() && compact[i].is_ascii_digit() {
                    frac.push(compact[i]);
                    i += 1;
                }
            } else if i < compact.len()
                && compact[i] == '.'
                && !compact.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic())
            {
                // `1.` (Rust allows a bare trailing dot).
                i += 1;
            }
            // Type suffix: `_f32`, `f32`, `_usize`, `usize`, `_u32`, ...
            let rest: String = compact[i..].iter().collect();
            for suffix in [
                "_f32", "_f64", "_usize", "_u32", "_u64", "_i32", "f32", "f64", "usize", "u32",
                "u64", "i32",
            ] {
                if rest.starts_with(suffix) {
                    i += suffix.len();
                    break;
                }
            }
            let frac = frac.trim_end_matches('0');
            let int = int.trim_start_matches('0');
            let int = if int.is_empty() { "0" } else { int };
            out.push_str(int);
            if !frac.is_empty() {
                out.push('.');
                out.push_str(frac);
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out.replace(",]", "]")
}

/// The value expression of `pub const NAME: T = <value>;` in Rust source.
fn rust_const_value(src: &str, name: &str) -> String {
    let needle = format!("pub const {name}:");
    let at = src
        .find(&needle)
        .unwrap_or_else(|| panic!("Rust source declares `{needle}`"));
    let eq = at + src[at..].find('=').expect("const value");
    let end = eq + src[eq..].find(';').expect("end of const");
    src[eq + 1..end].trim().to_string()
}

/// The value expressions of every `const NAME = <value>;` of comment-free JavaScript.
fn js_const_values(code: &str, name: &str) -> Vec<String> {
    word_positions(code, "const")
        .into_iter()
        .filter_map(|at| {
            let rest = code[at + "const".len()..].trim_start();
            let after = rest.strip_prefix(name)?;
            let after_trim = after.trim_start();
            if after.is_empty() || is_ident(after.as_bytes()[0]) || !after_trim.starts_with('=') {
                return None;
            }
            let value_start = code.len() - after_trim.len() + 1;
            let end = value_start + code[value_start..].find(';').expect("`;` after a const");
            Some(code[value_start..end].trim().to_string())
        })
        .collect()
}

/// The single JavaScript `const NAME = value;` of `scene.js`, normalised.
fn js_const(code: &str, name: &str) -> String {
    let values = js_const_values(code, name);
    assert_eq!(
        values.len(),
        1,
        "scene.js declares `const {name} = ...;` exactly once"
    );
    normalise_value(&values[0])
}

/// The code with every run of white space as one space.
fn flat(code: &str) -> String {
    code.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `code` reads or writes the member `.name` (whole identifier after the dot).
fn has_member(code: &str, name: &str) -> bool {
    let bytes = code.as_bytes();
    let dotted = format!(".{name}");
    code.match_indices(&dotted).any(|(at, _)| {
        let end = at + dotted.len();
        end >= bytes.len() || !is_ident(bytes[end])
    })
}

/// Evaluates a JavaScript numeric expression made of literals, `_` separators and `*` only.
fn eval_product(expr: &str) -> f64 {
    expr.split('*')
        .map(|f| {
            let f: String = f
                .chars()
                .filter(|c| !c.is_whitespace() && *c != '_')
                .collect();
            f.parse::<f64>()
                .unwrap_or_else(|e| panic!("`{f}` is a numeric literal: {e}"))
        })
        .product()
}

// ---------------------------------------------------------------------------------------------
// RBR-S1 — served and embedded
// ---------------------------------------------------------------------------------------------

/// RBR-S1 (BRV8): `scene.js` is embedded as `AssetId::SceneJs` with the JavaScript content type
/// and routed as `GET /scene.js`; `index.html` names it only in its script tag, and `reveal.js`
/// is gone from the assets, the routes and the page.
#[test]
fn test_rbr_s1_scene_js_is_served_and_embedded() {
    let js = read(SCENE_JS);
    assert!(!js.trim().is_empty(), "scene.js is not empty");
    let assets = read(ASSETS_RS);
    let arm = assets
        .find("AssetId::SceneJs => Asset {")
        .expect("assets.rs maps AssetId::SceneJs");
    let arm_end = arm + assets[arm..].find('}').expect("end of the arm");
    let arm = &assets[arm..arm_end];
    assert!(
        arm.contains("include_bytes!(\"../assets/scene.js\")"),
        "AssetId::SceneJs embeds assets/scene.js"
    );
    assert!(
        arm.contains("\"text/javascript; charset=utf-8\""),
        "AssetId::SceneJs is served as text/javascript"
    );
    let routes = read(ROUTES_RS);
    let at = routes
        .find("\"/scene.js\"")
        .expect("routes.rs routes /scene.js");
    let line_end = at + routes[at..].find('\n').unwrap_or(routes.len() - at);
    assert!(
        routes[at..line_end].contains("AssetId::SceneJs"),
        "\"/scene.js\" maps to AssetId::SceneJs on the same line"
    );
    let html = read(INDEX);
    assert_eq!(
        html.matches("scene").count(),
        1,
        "index.html names the scene only in its script tag"
    );
    for (rel, text) in [
        (ASSETS_RS, assets.as_str()),
        (ROUTES_RS, routes.as_str()),
        (INDEX, html.as_str()),
        (STYLE, &read(STYLE)),
    ] {
        let lower = text.to_ascii_lowercase();
        assert!(
            !lower.contains("reveal.js") && !lower.contains("revealjs"),
            "{rel} no longer names reveal.js"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// RBR-S2 — one logo
// ---------------------------------------------------------------------------------------------

/// RBR-S2: the logo of the start-up is the logo of the header, moved. `scene.js` holds no path
/// data and draws no letter, so the mark of the page and the mark of the start-up cannot differ.
#[test]
fn test_rbr_s2_the_curtain_moves_the_logo_of_the_header() {
    let (curtain, _) = parts();
    assert!(
        curtain.contains("const logo = document.querySelector(\".brand\");"),
        "the curtain takes the logo of the header"
    );
    assert!(
        read(INDEX).contains("<h1 class=\"brand\">"),
        "`.brand` is the title that holds the wordmark (RMC-S51)"
    );
    let code = code();
    assert!(!code.contains("Path2D"), "scene.js carries no path data");
    for literal in js_string_literals(&code) {
        assert!(
            !(literal.starts_with('M') && literal.ends_with('Z')),
            "scene.js carries no contour: {literal}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// RBR-S3 — constants
// ---------------------------------------------------------------------------------------------

/// The number of a normalised constant.
fn number(code: &str, name: &str) -> f64 {
    js_const(code, name)
        .parse()
        .unwrap_or_else(|e| panic!("{name} is a number: {e}"))
}

/// RBR-S3: every constant of the curtain and of the cascade is declared once in `scene.js` with
/// the approved value and used; the hard cap is the one of `soos-gui`; the start-up lasts 3.5 s
/// with the three tiles of the PC page.
#[test]
fn test_rbr_s3_constants_are_the_approved_values() {
    let (curtain, _) = parts();
    for (name, value) in CURTAIN_CONSTANTS.iter().chain(&CASCADE_CONSTANTS) {
        assert_eq!(js_const(&curtain, name), *value, "scene.js `const {name}`");
        assert!(
            word_positions(&curtain, name).len() >= 2,
            "{name} is declared and used"
        );
    }
    assert_eq!(
        js_const(&curtain, "REVEAL_HARD_CAP_S"),
        normalise_value(&rust_const_value(&read(GUI_REVEAL_RS), "REVEAL_HARD_CAP_S")),
        "the same hard cap as the desktop app"
    );
    // The last thing to arrive is the tab bar, one step after the last tile.
    let step = number(&curtain, "TILE_STEP_S");
    let end = number(&curtain, "TILES_FROM_S") + 3.0 * step + number(&curtain, "FADE_S") + step;
    assert!((end - 3.5).abs() < 1e-9, "the start-up lasts 3.5 s: {end}");
    assert!(curtain.contains("return at + FADE_S + TILE_STEP_S;"));
    // Guard the normaliser against a vacuous comparison.
    assert_eq!(normalise_value("[ 0.150, 1.0,\n]"), "[0.15,1]");
}

// ---------------------------------------------------------------------------------------------
// RBR-S4 — classic script, early returns, try
// ---------------------------------------------------------------------------------------------

/// RBR-S4 (BRV9): a classic script made of one IIFE (no module syntax); before the curtain
/// changes anything it returns when reduced motion is asked for, when the page is hidden, or when
/// the 2D context, `requestAnimationFrame` or the animations of the page are missing; the setup
/// and every animation frame run inside a `try` block whose `catch` removes the curtain.
#[test]
fn test_rbr_s4_classic_iife_early_returns_and_try() {
    let code = code();
    let body = code.trim();
    let body = body
        .strip_prefix("\"use strict\";")
        .or_else(|| body.strip_prefix("'use strict';"))
        .unwrap_or(body)
        .trim_start();
    assert!(
        body.starts_with("(() => {") || body.starts_with("(function () {"),
        "scene.js is one IIFE: `(() => {{` or `(function () {{`"
    );
    assert!(
        body.ends_with("})();"),
        "scene.js ends its single IIFE with `}})();`"
    );
    let open = body.find('{').unwrap();
    assert_eq!(
        matching(body, open),
        body.len() - "})();".len(),
        "the IIFE spans the whole file (no statement outside it)"
    );
    for line in code.lines().map(str::trim_start) {
        assert!(
            !line.starts_with("import ") && !line.starts_with("export "),
            "no module syntax: {line}"
        );
    }

    let (curtain, _) = parts();
    let start = curtain
        .find("function startCurtain() {")
        .expect("startCurtain");
    let end = matching(&curtain, start + "function startCurtain() ".len());
    let start_body = &curtain[start..end];
    let first_change = start_body
        .find("done = false;")
        .expect("the curtain starts here");
    let before = &start_body[..first_change];
    for needle in [
        "reduceQuery.matches",
        "document.visibilityState === \"hidden\"",
        "typeof requestAnimationFrame !== \"function\"",
        "typeof root.animate !== \"function\"",
        "getContext(\"2d\") === null",
        "return;",
    ] {
        assert!(
            before.contains(needle),
            "`{needle}` is checked before anything is changed (early return)"
        );
    }
    assert!(
        code.contains(
            "const reduceQuery = window.matchMedia(\"(prefers-reduced-motion: reduce)\");"
        ),
        "reduceQuery is the wish of the person"
    );
    for change in [
        "setAttribute(",
        "addEventListener(",
        "setTimeout(",
        "requestAnimationFrame(",
    ] {
        assert!(!before.contains(change), "no `{change}` before the checks");
        let at = start_body
            .find(change)
            .unwrap_or_else(|| panic!("startCurtain calls `{change}`"));
        assert!(
            try_blocks(start_body)
                .iter()
                .any(|&(s, e)| s < at && at < e),
            "`{change}` runs inside `try`"
        );
    }
    assert!(
        flat(&start_body[first_change..]).ends_with("} catch (error) { teardown(); }"),
        "a failed setup removes the curtain"
    );

    // The frame callback of the curtain runs its body inside `try`.
    assert!(curtain.contains("raf = requestAnimationFrame(frame);"));
    let def = curtain.find("function frame(now) {").expect("frame");
    let brace = def + "function frame(now) ".len();
    let frame = &curtain[brace..=matching(&curtain, brace)];
    let blocks = try_blocks(frame);
    assert_eq!(blocks.len(), 1, "one try in the frame");
    assert_eq!(
        flat(&frame[..blocks[0].0]),
        "{ raf = 0; try",
        "nothing but the reset of the handle before `try`"
    );
    assert_eq!(
        flat(&frame[blocks[0].1..]),
        "} catch (error) { teardown(); } }",
        "a failed frame removes the curtain"
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S5 — the canvas
// ---------------------------------------------------------------------------------------------

/// RBR-S5 (BRV11): the curtain adds nothing to the page. It draws in the decorative canvas of
/// the markup, `aria-hidden` and without an id; the only element created is a canvas that is
/// never attached and only tells whether the browser can draw. The resolution is capped at 2 and
/// the backing store at about 4 MP for every canvas; canvas rendering, no SVG.
#[test]
fn test_rbr_s5_the_decorative_canvas_and_its_caps() {
    let code = code();
    assert_eq!(
        code.matches("createElement(").count(),
        1,
        "scene.js creates exactly one element"
    );
    assert!(
        code.contains("document.createElement(\"canvas\").getContext(\"2d\") === null"),
        "the one element is a <canvas> that is only asked for its context"
    );
    for call in ATTACH_CALLS {
        assert!(!code.contains(call), "nothing is attached: `{call}`");
    }
    for forbidden in [
        "createElementNS",
        "<svg",
        "<canvas",
        "ownerSVGElement",
        "cloneNode",
        "replaceChildren",
        ".className",
    ] {
        assert!(!code.contains(forbidden), "no markup: `{forbidden}`");
    }
    let html = read(INDEX);
    assert!(
        html.contains("<canvas class=\"cascade\" aria-hidden=\"true\"></canvas>"),
        "the canvas of the cascade is decorative and has no id"
    );
    for needle in [
        "devicePixelRatio",
        "(prefers-color-scheme: dark)",
        "createLinearGradient(",
        "getBoundingClientRect(",
    ] {
        assert!(code.contains(needle), "scene.js: `{needle}`");
    }
    assert_eq!(js_const(&code, "MAX_DPR"), "2", "resolution capped at 2");
    let pixels = eval_product(&js_const_values(&code, "MAX_BACKING_PIXELS")[0]);
    assert!(
        (3_500_000.0..=4_500_000.0).contains(&pixels),
        "backing store capped at about 4 MP, got {pixels}"
    );
    // One place sizes every canvas, and both caps are in it.
    let fit = code.find("function fit(canvas) {").expect("fit");
    let fit_end = matching(&code, fit + "function fit(canvas) ".len());
    let body = &code[fit..fit_end];
    assert!(body.contains(
        "Math.min(MAX_DPR, window.devicePixelRatio || 1, Math.sqrt(MAX_BACKING_PIXELS / size))"
    ));
    for write in ["canvas.width = ", "canvas.height = "] {
        assert_eq!(code.matches(write).count(), 1, "one `{write}`");
        assert!(body.contains(write), "`{write}` is in fit()");
    }
}

// ---------------------------------------------------------------------------------------------
// RBR-S6 — bans
// ---------------------------------------------------------------------------------------------

/// RBR-S6 (BRV8, BRV11): in the whole file no HTML injection or eval, no `Date`, no network, no
/// storage or cookies, no inline style attribute or `cssText`, no element id, no text, no action
/// on a control. The curtain reads no state of the app at all. The drawings read the exact list
/// [`DRAWING_ATTRIBUTES`] and write three custom properties, each on the element it sizes.
#[test]
fn test_rbr_s6_no_html_eval_date_network_storage_style_id_or_app_state() {
    let code = code();
    let (curtain, drawings) = parts();
    for forbidden in [
        // RMC-S8
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "eval(",
        "new Function",
        "setTimeout(\"",
        "setTimeout('",
        "setInterval(",
        // network (F8)
        "fetch(",
        "XMLHttpRequest",
        "EventSource",
        "WebSocket",
        "sendBeacon",
        "import(",
        "importScripts",
        "http://",
        "https://",
        "ws://",
        "blob:",
        "data:",
        "serviceWorker",
        // storage and cookies (PTR-S1, PTR-S4)
        "localStorage",
        "sessionStorage",
        "indexedDB",
        "IDBFactory",
        "openDatabase",
        "cookie",
        "cookieStore",
        "CacheStorage",
        "caches.",
        "navigator.",
        // inline style attribute (CSP `style-src 'self'`, F12)
        "setAttribute(\"style\"",
        "setAttribute('style'",
        "cssText",
        "insertRule",
        "adoptedStyleSheets",
        "CSSStyleSheet",
        "createElement(\"style\"",
        "createElement('style'",
        // element ids
        ".id =",
        ".id=",
        "getElementById",
        "setAttribute(\"id\"",
        "setAttribute('id'",
        // app state and controls (F8, BRV11)
        "textContent",
        "innerText",
        "nodeValue",
        "dataset",
        ".focus(",
        ".blur(",
        ".click(",
        "dispatchEvent",
        "history.",
        "globalThis",
        "classList.add",
        "classList.remove",
        "classList.toggle",
        "classList.replace",
    ] {
        assert!(
            !code.contains(forbidden),
            "scene.js must not contain `{forbidden}`"
        );
    }
    for member in ["hidden", "disabled", "value", "checked", "id"] {
        assert!(
            !has_member(&code, member),
            "scene.js never reads or writes `.{member}` (app state, element ids)"
        );
    }
    for word in ["location", "Function", "Date", "performance"] {
        assert!(
            word_positions(&code, word).is_empty(),
            "scene.js never uses `{word}`"
        );
    }
    for literal in js_string_literals(&code) {
        if literal.contains('#') {
            let hex = literal.strip_prefix('#').unwrap_or("");
            assert!(
                (3..=8).contains(&hex.len()) && hex.bytes().all(|b| b.is_ascii_hexdigit()),
                "a string with `#` is a colour, never an id selector: {literal}"
            );
        }
    }

    // The curtain: no state, one attribute of its own on the root.
    for forbidden in [
        "getAttribute(",
        "classList",
        "data-state",
        "window.soos",
        ".style",
    ] {
        assert!(
            !curtain.contains(forbidden),
            "the curtain must not contain `{forbidden}`"
        );
    }
    for name in first_arguments(&code, "setAttribute(") {
        assert_eq!(name, "data-curtain", "the only attribute written");
    }
    assert_eq!(
        first_arguments(&code, "removeAttribute("),
        ["data-curtain"],
        "and removed once"
    );
    assert!(
        !drawings.contains("setAttribute(") && !drawings.contains("removeAttribute("),
        "the drawings write no attribute"
    );

    // The drawings: the exact lists.
    let mut read_names = first_arguments(&drawings, "getAttribute(");
    read_names.sort();
    read_names.dedup();
    let mut expected: Vec<String> = DRAWING_ATTRIBUTES
        .iter()
        .map(|a| (*a).to_string())
        .collect();
    expected.sort();
    assert_eq!(read_names, expected, "the attributes the drawings read");
    assert_eq!(
        first_arguments(&drawings, "setProperty("),
        ["--level", "--grow", "--screen-radius"],
        "the custom properties the drawings write"
    );
    assert_eq!(
        code.matches(".style").count(),
        3,
        "a style is written by these three setProperty calls only"
    );
    assert_eq!(
        first_arguments(&drawings, "classList.contains("),
        ["cascade", "reach-arcs"],
        "a canvas is told from another by its class"
    );
    assert_eq!(
        word_positions(&code, "soosScene").len(),
        1,
        "one door for app.js"
    );
    assert!(
        flat(&drawings).contains(
            "window.soosScene = Object.freeze({ refresh: refresh, change: change, fold: fold, \
             sheetIn: sheetIn, sheetOut: sheetOut, corner: corner, endCurtain: teardown, \
             afterCurtain: afterCurtain, });"
        ),
        "the door is frozen and has these eight functions"
    );
    // At rest nothing runs: the loop of the drawings asks for a frame only while one moves.
    assert_eq!(
        drawings.matches("requestAnimationFrame(drawFrame)").count(),
        2
    );
    assert_eq!(drawings.matches("requestAnimationFrame(").count(), 2);
    assert!(
        flat(&drawings)
            .contains("if (moving.size > 0) { drawRaf = requestAnimationFrame(drawFrame); }"),
        "the loop sleeps when nothing moves"
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S7 — input
// ---------------------------------------------------------------------------------------------

/// RBR-S7 (BRV10, spec 3.2, F2, F13, N2, N3): window capture listeners registered with
/// `{ capture: true, passive: false }` for every skip and follow-up event, `preventDefault()`
/// and `stopImmediatePropagation()`; `pointercancel` ends the swallow; a keydown that carries
/// Ctrl, Meta or Alt keeps its default; bare modifiers do not skip.
#[test]
fn test_rbr_s7_capture_listeners_swallow_and_skip() {
    let (code, _) = parts();
    for event in SWALLOWED_EVENTS {
        assert!(
            code.contains(&format!("\"{event}\"")) || code.contains(&format!("'{event}'")),
            "scene.js handles `{event}`"
        );
    }
    let flat = flat(&code);
    assert!(
        flat.contains("capture: true, passive: false")
            || flat.contains("passive: false, capture: true"),
        "listeners are registered with {{ capture: true, passive: false }} (N2)"
    );
    for needle in [
        "window.addEventListener(",
        "window.removeEventListener(",
        "preventDefault()",
        "stopImmediatePropagation()",
        "ctrlKey",
        "metaKey",
        "altKey",
        "\"Shift\"",
        "\"Control\"",
        "\"Alt\"",
        "\"Meta\"",
    ] {
        let alt = needle.replace('"', "'");
        assert!(
            code.contains(needle) || code.contains(&alt),
            "scene.js: `{needle}`"
        );
    }
    // Never a passive or bubble-phase registration of a swallowed event.
    for forbidden in ["passive: true", "capture: false"] {
        assert!(!flat.contains(forbidden), "no `{forbidden}` listener");
    }
    for call in ["addEventListener", "removeEventListener"] {
        assert_eq!(
            flat.matches(&format!("window.{call}(type, onInput, LISTEN);"))
                .count(),
            1,
            "every swallowed event goes through `{call}` with the same options"
        );
    }
    assert!(
        flat.contains(
            "const SWALLOWED = [\"pointerdown\", \"pointerup\", \"pointercancel\", \"click\", \
             \"touchstart\", \"touchend\", \"keydown\", \"keyup\", \"wheel\"];"
        ),
        "the exact list of the swallowed events"
    );
    assert!(
        word_positions(&code, "GESTURE_END_MS").len() >= 2,
        "the 600 ms gesture bound is used"
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S8 — lifetime
// ---------------------------------------------------------------------------------------------

/// RBR-S8 (BRV10): a `setTimeout` of `REVEAL_HARD_CAP_S * 1000` removes everything even if the
/// frames stall; every frame step is clamped with `Math.min(..., MAX_STEP_S)`, so a slow phone
/// ends later and is never cut; `visibilitychange`, `pagehide` and a `change` of the
/// reduced-motion query end it; the teardown is idempotent, cancels the frame, the timers and
/// the animations, and removes the listeners and the attribute that hides the page.
#[test]
fn test_rbr_s8_hard_cap_step_clamp_and_teardown() {
    let (code, _) = parts();
    let flat_code = flat(&code);
    assert!(
        flat_code.contains("capTimer = setTimeout(teardown, REVEAL_HARD_CAP_S * 1000);"),
        "the hard cap is setTimeout(teardown, REVEAL_HARD_CAP_S * 1000)"
    );
    assert!(
        code.match_indices("Math.min(").any(|(at, _)| {
            let open = at + "Math.min".len();
            let close = matching(&code, open);
            code[open..close].contains("MAX_STEP_S")
        }),
        "the per-frame step is clamped with Math.min(..., MAX_STEP_S) (N4(b))"
    );
    let at = code.find("function teardown() {").expect("teardown");
    let teardown = flat(&code[at..=matching(&code, at + "function teardown() ".len())]);
    assert!(
        teardown.starts_with(
            "function teardown() { if (done) { return; } done = true; skip(); \
             clearTimeout(capTimer); clearTimeout(gestureTimer);"
        ),
        "idempotent, then the frame, the animations and the timers"
    );
    for needle in [
        "window.removeEventListener(type, onInput, LISTEN);",
        "window.removeEventListener(\"pagehide\", teardown);",
        "document.removeEventListener(\"visibilitychange\", onVisibility);",
        "reduceQuery.removeEventListener(\"change\", teardown);",
        "root.removeAttribute(\"data-curtain\");",
    ] {
        assert!(teardown.contains(needle), "teardown: `{needle}`");
    }
    for needle in [
        "window.addEventListener(\"pagehide\", teardown);",
        "document.addEventListener(\"visibilitychange\", onVisibility);",
        "reduceQuery.addEventListener(\"change\", teardown);",
        "function onVisibility() { if (document.visibilityState === \"hidden\") { teardown(); } }",
    ] {
        assert!(flat_code.contains(needle), "the curtain: `{needle}`");
    }
    let at = code.find("function skip() {").expect("skip");
    let skip = flat(&code[at..=matching(&code, at + "function skip() ".len())]);
    for needle in [
        "cancelAnimationFrame(raf);",
        "animations.splice(0).forEach((animation) => { animation.cancel(); });",
        "root.setAttribute(\"data-curtain\", \"over\");",
        "drawBackground();",
    ] {
        assert!(skip.contains(needle), "skip: `{needle}`");
    }
    // What waits for the end (the tour) runs once every listener is gone, so the gesture that
    // skipped the curtain cannot reach it.
    let scene = flat(&self::code());
    assert!(scene.contains(
        "function afterCurtain(next) { if (done) { next(); } else { waiting.push(next); } }"
    ));
    assert!(
        teardown.ends_with("waiting.splice(0).forEach((next) => { next(); }); }"),
        "the last act of the teardown: {teardown}"
    );
    // A phone without memory left for a canvas: drawing the background fails, the end does not.
    let at = code
        .find("function drawBackground() {")
        .expect("drawBackground");
    let background = flat(&code[at..=matching(&code, at + "function drawBackground() ".len())]);
    assert!(
        background.contains("try { if (canvas !== null && fit(canvas)) { drawCascade(canvas, 1, () => 1); } } catch (error) { }"),
        "skip() cannot fail on the drawing: {background}"
    );
    assert!(
        !code.contains("\"pageshow\"") && !code.contains("'pageshow'"),
        "no replay on a bfcache restore (N4(d))"
    );
    // The page is hidden by these words of the attribute only: after `over`, or without it, it
    // is whole.
    let css: String = read(STYLE);
    let hiding: Vec<&str> = css
        .lines()
        .filter(|l| l.contains("[data-curtain"))
        .map(str::trim)
        .collect();
    assert_eq!(
        hiding,
        [
            "html[data-curtain] body > * {",
            "html[data-curtain=\"shut\"] .band,",
            "html[data-curtain=\"shut\"] .page,",
            "html[data-curtain=\"shut\"] .tabs,",
            "html[data-curtain=\"up\"] .page,",
            "html[data-curtain=\"up\"] .tabs {",
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S9 — what moves
// ---------------------------------------------------------------------------------------------

/// RBR-S9 (BRV11): the curtain takes the exact list [`CURTAIN_SELECTORS`] and animates opacity
/// and transform only, on the logo, the line under it, the tiles of the open page (their glass,
/// then what they carry) and the tab bar; one clock drives every animation; nothing that would
/// contain or clip the camera picture is written.
#[test]
fn test_rbr_s9_the_exact_list_of_what_moves() {
    let (curtain, _) = parts();
    let mut taken: Vec<String> = first_arguments(&curtain, "querySelector(");
    taken.extend(first_arguments(&curtain, "querySelectorAll("));
    taken.sort();
    taken.dedup();
    let mut expected: Vec<String> = CURTAIN_SELECTORS.iter().map(|a| (*a).to_string()).collect();
    expected.sort();
    assert_eq!(taken, expected, "what the curtain takes from the page");

    assert_eq!(
        curtain.matches(".animate(").count(),
        1,
        "one call, in play()"
    );
    let targets: Vec<&str> = curtain
        .match_indices("play(")
        .filter(|(at, _)| !curtain[..*at].ends_with("function "))
        .map(|(at, _)| {
            let rest = &curtain[at + "play(".len()..];
            &rest[..rest.find(',').unwrap()]
        })
        .collect();
    assert_eq!(targets, ["logo", "logo", "line", "tile", "child", "bar"]);
    for property in ["opacity", "transform"] {
        assert!(curtain.contains(&format!("{{ {property}: ")), "{property}");
    }
    for forbidden in [
        "perspective",
        "transformStyle",
        "transform-style",
        "willChange",
        "will-change",
        "filter:",
        "clipPath",
        "rotate",
        "skew",
        "matrix",
        "height:",
        "width:",
        "inset:",
    ] {
        assert!(
            !curtain.contains(forbidden),
            "the curtain must not use `{forbidden}`"
        );
    }
    assert!(
        curtain.contains("animation.pause();")
            && curtain.contains("animation.currentTime = clock * 1000;"),
        "one clock drives every animation"
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S10 — README captures
// ---------------------------------------------------------------------------------------------

/// RBR-S10 (spec 3.6, F7, N6): both Chrome runs of `capture_readme_web.sh` share the `flags`
/// array, which forces reduced motion, so a README web capture never contains the reveal; the
/// flag is documented in `Docs/README_ASSETS.md`.
#[test]
fn test_rbr_s10_readme_web_captures_force_reduced_motion() {
    let script = read(CAPTURE_SCRIPT);
    let at = script
        .find("flags=(--headless=new")
        .expect("the shared flags array");
    let end = at + script[at..].find(')').expect("end of the flags array");
    assert!(
        script[at..end].contains("--force-prefers-reduced-motion"),
        "the shared Chrome flags force prefers-reduced-motion"
    );
    assert_eq!(
        script.matches("\"${flags[@]}\"").count(),
        2,
        "both Chrome runs use the shared flags"
    );
    assert!(
        read(README_ASSETS_DOC).contains("--force-prefers-reduced-motion"),
        "Docs/README_ASSETS.md documents the reduced-motion flag of the web captures"
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S11 — auditor constraints (AI/auditor_constraints_brand_reveal_web.md)
// ---------------------------------------------------------------------------------------------

/// RBR-S11 (auditor W14, W15, W17, W19): no `unload` or `beforeunload` listener (it would keep
/// the page out of the back/forward cache; `pagehide` ends the curtain); nothing is made
/// focusable, editable or given a role and the app is never made `inert` (focus is never trapped,
/// screen readers keep the app); no drawing holds a word, so none can show a lock state of its
/// own; while the curtain is there no control of the page is the hit target of a press, so none
/// is pressed, focused or activated through it.
#[test]
fn test_rbr_s11_bfcache_safe_never_focusable_no_text_and_never_a_press_through() {
    let code = code();
    for forbidden in [
        "\"unload\"",
        "'unload'",
        "\"beforeunload\"",
        "'beforeunload'",
        "onunload",
        "onbeforeunload",
        "tabindex",
        "tabIndex",
        "autofocus",
        "contentEditable",
        "contenteditable",
        "\"role\"",
        "'role'",
        "inert",
        "fillText",
        "strokeText",
        "measureText",
    ] {
        assert!(
            !code.contains(forbidden),
            "scene.js must not contain `{forbidden}`"
        );
    }
    assert!(
        !code.contains("pointerEvents") && !code.contains("pointer-events"),
        "scene.js never changes what a press reaches"
    );
    assert!(
        flat(&read(STYLE)).contains("html[data-curtain] body > * { pointer-events: none; }"),
        "no control is reached by a press while the curtain is there"
    );
}
