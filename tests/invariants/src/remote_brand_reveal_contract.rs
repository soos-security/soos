//! Static contract of the web start-up brand reveal `crates/remote/assets/reveal.js` (GitHub #709
//! PR 3; ADR 2026-12-07 "Start-Up Brand Reveal (V17 "Pinwheel Exit") in soos-gui and the
//! soos-remote Web App"; `Docs/UI_MOTION.md` section 12; architect spec
//! `AI/architect_spec_brand_reveal.md` section 3, revision 2, and the binding notes N1–N7 of the
//! round 2 section of `AI/plan_evaluator_report.md`; matrix BRV8–BRV11; tester contract
//! `AI/tester_contract_brand_reveal_web.md`).
//!
//! - RBR-S1 served and embedded: `AssetId::RevealJs`, `GET /reveal.js`, JavaScript content type;
//!   `style.css` and `index.html` gain nothing but the script tag (BRV8);
//! - RBR-S2 the V17 contours of `crates/brand-reveal` appear verbatim (N7) (owner decision 4);
//! - RBR-S3 the timeline and geometry constants of `crates/brand-reveal` and the hard cap of
//!   `soos-gui` appear as `const NAME = value;` with the same normalised value (N7);
//! - RBR-S4 classic script, one IIFE; feature detection, reduced motion and a hidden page are
//!   checked before the overlay is attached; setup and every frame run inside `try` (BRV9, N4);
//! - RBR-S5 one canvas only, class `brand-reveal`, `aria-hidden`, no id, CSSOM-only styling,
//!   fixed above the camera stage, splash colours of the theme, DPR and backing-store caps (BRV11);
//! - RBR-S6 bans: HTML injection, eval, `Date`, network, storage, cookies, inline style
//!   attributes, element ids, app-state access (BRV8, BRV11, migrations 3.7 RMC-S8 and PTR-S4);
//! - RBR-S7 input: window capture listeners `{ capture: true, passive: false }` for every skip
//!   event, `pointercancel` ends the swallow, modifier combinations keep their default (BRV10, N2, N3);
//! - RBR-S8 lifetime: 12 s `setTimeout` hard cap, `MAX_STEP_S` clamp, page hide and reduce-change
//!   skip, full teardown (BRV10, N3, N4);
//! - RBR-S9 step 12 per-block perspective about the viewport centre on the exact N1 block list,
//!   no ancestor perspective; step 13 drawn from live rectangles (BRV11, N1);
//! - RBR-S10 the README web captures force reduced motion (3.6, N6);
//! - RBR-S11 (auditor W14, W15, W17, W19) bfcache-safe life cycle (no `unload`), the canvas is
//!   never focusable or editable, the app is never made inert, the canvas draws no text (it can
//!   never spoof a state) and stays the hit target until it is removed (no `pointer-events`).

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

const REVEAL_JS: &str = "crates/remote/assets/reveal.js";
const INDEX: &str = "crates/remote/assets/index.html";
const STYLE: &str = "crates/remote/assets/style.css";
const ASSETS_RS: &str = "crates/remote/src/assets.rs";
const ROUTES_RS: &str = "crates/remote/src/routes.rs";
const GEOMETRY_RS: &str = "crates/brand-reveal/src/geometry.rs";
const TIMELINE_RS: &str = "crates/brand-reveal/src/timeline.rs";
const GUI_REVEAL_RS: &str = "crates/gui/src/reveal.rs";
const CAPTURE_SCRIPT: &str = "scripts/capture_readme_web.sh";
const README_ASSETS_DOC: &str = "Docs/README_ASSETS.md";

/// Constants of `crates/brand-reveal/src/timeline.rs` that `reveal.js` carries verbatim.
const TIMELINE_CONSTANTS: [&str; 13] = [
    "REVEAL_TOTAL_S",
    "INTRO_SPEED",
    "EXIT_START_S",
    "LOGO_SIDE_FRACTION",
    "WORDMARK_WIDTH_FRACTION",
    "INTRO_ZOOM_FROM",
    "BLOCK_DEPTH_PX",
    "PERSPECTIVE_PX",
    "ZOOM_MAX",
    "TRAIL_SAMPLES",
    "MAX_STEP_S",
    "CENTRE_GLOW_RADIUS_PX",
    "BLOCK_DISTANCE_SCALE",
];

