//! Static contracts of locate-on-request (GitHub #679, ADR 2026-12-12 "Locate the PC on Request
//! From the Phone: a Narrow Exception to the No-Location Rule"; matrix LOC-S1 to LOC-S8):
//!
//! - LOC-S1 `soos-locate` is a small leaf crate: fixed dependency set, `mock` off by default,
//!   only `soos-remote` depends on it, and no push crate does;
//! - LOC-S2 the crate never logs, prints or touches a file;
//! - LOC-S3 no coordinate type can reach a logger: `Fix` has private fields, a redacted manual
//!   `Debug`, no `Display`, no `Clone`, no serde, no accessor; its only rendering is
//!   `response_body`;
//! - LOC-S4 the GeoClue adapter connects only to the pinned system bus address and registers
//!   nothing on it;
//! - LOC-S5 in `soos-remote`, only the locate handlers render a fix, they never name the push
//!   path, and none of their log lines takes a value of the answer; the push payload builders
//!   cannot take a coordinate;
//! - LOC-S6 the service builds the GeoClue source only for `locate = "on_request"`;
//! - LOC-S7 the web app loads no third-party resource and builds the "Open in maps" link only
//!   on the owner's tap;
//! - LOC-S8 documentation, ADR, matrix rows and walkthrough 407.
//! - LOC-S9 the answer is wiped once written and never printed by `Debug`; Funnel is opt-in
//!   (`locate_funnel`).
//! - LOC-S10 on iPhone and iPad (the `homeScreen` feature probe, no User-Agent) the tap opens the
//!   Apple Maps universal link `https://maps.apple.com/?ll=<lat>,<lon>&q=<lat>,<lon>` instead
//!   of `geo:`, which iOS cannot open; one navigation either way, nothing fetched.
//! - LOC-S11 the pure mode, error and outcome enums live in the I/O-free `soos-locate-types`
//!   (owner decision of 2026-12-19 on LOC-S1, GitHub #671): `thiserror` only, no bus, runtime,
//!   file, environment or log; `soos-locate` re-exports them and its GeoClue adapter stays
//!   reachable from `soos-remote` only.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use crate::remote_companion_contract::{
    exists, macro_invocations, production_part, read, remote_family_rust_files, rust_files,
    strip_comments, toml_table, workspace_root, TRACING_MACROS,
};
use crate::remote_offline_contract::split_locate_block;

const MANIFEST: &str = "crates/locate/Cargo.toml";
const LIB_RS: &str = "crates/locate/src/lib.rs";
/// The I/O-free types of the locate domain (LOC-S11, owner decision of 2026-12-19 on LOC-S1).
const TYPES_MANIFEST: &str = "crates/locate-types/Cargo.toml";
const TYPES_LIB_RS: &str = "crates/locate-types/src/lib.rs";
const FIX_RS: &str = "crates/locate/src/fix.rs";
const GEOCLUE_RS: &str = "crates/locate/src/geoclue.rs";
const HANDLERS_RS: &str = "crates/remote/src/server/locate_handlers.rs";
const MAIN_RS: &str = "crates/remote/src/main.rs";
const APP_JS: &str = "crates/remote/assets/app.js";
const INDEX: &str = "crates/remote/assets/index.html";
const SW_JS: &str = "crates/remote/assets/sw.js";
const ADR_TITLE: &str =
    "Locate the PC on Request From the Phone: a Narrow Exception to the No-Location Rule";

/// The Apple Maps universal link base of the locate block (LOC-S10): the only https URL of the
/// block, a navigation target the owner taps, never fetched by the page.
pub(crate) const APPLE_MAPS_URL_CONSTANT: &str =
    "const LOCATE_APPLE_MAPS_URL = \"https://maps.apple.com/\";";
/// The Google Maps link base of the second maps button (GitHub #921), the other navigation target.
pub(crate) const GOOGLE_MAPS_URL_CONSTANT: &str =
    "const LOCATE_GOOGLE_MAPS_URL = \"https://www.google.com/maps/search/\";";

/// Production code (comments stripped, trailing test module removed) of `rel`.
fn code_of(rel: &str) -> String {
    assert!(exists(rel), "{rel} must exist");
    strip_comments(production_part(&read(rel)))
}

/// The keys of the `[name]` table of a manifest.
fn keys(manifest: &str, name: &str) -> Vec<String> {
    let mut out: Vec<String> = toml_table(manifest, name)
        .into_iter()
        .filter_map(|l| l.split(['=', ' ', '.']).next())
        .map(str::to_string)
        .collect();
    out.sort();
    out
}

/// The text of the balanced `{ … }` block that follows the first `needle` in `code`.
fn block_after(code: &str, needle: &str) -> String {
    let at = code
        .find(needle)
        .unwrap_or_else(|| panic!("`{needle}` not found"));
    let open = at + code[at..].find('{').unwrap();
    let mut depth = 0usize;
    for (i, c) in code[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return code[open..=open + i].to_string();
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced block after `{needle}`");
}

/// LOC-S1: the manifest of a small leaf crate; only `soos-remote` depends on it.
#[test]
fn test_loc_s1_leaf_crate_and_consumers() {
    let manifest = read(MANIFEST);
    assert!(manifest.contains("name = \"soos-locate\""));
    assert_eq!(
        keys(&manifest, "dependencies"),
        [
            "serde",
            "soos-locate-types",
            "thiserror",
            "tokio",
            "zbus",
            "zeroize"
        ],
        "soos-locate depends on serde, soos-locate-types, thiserror, tokio, zbus and zeroize \
         only (soos-locate-types: owner decision of 2026-12-19 on LOC-S1, LOC-S11)"
    );
    let features = toml_table(&manifest, "features");
    assert!(features.contains(&"default = []"), "no default feature");
    assert!(
        features.contains(&"mock = []"),
        "the mock is a plain feature"
    );
    assert!(
        read("Cargo.toml").contains("\"crates/locate\","),
        "workspace member"
    );
    let root = workspace_root();
    let mut consumers = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        let path = entry.path().join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "locate" {
            continue;
        }
        // The exact key `soos-locate`: `soos-locate-types` is the I/O-free types crate
        // (LOC-S11), a separate key (GitHub #671, planned contract migration).
        if keys(&text, "dependencies")
            .iter()
            .any(|k| k == "soos-locate")
        {
            consumers.push(name.clone());
        }
        assert!(
            !keys(&text, "dev-dependencies")
                .iter()
                .any(|k| k == "soos-locate"),
            "{name} must not take soos-locate (or its mock) as a dev-dependency"
        );
    }
    consumers.sort();
    assert_eq!(
        consumers,
        ["remote"],
        "only soos-remote depends on soos-locate"
    );
    for push_crate in ["push-core", "push-protocol", "push-sender"] {
        let text = read(&format!("crates/{push_crate}/Cargo.toml"));
        assert!(
            !text.contains("soos-locate"),
            "{push_crate} cannot take a fix"
        );
    }
}

/// LOC-S2: the crate never logs, prints or touches a file.
#[test]
fn test_loc_s2_no_log_no_print_no_file() {
    assert!(read(LIB_RS).contains("#![forbid(unsafe_code)]"));
    let files = rust_files("crates/locate/src");
    assert!(files.len() >= 6, "locate sources: {}", files.len());
    for (rel, content) in files {
        let code = strip_comments(production_part(&content));
        assert!(!code.contains("tracing"), "{rel} never logs");
        assert_eq!(
            macro_invocations(&code, &TRACING_MACROS),
            Vec::<String>::new(),
            "{rel}: no tracing macro"
        );
        for forbidden in [
            "println!",
            "eprintln!",
            "print!",
            "eprint!",
            "dbg!",
            "log::",
            "std::fs",
            "fs::",
            "File::",
            "OpenOptions",
            "std::env",
            "env::var",
        ] {
            assert!(!code.contains(forbidden), "{rel}: {forbidden}");
        }
    }
}