/// Constants of `crates/brand-reveal/src/geometry.rs` that `reveal.js` carries verbatim.
const GEOMETRY_CONSTANTS: [&str; 7] = [
    "WORDMARK_SIZE",
    "WORDMARK_CENTRE",
    "STAR_SIDE",
    "WORDMARK_UNROLL_END_POINTS",
    "LASER_CONTOURS",
    "WORD_TRAIL_STEP",
    "STAR_TRAIL_STEP",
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

/// The exact step 12 block list of N1.
const BLOCK_SELECTORS: [&str; 4] = [
    "section.status > .stat-tile",
    "section.status > .card",
    "main.page > .card:not([hidden])",
    ".tour:not([hidden])",
];

/// Calls that attach to or change the live document; the first attach must come after every
/// early-return check (spec 3.1, N4).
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

/// `reveal.js` without its comments (strings kept), so a comment can neither satisfy nor break a
/// rule.
fn code() -> String {
    strip_js_comments(&read(REVEAL_JS))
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

/// The single JavaScript `const NAME = value;` of `reveal.js`, normalised.
fn js_const(code: &str, name: &str) -> String {
    let values = js_const_values(code, name);
    assert_eq!(
        values.len(),
        1,
        "reveal.js declares `const {name} = ...;` exactly once"
    );
    normalise_value(&values[0])
}

/// The string literals of `pub const NAME: [&str; N] = [ ... ];` with Rust string
/// continuations (`\` + newline + leading whitespace) removed (N7).
fn rust_string_array(src: &str, name: &str) -> Vec<String> {
    let at = src
        .find(&format!("pub const {name}:"))
        .unwrap_or_else(|| panic!("Rust source declares `{name}`"));
    let eq = at + src[at..].find('=').unwrap();
    let open = eq + src[eq..].find('[').unwrap();
    let close = matching(src, open);
    let body = &src[open..=close];
    let mut out = Vec::new();
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let mut s = String::new();
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'\n') {
                    i += 2;
                    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    continue;
                }
                s.push(bytes[i] as char);
                i += 1;
            }
            out.push(s);
        }
        i += 1;
    }
    out
}

/// The value of every CSSOM write of `prop` (camelCase `el.style.prop = value` or kebab-case
/// `setProperty("prop-kebab", value)`), as written (quotes kept).
fn css_writes(code: &str, camel: &str, kebab: &str) -> Vec<String> {
    let mut out = Vec::new();
    let dotted = format!(".{camel} = ");
    for (at, _) in code.match_indices(&dotted) {
        let rest = &code[at + dotted.len()..];
        let end = rest.find(';').unwrap_or(rest.len());
        out.push(rest[..end].trim().to_string());
    }
    for quote in ['"', '\'', '`'] {
        let call = format!("setProperty({quote}{kebab}{quote},");
        for (at, _) in code.match_indices(&call) {
            let open = at + "setProperty".len();
            let close = matching(code, open);
            out.push(code[at + call.len()..close].trim().to_string());
        }
    }
    out
}