/// LOC-S3: `Fix` cannot be formatted into a log line, copied or serialized.
#[test]
fn test_loc_s3_fix_is_redacted_and_closed() {
    let code = code_of(FIX_RS);
    let at = code.find("pub struct Fix {").expect("pub struct Fix");
    let before = code[..at].trim_end();
    assert!(
        !before.ends_with(']'),
        "Fix has no attribute (no derive): {}",
        &before[before.len().saturating_sub(80)..]
    );
    let fields = block_after(&code, "pub struct Fix {");
    assert!(!fields.contains("pub "), "Fix fields are private: {fields}");
    for forbidden in [
        "Display for Fix",
        "Serialize",
        "Deserialize",
        "Clone for Fix",
        "Copy for Fix",
        "derive(",
        "serde",
    ] {
        assert!(!code.contains(forbidden), "fix.rs: {forbidden}");
    }
    let debug = block_after(&code, "impl fmt::Debug for Fix");
    assert!(
        debug.contains("f.write_str(\"Fix(<redacted>)\")"),
        "{debug}"
    );
    assert!(!debug.contains("self."), "Debug reads no field: {debug}");
    let methods = block_after(&code, "impl Fix {");
    let public: Vec<&str> = methods
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("pub fn"))
        .collect();
    assert_eq!(public.len(), 2, "{public:?}");
    assert!(public[0].starts_with("pub fn new("));
    assert!(public[1].starts_with("pub fn response_body(&self) -> Vec<u8>"));
    assert!(
        code.contains("impl Drop for Fix"),
        "the fields are wiped on drop"
    );
    // No other source of the crate renders, copies or reads the fields.
    for (rel, content) in rust_files("crates/locate/src") {
        if rel.ends_with("fix.rs") {
            continue;
        }
        let other = strip_comments(production_part(&content));
        for forbidden in [".latitude", ".longitude", ".accuracy_m", "Display for"] {
            assert!(!other.contains(forbidden), "{rel}: {forbidden}");
        }
    }
    // The error and outcome enums carry no data (defined in `soos-locate-types` since GitHub
    // #671, planned contract migration; LOC-S11 pins the re-export).
    let lib = code_of(TYPES_LIB_RS);
    for name in ["LocateError", "LocateOutcome"] {
        let body = block_after(&lib, &format!("pub enum {name} {{"));
        let data = body
            .lines()
            .map(str::trim)
            .any(|l| !l.starts_with('#') && l.contains('('));
        assert!(!data, "{name} variants carry no data: {body}");
    }
}

/// LOC-S4: the adapter connects only to the pinned system bus address, registers nothing on
/// the bus and installs no signal match.
#[test]
fn test_loc_s4_pinned_system_bus_only() {
    let lib = code_of(LIB_RS);
    assert!(lib.contains(
        "pub const SYSTEM_BUS_ADDRESS: &str = \"unix:path=/run/dbus/system_bus_socket\";"
    ));
    let code = code_of(GEOCLUE_RS);
    assert_eq!(
        code.matches("zbus::connection::Builder::address(SYSTEM_BUS_ADDRESS)")
            .count(),
        1,
        "exactly one connection builder, on the pinned address"
    );
    for forbidden in [
        "Connection::system",
        "Connection::session",
        "Builder::system",
        "Builder::session",
        "DBUS_SYSTEM_BUS_ADDRESS",
        "add_match",
        "receive_signal",
        "MatchRule",
        "object_server",
        "request_name",
        "serve_at",
        "Proxy",
    ] {
        assert!(!code.contains(forbidden), "geoclue.rs: {forbidden}");
    }
    assert!(
        code.contains("tokio::time::timeout("),
        "every call is bounded"
    );
    assert!(
        code.contains("for _ in 0..MAX_POLLS"),
        "the poll is bounded"
    );
}

/// Whether `code` names the identifier `soos_locate` (word boundaries on both sides), so
/// `soos_locate::Fix`, `use soos_locate;` and `use soos_locate as x;` count and
/// `soos_locate_types` does not (LOC-S5, GitHub #671).
fn names_soos_locate(code: &str) -> bool {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    code.match_indices("soos_locate").any(|(at, word)| {
        let before = code[..at].chars().next_back();
        let after = code[at + word.len()..].chars().next();
        !before.is_some_and(ident) && !after.is_some_and(ident)
    })
}

/// LOC-S5 planted fixtures: every way of naming `soos-locate` counts, the types crate does not.
#[test]
fn test_loc_s5_identifier_match_is_word_bounded() {
    for planted in [
        "use soos_locate::LocateMode;",
        "use soos_locate;",
        "use soos_locate as geo;",
        "use soos_locate::{Fix, LocateGate};",
        "let m = soos_locate::LocateMode::Off;",
        "extern crate soos_locate;",
    ] {
        assert!(names_soos_locate(planted), "must count: {planted}");
    }
    for clean in [
        "use soos_locate_types::LocateOutcome;",
        "fn f(o: soos_locate_types::LocateOutcome) {}",
        "let my_soos_locate = 1;",
        "",
    ] {
        assert!(!names_soos_locate(clean), "must not count: {clean}");
    }
}

/// LOC-S5: in the companion, only the locate handlers render a fix; they never name the push
/// path; none of their log lines takes a value; the audit line takes the outcome only.
#[test]
fn test_loc_s5_fix_reaches_only_the_answer() {
    let mut naming = Vec::new();
    let mut naming_types = Vec::new();
    for (rel, content) in remote_family_rust_files() {
        let code = strip_comments(production_part(&content));
        // The identifier `soos_locate` itself (any use: a path, `use soos_locate;`, a rename):
        // the audit crate names the I/O-free `soos_locate_types` (LOC-S11), a different
        // identifier, checked below (GitHub #671, planned contract migration).
        if names_soos_locate(&code) {
            naming.push(rel.clone());
        }
        if code.contains("soos_locate_types") {
            naming_types.push(rel.clone());
        }
        if rel != HANDLERS_RS {
            assert!(!code.contains("response_body()"), "{rel} renders a fix");
            assert!(!code.contains("locate_within"), "{rel} asks for a fix");
        }
        if rel.starts_with("crates/push-core/") {
            assert!(!code.contains("soos_locate"), "{rel} cannot take a fix");
        }
    }
    naming.sort();
    assert_eq!(
        naming,
        [
            "crates/remote/src/config.rs",
            "crates/remote/src/main.rs",
            "crates/remote/src/server.rs",
            "crates/remote/src/server/locate_handlers.rs",
        ],
        "the companion files that name soos-locate"
    );
    assert_eq!(
        naming_types,
        ["crates/companion-audit/src/audit.rs"],
        "the companion files that name soos-locate-types (the audit line's outcome)"
    );
    let handlers = code_of(HANDLERS_RS);
    for forbidden in [
        "push",
        "Push",
        "note_activity",
        "std::fs",
        "write_",
        "cache",
    ] {
        assert!(
            !handlers.contains(forbidden),
            "locate handlers: {forbidden}"
        );
    }
    for args in macro_invocations(&handlers, &TRACING_MACROS) {
        for forbidden in ["fix", "result", "body", "outcome", "?"] {
            assert!(
                !args.contains(forbidden),
                "a locate log line takes `{forbidden}`: {args}"
            );
        }
    }
    // GitHub #671 (planned contract migration): the audit lines moved to
    // `soos-companion-audit`, which reads the outcome from `soos-locate-types`.
    let audit = code_of("crates/companion-audit/src/audit.rs");
    let function = block_after(&audit, "pub fn locate_request(");
    assert!(audit.contains("pub fn locate_request(outcome: soos_locate_types::LocateOutcome)"));
    assert!(function.contains("outcome.as_str()"), "{function}");
    assert!(audit.contains("const OUTCOME: &[&str] = &[\"message\", \"outcome\"];"));
    assert!(audit.contains("\"remote location request\""));
    // The push payload builders take notices of the push domain only.
    for (rel, content) in rust_files("crates/push-core/src") {
        let code = strip_comments(production_part(&content));
        for forbidden in ["Fix", "latitude", "longitude", "locate"] {
            assert!(!code.contains(forbidden), "{rel}: {forbidden}");
        }
    }
}

/// LOC-S6: the service builds the GeoClue source only for `locate = "on_request"`.
#[test]
fn test_loc_s6_geoclue_only_when_on_request() {
    let main = code_of(MAIN_RS);
    assert_eq!(main.matches("GeoClueSource::new()").count(), 1);
    let guarded = block_after(&main, "if locate == LocateMode::OnRequest {");
    assert!(guarded.contains("GeoClueSource::new()"), "{guarded}");
    assert!(guarded.contains("with_locate("), "{guarded}");
    assert_eq!(main.matches("with_locate(").count(), 1);
    let server = code_of("crates/remote/src/server.rs");
    assert!(server.contains("self.locate = mode.enabled().then_some(source);"));
}