/// Whether some CSSOM write of `prop` writes the literal `value` (any quote style).
fn css_writes_literal(code: &str, camel: &str, kebab: &str, value: &str) -> bool {
    css_writes(code, camel, kebab).iter().any(|w| {
        let w = w.trim_matches(|c| c == '"' || c == '\'' || c == '`');
        w == value
    })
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

/// Byte offset of the first call that attaches something to the live document.
fn first_attach(code: &str) -> usize {
    ATTACH_CALLS
        .iter()
        .filter_map(|c| code.find(c))
        .min()
        .expect("reveal.js attaches its overlay to the document")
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

/// RBR-S1 (BRV8, spec 3.1 and 3.5): `reveal.js` is embedded as `AssetId::RevealJs` with the
/// JavaScript content type and routed as `GET /reveal.js`; `index.html` gains only the script tag
/// and `style.css` gains nothing for the overlay (styling is CSSOM-only).
#[test]
fn test_rbr_s1_reveal_js_is_served_and_embedded() {
    let js = read(REVEAL_JS);
    assert!(!js.trim().is_empty(), "reveal.js is not empty");
    let assets = read(ASSETS_RS);
    let arm = assets
        .find("AssetId::RevealJs => Asset {")
        .expect("assets.rs maps AssetId::RevealJs");
    let arm_end = arm + assets[arm..].find('}').expect("end of the arm");
    let arm = &assets[arm..arm_end];
    assert!(
        arm.contains("include_bytes!(\"../assets/reveal.js\")"),
        "AssetId::RevealJs embeds assets/reveal.js"
    );
    assert!(
        arm.contains("\"text/javascript; charset=utf-8\""),
        "AssetId::RevealJs is served as text/javascript"
    );
    let routes = read(ROUTES_RS);
    let at = routes
        .find("\"/reveal.js\"")
        .expect("routes.rs routes /reveal.js");
    let line_end = at + routes[at..].find('\n').unwrap_or(routes.len() - at);
    assert!(
        routes[at..line_end].contains("AssetId::RevealJs"),
        "\"/reveal.js\" maps to AssetId::RevealJs on the same line"
    );
    let style = read(STYLE);
    assert!(
        !style.contains("brand-reveal") && !style.contains("reveal.js"),
        "style.css carries no rule for the reveal (spec 3.1, F12)"
    );
    let html = read(INDEX);
    assert_eq!(
        html.matches("reveal").count(),
        1,
        "index.html names the reveal only in its script tag"
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S2 — verbatim contours
// ---------------------------------------------------------------------------------------------

/// RBR-S2 (owner decision 4, round 1 F8, N7): every V17 union contour of `crates/brand-reveal`
/// (`WORDMARK_CONTOURS`, `STAR_CONTOURS`) is a string literal of `reveal.js`, byte for byte after
/// removing the Rust string continuations, so a simplified reveal cannot pass.
#[test]
fn test_rbr_s2_contours_are_verbatim_copies_of_the_brand_reveal_crate() {
    let geometry = read(GEOMETRY_RS);
    let wordmark = rust_string_array(&geometry, "WORDMARK_CONTOURS");
    let star = rust_string_array(&geometry, "STAR_CONTOURS");
    assert_eq!(wordmark.len(), 4, "four wordmark union contours");
    assert_eq!(star.len(), 2, "two star blades");
    let literals = js_string_literals(&code());
    for contour in wordmark.iter().chain(star.iter()) {
        assert!(contour.starts_with('M') && contour.ends_with('Z'));
        assert!(
            literals.iter().any(|l| l == contour),
            "reveal.js carries the contour verbatim as one string literal: {contour}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// RBR-S3 — verbatim constants
// ---------------------------------------------------------------------------------------------

/// RBR-S3 (owner decision 4, round 1 F5/F8, N4(b), N7): the timeline and geometry constants of
/// `crates/brand-reveal` and `REVEAL_HARD_CAP_S` of `soos-gui` are declared once in `reveal.js`
/// as `const NAME = value;` with the same value after normalisation (`9.5_f32` = `9.5`,
/// `1752.0 / 2000.0` = `1752 / 2000`, `[0.0, 164.25]` = `[0, 164.25]`).
#[test]
fn test_rbr_s3_constants_are_verbatim_copies_of_the_rust_values() {
    let code = code();
    let mut sources: Vec<(&str, String, &[&str])> = vec![
        (TIMELINE_RS, read(TIMELINE_RS), &TIMELINE_CONSTANTS),
        (GEOMETRY_RS, read(GEOMETRY_RS), &GEOMETRY_CONSTANTS),
    ];
    sources.push((GUI_REVEAL_RS, read(GUI_REVEAL_RS), &["REVEAL_HARD_CAP_S"]));
    for (file, src, names) in &sources {
        for name in *names {
            let rust = normalise_value(&rust_const_value(src, name));
            let js = js_const(&code, name);
            assert_eq!(
                js, rust,
                "reveal.js `const {name}` equals {file} (normalised)"
            );
        }
    }
    // Guard the normaliser against a vacuous comparison.
    assert_eq!(
        normalise_value(&rust_const_value(&read(TIMELINE_RS), "REVEAL_TOTAL_S")),
        "9.5"
    );
    assert_eq!(
        normalise_value(&rust_const_value(
            &read(TIMELINE_RS),
            "WORDMARK_WIDTH_FRACTION"
        )),
        "1752/2000"
    );
    assert_eq!(
        normalise_value(&rust_const_value(&read(GUI_REVEAL_RS), "REVEAL_HARD_CAP_S")),
        "12"
    );
    assert_eq!(normalise_value("[\n  [0.0, 164.25],\n]"), "[[0,164.25]]");
    // Step 12 tilt maxima of V17 (prototype `rotateY(... 11 ...)`, `rotateX(... 9 ...)`; N1).
    assert_eq!(
        js_const(&code, "TILT_MAX_Y_DEG"),
        "11",
        "11 degrees about Y"
    );
    assert_eq!(js_const(&code, "TILT_MAX_X_DEG"), "9", "9 degrees about X");
    // Swallow phase of N3: 600 ms after the pointerup, pointercancel or keyup.
    assert_eq!(js_const(&code, "GESTURE_END_MS"), "600", "N3 swallow bound");
}

// ---------------------------------------------------------------------------------------------
// RBR-S4 — classic script, early returns, try
// ---------------------------------------------------------------------------------------------

/// RBR-S4 (BRV9, spec 3.1 and 3.4, F5, N4): a classic script made of one IIFE (no module syntax);
/// before the overlay is attached it returns when reduced motion is asked for, when the page is
/// hidden, or when the 2D context, `requestAnimationFrame` or `Path2D` is missing; the attach and
/// every animation frame run inside a `try` block.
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
        "reveal.js is one IIFE: `(() => {{` or `(function () {{`"
    );
    assert!(
        body.ends_with("})();"),
        "reveal.js ends its single IIFE with `}})();`"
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

    let attach = first_attach(&code);
    let before = &code[..attach];
    for needle in [
        "prefers-reduced-motion: reduce",
        ".matches",
        "document.visibilityState",
        "\"hidden\"",
        "getContext(\"2d\")",
        "typeof requestAnimationFrame",
        "typeof Path2D",
        "return",
    ] {
        let alt = needle.replace('"', "'");
        assert!(
            before.contains(needle) || before.contains(&alt),
            "`{needle}` is checked before the overlay is attached (early return, N4(a))"
        );
    }
    if code.contains("roundRect") {
        assert!(
            before.contains("roundRect"),
            "roundRect is feature-detected before the overlay is attached (F5)"
        );
    }

    let blocks = try_blocks(&code);
    assert!(
        blocks.iter().any(|&(s, e)| s < attach && attach < e),
        "the overlay is attached inside a `try` block (N4(c))"
    );
    // The frame callback named in `requestAnimationFrame(NAME)` runs its body inside `try`.
    let mut frames = 0;
    for (at, _) in code.match_indices("requestAnimationFrame(") {
        let open = at + "requestAnimationFrame".len();
        let close = matching(&code, open);
        let arg = code[open + 1..close].trim();
        if arg.is_empty() || !arg.bytes().all(is_ident) {
            continue;
        }
        frames += 1;
        let def = [format!("function {arg}("), format!("const {arg} = (")]
            .iter()
            .find_map(|d| code.find(d.as_str()))
            .unwrap_or_else(|| panic!("the frame callback `{arg}` is defined in reveal.js"));
        let brace = def + code[def..].find('{').unwrap();
        let end = matching(&code, brace);
        assert!(
            blocks.iter().any(|&(s, e)| s > brace && e < end),
            "the frame callback `{arg}` runs inside `try` (spec 3.4)"
        );
        assert!(
            code[brace..end].contains("catch"),
            "the frame callback `{arg}` catches and tears down"
        );
    }
    assert!(
        frames >= 1,
        "requestAnimationFrame is called with a named callback"
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S5 — the overlay
// ---------------------------------------------------------------------------------------------

/// RBR-S5 (BRV11, spec 3.1, F9–F12): one `<canvas>` and no other element, class `brand-reveal`,
/// `aria-hidden="true"`, fixed over the whole viewport above the camera stage (`z-index` > 100),
/// `touch-action: none`, styled through CSSOM properties only; the splash colour follows the
/// theme (`#0047BB` light, `#101820` dark); the backing store caps the DPR at 2 and the pixel
/// count at about 4 MP; canvas rendering (`Path2D`, `clip`, gradients, `lighter`), no SVG.
#[test]
fn test_rbr_s5_one_aria_hidden_canvas_overlay() {
    let code = code();
    assert_eq!(
        code.matches("createElement(").count(),
        1,
        "reveal.js creates exactly one element"
    );
    assert!(
        code.contains("createElement(\"canvas\")") || code.contains("createElement('canvas')"),
        "the one element is a <canvas>"
    );
    for (at, _) in code.match_indices(".className") {
        let rest = code[at + ".className".len()..].trim_start();
        assert!(
            rest.starts_with("= \"brand-reveal\";") || rest.starts_with("= 'brand-reveal';"),
            "the only class written is `brand-reveal`"
        );
    }
    assert!(code.contains(".className = "), "the canvas has a class");
    let attrs: Vec<_> = code.match_indices("setAttribute(").collect();
    assert!(!attrs.is_empty(), "the canvas is aria-hidden");
    for (at, _) in attrs {
        let rest = &code[at..];
        assert!(
            rest.starts_with("setAttribute(\"aria-hidden\", \"true\")")
                || rest.starts_with("setAttribute('aria-hidden', 'true')"),
            "the only attribute written is aria-hidden=\"true\""
        );
    }
    assert!(
        css_writes_literal(&code, "position", "position", "fixed"),
        "the canvas is position: fixed"
    );
    assert!(
        css_writes_literal(&code, "inset", "inset", "0")
            || css_writes_literal(&code, "inset", "inset", "0px"),
        "the canvas covers the viewport and its safe areas (inset: 0)"
    );
    assert!(
        css_writes_literal(&code, "touchAction", "touch-action", "none"),
        "the canvas has touch-action: none"
    );
    for needle in [
        "devicePixelRatio",
        "prefers-color-scheme: dark",
        "Path2D(",
        ".clip(",
        "createLinearGradient(",
        "\"lighter\"",
        "getBoundingClientRect(",
    ] {
        let alt = needle.replace('"', "'");
        assert!(
            code.contains(needle) || code.contains(&alt),
            "reveal.js: `{needle}`"
        );
    }
    let lower = code.to_ascii_lowercase();
    for colour in ["\"#0047bb\"", "\"#101820\""] {
        let alt = colour.replace('"', "'");
        assert!(
            lower.contains(colour) || lower.contains(&alt),
            "splash colour {colour}"
        );
    }
    let z_writes = css_writes(&code, "zIndex", "z-index");
    assert!(!z_writes.is_empty(), "the canvas has a z-index");
    for w in z_writes {
        let digits: String = w
            .chars()
            .skip_while(|c| *c == '"' || *c == '\'' || *c == '`')
            .take_while(char::is_ascii_digit)
            .collect();
        let z: u32 = digits.parse().expect("a literal numeric z-index");
        assert!(z > 100, "z-index {z} is above the camera stage (100)");
    }
    assert_eq!(js_const(&code, "MAX_DPR"), "2", "DPR capped at 2 (F10)");
    let pixels = eval_product(&js_const_values(&code, "MAX_BACKING_PIXELS")[0]);
    assert!(
        (3_500_000.0..=4_500_000.0).contains(&pixels),
        "backing store capped at about 4 MP, got {pixels}"
    );
    for name in ["MAX_DPR", "MAX_BACKING_PIXELS"] {
        assert!(
            word_positions(&code, name).len() >= 2,
            "{name} is declared and used"
        );
    }
    for forbidden in ["createElementNS", "<svg", "<canvas", "ownerSVGElement"] {
        assert!(!code.contains(forbidden), "no SVG or markup: `{forbidden}`");
    }
}

// ---------------------------------------------------------------------------------------------
// RBR-S6 — bans
// ---------------------------------------------------------------------------------------------

/// RBR-S6 (BRV8, BRV11, spec 3.4, F8, F12; migrations 3.7 "Companion bans": the RMC-S8
/// `innerHTML`/`eval` bans of `remote_companion_contract` and the PTR-S1/PTR-S4 storage bans of
/// `remote_tour_contract` extend to `reveal.js`): no HTML injection or eval, no `Date`, no
/// network, no storage or cookies, no inline style attribute or `cssText`, no element id, no
/// access to the app's state.
#[test]
fn test_rbr_s6_no_html_eval_date_network_storage_style_id_or_app_state() {
    let code = code();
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
        "navigator.storage",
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
        // app state (F8, BRV11)
        "textContent",
        "innerText",
        "classList",
        "data-state",
        "dataset",
        ".focus(",
        ".blur(",
        ".click(",
        "dispatchEvent",
        "history.",
        "globalThis",
        "window.soos",
    ] {
        assert!(
            !code.contains(forbidden),
            "reveal.js must not contain `{forbidden}`"
        );
    }
    for member in ["hidden", "disabled", "value", "checked", "id"] {
        assert!(
            !has_member(&code, member),
            "reveal.js never reads or writes `.{member}` (app state, element ids)"
        );
    }
    for word in ["location", "Function", "Date"] {
        assert!(
            word_positions(&code, word).is_empty(),
            "reveal.js never uses `{word}`"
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
    assert!(
        code.contains("performance.now()"),
        "time comes from performance.now() / the rAF timestamp"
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
    let code = code();
    for event in SWALLOWED_EVENTS {
        assert!(
            code.contains(&format!("\"{event}\"")) || code.contains(&format!("'{event}'")),
            "reveal.js handles `{event}`"
        );
    }
    let flat: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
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
            "reveal.js: `{needle}`"
        );
    }
    // Never a passive or bubble-phase registration of a swallowed event.
    for forbidden in ["passive: true", "capture: false"] {
        assert!(!flat.contains(forbidden), "no `{forbidden}` listener");
    }
    assert!(
        word_positions(&code, "GESTURE_END_MS").len() >= 2,
        "the 600 ms gesture bound is used"
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S8 — lifetime
// ---------------------------------------------------------------------------------------------

/// RBR-S8 (BRV10, spec 3.4, F5, N3, N4): a `setTimeout` of `REVEAL_HARD_CAP_S * 1000` removes
/// everything even if rAF stalls; every frame step is clamped with `Math.min(..., MAX_STEP_S)`;
/// `visibilitychange`, `pagehide` and a `change` of the reduced-motion query skip; teardown
/// cancels the frame and the timers, removes the listeners and the canvas.
#[test]
fn test_rbr_s8_hard_cap_step_clamp_and_teardown() {
    let code = code();
    let flat: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("setTimeout("), "reveal.js arms a setTimeout");
    assert!(
        flat.match_indices("setTimeout(").any(|(at, _)| {
            let open = at + "setTimeout".len();
            let close = matching(&flat, open);
            flat[open..close].contains("REVEAL_HARD_CAP_S * 1000")
        }),
        "the hard cap is setTimeout(..., REVEAL_HARD_CAP_S * 1000)"
    );
    assert!(
        code.match_indices("Math.min(").any(|(at, _)| {
            let open = at + "Math.min".len();
            let close = matching(&code, open);
            code[open..close].contains("MAX_STEP_S")
        }),
        "the per-frame step is clamped with Math.min(..., MAX_STEP_S) (N4(b))"
    );
    for needle in [
        "\"visibilitychange\"",
        "\"pagehide\"",
        "\"change\"",
        "\"resize\"",
        "cancelAnimationFrame(",
        "clearTimeout(",
        ".remove()",
        "removeEventListener(",
    ] {
        let alt = needle.replace('"', "'");
        assert!(
            code.contains(needle) || code.contains(&alt),
            "reveal.js: `{needle}`"
        );
    }
    assert!(
        !code.contains("\"pageshow\"") && !code.contains("'pageshow'"),
        "no replay on a bfcache restore (N4(d))"
    );
}

// ---------------------------------------------------------------------------------------------
// RBR-S9 — step 12 and 13
// ---------------------------------------------------------------------------------------------

/// RBR-S9 (BRV11, spec 3.3, F4, N1): step 12 tilts the exact N1 block list with a per-block
/// `perspective(...)` about the viewport centre (`transformOrigin`), `transition = "none"` while
/// tilted, and restores by clearing `transform`, forcing a reflow and clearing `transition`; no
/// perspective, `transform-style`, `will-change` or `filter` on any ancestor; step 13 reads live
/// rectangles of the status tile and its state line.
#[test]
fn test_rbr_s9_step12_blocks_and_step13_live_rectangles() {
    let code = code();
    for selector in BLOCK_SELECTORS {
        assert!(
            js_string_literals(&code)
                .iter()
                .any(|l| l.contains(selector)),
            "the step 12 block list names `{selector}` (N1)"
        );
    }
    assert!(
        !css_writes(&code, "transformOrigin", "transform-origin").is_empty(),
        "the pivot is the viewport centre in block coordinates (transform-origin, N1)"
    );
    assert!(
        css_writes_literal(&code, "transition", "transition", "none"),
        "inline transition: none while a block is tilted (F4)"
    );
    for (camel, kebab) in [
        ("transform", "transform"),
        ("transition", "transition"),
        ("transformOrigin", "transform-origin"),
    ] {
        let removed = ['"', '\'', '`']
            .iter()
            .any(|q| code.contains(&format!("removeProperty({q}{kebab}{q})")));
        assert!(
            css_writes_literal(&code, camel, kebab, "") || removed,
            "teardown clears the inline `{kebab}`"
        );
    }
    assert!(
        ["offsetWidth", "offsetHeight", "getComputedStyle("]
            .iter()
            .any(|n| code.contains(n)),
        "a reflow is forced between clearing transform and transition (F4)"
    );
    let tilts: Vec<String> = js_string_literals(&code)
        .into_iter()
        .filter(|l| l.contains("perspective("))
        .collect();
    assert!(!tilts.is_empty(), "a per-block perspective(...) transform");
    for t in &tilts {
        for needle in ["translateZ(", "rotateX(", "rotateY("] {
            assert!(t.contains(needle), "the block transform has {needle}: {t}");
        }
        for forbidden in ["rotate(", "rotateZ(", "scale", "skew", "matrix"] {
            assert!(
                !t.contains(forbidden),
                "no in-plane rotation, scale or skew of a block: {t}"
            );
        }
    }
    for needle in [".stat-tile", ".state"] {
        assert!(
            js_string_literals(&code).iter().any(|l| l.contains(needle)),
            "step 13 finds `{needle}` by class"
        );
    }
    for forbidden in [
        "perspectiveOrigin",
        "perspective-origin",
        "transformStyle",
        "transform-style",
        "willChange",
        "will-change",
        "documentElement.style",
        "body.style",
    ] {
        assert!(
            !code.contains(forbidden),
            "reveal.js must not use `{forbidden}`"
        );
    }
    for camel_kebab in [("perspective", "perspective"), ("filter", "filter")] {
        assert!(
            css_writes(&code, camel_kebab.0, camel_kebab.1).is_empty(),
            "no `{}` style on any element (it would contain the fixed camera stage)",
            camel_kebab.1
        );
    }
    for name in ["PERSPECTIVE_PX", "BLOCK_DEPTH_PX", "BLOCK_DISTANCE_SCALE"] {
        assert!(
            word_positions(&code, name).len() >= 2,
            "{name} is declared and used"
        );
    }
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

/// RBR-S11 (auditor W14, W15, W17, W19; spec 3.2 and 3.4, N4(d), BRV11): no `unload` or
/// `beforeunload` listener (it would keep the page out of the back/forward cache; `pagehide` ends
/// the reveal); the canvas is never focusable, editable or given a role and the app is never made
/// `inert` (`aria-hidden` stays truthful, focus is never trapped, screen readers keep the app);
/// the canvas draws no text, so it can never show a lock state of its own; no `pointer-events`
/// write, so the canvas stays the hit target of every press until it is removed and no control
/// underneath is pressed, focused or activated through it.
#[test]
fn test_rbr_s11_bfcache_safe_never_focusable_no_text_and_always_the_hit_target() {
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
            "reveal.js must not contain `{forbidden}`"
        );
    }
    assert!(
        css_writes(&code, "pointerEvents", "pointer-events").is_empty(),
        "the canvas stays the hit target until it is removed (no pointer-events write)"
    );
}