/// LOC-S7: the web app: the locate block loads nothing, stores nothing and builds the maps
/// link only in the tap handler; the page has no href or source for it.
///
/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12). Before: one maps button,
/// shown by the answer. Now: three ways out, in a block of the markup that only an answer shows: the
/// maps of the phone, Google Maps, and "Copy". One function builds every address, on the tap, from
/// the position in memory; one line writes to the clipboard, on the tap. Every ban is unchanged.
#[test]
fn test_loc_s7_web_app_no_third_party_and_link_on_tap() {
    let (outside, block) = split_locate_block(&read(APP_JS));
    // Narrowed by the iOS fix of the maps link (GitHub #679 follow-up, ADR amendment): the
    // Apple Maps universal link constant (LOC-S10) is exempted once; every other ban still
    // covers the whole block.
    assert_eq!(block.matches(APPLE_MAPS_URL_CONSTANT).count(), 1);
    assert_eq!(block.matches(GOOGLE_MAPS_URL_CONSTANT).count(), 1);
    let checked =
        block
            .replacen(APPLE_MAPS_URL_CONSTANT, "", 1)
            .replacen(GOOGLE_MAPS_URL_CONSTANT, "", 1);
    for forbidden in [
        "http://",
        "https://",
        "//",
        "fetch(",
        "XMLHttpRequest",
        "localStorage",
        "sessionStorage",
        "indexedDB",
        "caches",
        "createElement",
        "<img",
        "iframe",
        "src",
        "href",
        "window.open",
        "sendBeacon",
        "innerHTML",
        "setInterval",
        "setTimeout",
    ] {
        let code_only: String = checked
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!code_only.contains(forbidden), "locate block: {forbidden}");
    }
    assert!(
        !outside.contains("geo:"),
        "geo: appears only in the locate block"
    );
    assert!(!outside.contains("/api/locate"));
    assert_eq!(block.matches("\"geo:\"").count(), 1);
    let tap = block_after(&block, "function openLocateInMaps(event) {");
    assert!(
        tap.contains("\"geo:\""),
        "the link is built in the tap handler"
    );
    assert!(tap.contains("window.location.assign("));
    assert_eq!(block.matches("window.location.assign(").count(), 1);
    for button in ["locateMapsButton", "locateGoogleButton"] {
        assert!(block.contains(&format!(
            "{button}.addEventListener(\"click\", openLocateInMaps);"
        )));
    }
    assert_eq!(
        block.matches("openLocateInMaps").count(),
        3,
        "defined once, wired twice"
    );
    // "Copy": the text on screen, on the tap, and nothing by itself.
    let copy = block_after(&block, "function copyLocatePosition() {");
    assert!(copy.contains("if (locatePosition === null) {"));
    assert!(copy.contains("navigator.clipboard.writeText(locatePositionNode.textContent)"));
    assert_eq!(read(APP_JS).matches("clipboard.").count(), 1);
    assert!(block.contains("locateCopyButton.addEventListener(\"click\", copyLocatePosition);"));
    assert_eq!(block.matches("copyLocatePosition").count(), 2);
    // The position and its three buttons appear only after an answered request.
    assert_eq!(block.matches("locateAnswer.hidden = false").count(), 1);
    let shown = block_after(&block, "function showLocatePosition(body) {");
    assert!(shown.contains("locateAnswer.hidden = false"));
    // It is erased by the next request, a refusal, the end of the session and the end of the page.
    let clear = block_after(&block, "function clearLocatePosition() {");
    for needle in [
        "locatePosition = null;",
        "setText(locatePositionNode, \" \");",
        "setText(locatePrecision, \" \");",
        "locateAnswer.hidden = true;",
    ] {
        assert!(clear.contains(needle), "clearLocatePosition: {needle}");
    }
    assert!(block_after(&block, "function showLocateBefore() {").contains("clearLocatePosition();"));
    for eraser in [
        "function requestLocate() {",
        "function locateFailed(status, result) {",
    ] {
        assert!(
            block_after(&block, eraser).contains("showLocateBefore();"),
            "{eraser}"
        );
    }
    for eraser in [
        "function forgetAnswers() {",
        "window.addEventListener(\"pagehide\", function () {",
    ] {
        assert!(
            block_after(&outside, eraser).contains("showLocateBefore();"),
            "{eraser}"
        );
    }
    assert_eq!(block.matches("showLocatePosition(").count(), 2);
    // An answer belongs to its request: what erases the position also throws away the answer that is
    // still on its way (signed out, the page left, another question).
    assert!(block_after(&block, "function showLocateBefore() {").contains("locateAsked = null;"));
    let ask: String = block_after(&block, "function requestLocate() {")
        .split_whitespace()
        .collect();
    assert!(
        ask.contains("showLocateBefore();constasked={};locateAsked=asked;"),
        "{ask}"
    );
    assert_eq!(
        ask.matches("if(locateAsked!==asked){return").count(),
        3,
        "the challenge, the position and the failure: {ask}"
    );
    assert!(block.contains("outcome.status === 200 && outcome.result === \"located\""));
    // The two locate paths are only ever posted with their action words.
    assert!(block.contains("postJson(LOCATE_OPTIONS_PATH, \"locate-options\")"));
    assert!(block.contains("postJson(LOCATE_PATH, \"locate\", assertionBody(credential))"));
    let index = read(INDEX);
    let at = index
        .find("<section class=\"card locate fold\">")
        .expect("locate card, folded");
    // The icons are symbols of the page itself (`#i-…`), not addresses.
    let section =
        index[at..at + index[at..].find("</section>").unwrap()].replace("<use href=\"#i-", "");
    for forbidden in ["href", "src=", "http", "<a ", "<img", "<iframe"] {
        assert!(!section.contains(forbidden), "locate card: {forbidden}");
    }
    let answer = section
        .find("<div class=\"locate-answer\" hidden>")
        .expect("the answer, hidden until there is one");
    for button in [
        "<button class=\"locate-copy\" type=\"button\">",
        "<button class=\"locate-maps primary\" type=\"button\">",
        "<button class=\"locate-google primary\" type=\"button\">",
    ] {
        assert!(
            section.find(button).is_some_and(|at| at > answer),
            "{button}"
        );
    }
    assert!(
        !read(SW_JS).contains("locate"),
        "the service worker never sees a position"
    );
}

/// LOC-S8: crate page, ADR, matrix rows, walkthrough and the companion documentation.
#[test]
fn test_loc_s8_documentation() {
    let page = read("Docs/LOCATE_CRATE.md");
    for needle in [
        "soos-locate",
        "GeoClue",
        "LocateError",
        "Fix(<redacted>)",
        "15 s",
    ] {
        assert!(page.contains(needle), "LOCATE_CRATE.md: {needle}");
    }
    assert!(read("Docs/README.md").contains("LOCATE_CRATE.md"));
    let decisions = read("AI/DECISIONS.md");
    assert!(decisions.contains(ADR_TITLE), "ADR");
    for needle in ["BSSID", "#359", "on_request"] {
        let line = decisions.lines().find(|l| l.contains(ADR_TITLE)).unwrap();
        assert!(line.contains(needle), "the ADR names {needle}");
    }
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    for id in ["LOC1", "LOC8", "RLOC1", "RLOC10", "LOC-S1", "LOC-S8"] {
        assert!(matrix.contains(&format!("| {id} |")), "matrix row {id}");
    }
    assert!(exists("AI/walkthroughs/407_remote_locate_pc.md"));
    let doc = read("Docs/REMOTE_COMPANION.md");
    for needle in [
        "locate = \"on_request\"",
        "GeoClue",
        "BSSID",
        "police",
        "lid",
        "POST /api/locate",
    ] {
        assert!(doc.contains(needle), "REMOTE_COMPANION.md: {needle}");
    }
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        assert!(
            read(tree)
                .lines()
                .any(|l| l.contains("locate/") && l.contains("soos-locate")),
            "{tree} workspace tree lists crates/locate"
        );
    }
}

/// LOC-S9 (candid review of #679): the answer leaves no readable copy behind on the normal
/// path: `Response` prints its body length only in `Debug`, the encoded bytes are wiped after
/// the write, the dispatcher wipes every answered body, and `locate_funnel` keeps the routes
/// tailnet only by default.
#[test]
fn test_loc_s9_answer_wiped_and_funnel_opt_in() {
    let http = code_of("crates/companion-http/src/http.rs");
    let at = http
        .find("pub struct Response {")
        .expect("pub struct Response");
    let attrs = &http[http[..at].rfind("\n\n").unwrap()..at];
    assert!(
        !attrs.contains("Debug"),
        "Response derives no Debug: {attrs}"
    );
    let debug = block_after(&http, "impl std::fmt::Debug for Response");
    assert!(
        debug.contains(".field(\"body_len\", &self.body.len())"),
        "{debug}"
    );
    assert!(!debug.contains("&self.body)"), "{debug}");
    let server = code_of("crates/remote/src/server.rs");
    assert_eq!(
        server.matches("bytes.zeroize();").count(),
        2,
        "both writers of a fully computed response wipe the encoded bytes"
    );
    assert!(server.contains("response.body.zeroize();"));
    assert!(
        server.contains("locate_funnel: false,"),
        "tailnet only by default"
    );
    let handlers = code_of(HANDLERS_RS);
    assert!(handlers.contains(
        "if ctx.class == PathClass::Funnel && !runtime.funnel {\n        return Err(Response::json(403, \"locate_tailnet_only\"));"
    ));
    let config = code_of("crates/remote/src/config.rs");
    assert!(config.contains("let locate_funnel = file.locate_funnel.unwrap_or(false);"));
}

/// LOC-S10 (GitHub #679 iOS follow-up): iPhone and iPad WebKit cannot open `geo:` ("the address
/// is invalid"), so the tap handler opens the Apple Maps universal link there, chosen by the
/// `homeScreen` feature probe (no User-Agent, RXB-S6); every other platform keeps `geo:`. Both
/// links are built from the position in memory, six decimals, and go through the one
/// `window.location.assign(`.
///
/// Owner-approved contract migration (2026-12-25, GitHub #921 section 12): Google Maps has its own
/// button, with its own link base; the choice between Apple Maps and `geo:` is unchanged.
#[test]
fn test_loc_s10_apple_maps_universal_link_on_ios() {
    let app = read(APP_JS);
    let (outside, block) = split_locate_block(&app);
    assert_eq!(
        app.matches("maps.apple.com").count(),
        1,
        "one Apple Maps URL"
    );
    assert!(!outside.contains("maps.apple.com"));
    assert!(!outside.contains("LOCATE_APPLE_MAPS_URL"));
    assert_eq!(block.matches(APPLE_MAPS_URL_CONSTANT).count(), 1);
    assert_eq!(
        block.matches("LOCATE_APPLE_MAPS_URL").count(),
        2,
        "defined once, used once"
    );
    assert_eq!(app.matches("google.com").count(), 1, "one Google Maps URL");
    assert_eq!(block.matches("LOCATE_GOOGLE_MAPS_URL").count(), 2);
    let tap = block_after(&block, "function openLocateInMaps(event) {");
    for needle in [
        "if (locatePosition === null) {",
        "const lat = locatePosition.lat.toFixed(6);",
        "const lon = locatePosition.lon.toFixed(6);",
        "const point = lat + \",\" + lon;",
        "let link = browserCapabilities().homeScreen",
        "? LOCATE_APPLE_MAPS_URL + \"?ll=\" + point + \"&q=\" + point",
        ": \"geo:\" + point + \"?q=\" + point;",
        "if (event.currentTarget === locateGoogleButton) {",
        "link = LOCATE_GOOGLE_MAPS_URL + \"?api=1&query=\" + lat + \"%2C\" + lon;",
        "window.location.assign(link);",
    ] {
        assert!(tap.contains(needle), "tap handler: {needle}");
    }
    assert_eq!(tap.matches("window.location.assign(").count(), 1);
    let ios = tap.find("LOCATE_APPLE_MAPS_URL").unwrap();
    let null_check = tap.find("locatePosition === null").unwrap();
    assert!(null_check < ios, "no link without an answered position");
    // Feature detection only: the probe that already words the iPhone push hints.
    for forbidden in [
        "userAgent",
        "navigator.platform",
        "maxTouchPoints",
        "vendor",
    ] {
        assert!(!block.contains(forbidden), "locate block: {forbidden}");
    }
    let doc = read("Docs/REMOTE_COMPANION.md");
    assert!(
        doc.contains("maps.apple.com"),
        "REMOTE_COMPANION.md names the Apple link"
    );
    let decisions = read("AI/DECISIONS.md");
    assert!(
        decisions.contains("maps.apple.com"),
        "the ADR amendment names the Apple link"
    );
    let matrix = read("AI/VERIFICATION_MATRIX.md");
    assert!(matrix.contains("| LOC-S10 |"), "matrix row LOC-S10");
    assert!(exists("AI/walkthroughs/415_locate_maps_link_ios.md"));
}

/// LOC-S11 (owner decision of 2026-12-19 on LOC-S1, GitHub #671): the pure mode, error and
/// outcome enums live in the I/O-free `soos-locate-types`, so a crate extracted from the
/// companion can name them without reaching the GeoClue adapter. The types crate depends on
/// `thiserror` only (no bus, no runtime, no serde, no zeroize), has no feature, dev or build
/// table, never touches a file, the environment or a logger, defines exactly the three enums and
/// no coordinate type; `soos-locate` re-exports the three at their former paths and defines
/// none of them again.
#[test]
fn test_loc_s11_types_crate_has_no_io_dependency() {
    let manifest = read(TYPES_MANIFEST);
    assert!(manifest.contains("name = \"soos-locate-types\""));
    assert_eq!(
        keys(&manifest, "dependencies"),
        ["thiserror"],
        "soos-locate-types depends on thiserror only (no I/O dependency)"
    );
    for table in ["features", "dev-dependencies", "build-dependencies"] {
        assert!(
            toml_table(&manifest, table).is_empty(),
            "soos-locate-types has no [{table}]"
        );
    }
    for io in [
        "tokio", "zbus", "nix", "libc", "serde", "zeroize", "tracing", "mio", "reqwest",
    ] {
        assert!(
            !manifest.lines().map(str::trim).any(|l| l.starts_with(io)),
            "soos-locate-types must not depend on {io}"
        );
    }
    assert!(
        read("Cargo.toml").contains("\"crates/locate-types\","),
        "workspace member"
    );
    assert!(read(TYPES_LIB_RS).contains("#![forbid(unsafe_code)]"));
    let files = rust_files("crates/locate-types/src");
    assert_eq!(files.len(), 1, "one source file: {files:?}");
    for (rel, content) in files {
        let code = strip_comments(production_part(&content));
        assert_eq!(
            macro_invocations(&code, &TRACING_MACROS),
            Vec::<String>::new(),
            "{rel}: no tracing macro"
        );
        for forbidden in [
            "tracing",
            "println!",
            "eprintln!",
            "print!",
            "eprint!",
            "dbg!",
            "log::",
            "std::fs",
            "fs::",
            "File::",
            "OpenOptions",
            "std::env",
            "env::var",
            "std::net",
            "std::os",
            "std::process",
            "tokio",
            "zbus",
            "struct Fix",
            "latitude",
            "longitude",
        ] {
            assert!(!code.contains(forbidden), "{rel}: {forbidden}");
        }
        let mut enums: Vec<&str> = code
            .lines()
            .filter_map(|l| l.trim().strip_prefix("pub enum "))
            .collect();
        enums.sort_unstable();
        assert_eq!(
            enums,
            ["LocateError {", "LocateMode {", "LocateOutcome {"],
            "{rel} defines exactly the three enums"
        );
        assert!(!code.contains("pub struct"), "{rel} defines no struct");
    }
    let lib = code_of(LIB_RS);
    assert!(
        lib.contains("pub use soos_locate_types::{LocateError, LocateMode, LocateOutcome};"),
        "soos-locate re-exports the three enums at their former paths"
    );
    for name in ["LocateError", "LocateMode", "LocateOutcome"] {
        for (rel, content) in rust_files("crates/locate/src") {
            let code = strip_comments(production_part(&content));
            assert!(
                !code.contains(&format!("pub enum {name}")),
                "{rel} must not define {name} again (single source: soos-locate-types)"
            );
        }
    }
    // The documentation of the decision.
    assert!(read("Docs/LOCATE_TYPES_CRATE.md").contains("soos-locate-types"));
    assert!(read("Docs/README.md").contains("LOCATE_TYPES_CRATE.md"));
    assert!(
        read("AI/VERIFICATION_MATRIX.md").contains("| LOC-S11 |"),
        "matrix row LOC-S11"
    );
}
